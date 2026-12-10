//! What a launch adds to the game for its server mode and mods, and putting it in place.

use std::path::Path;
use std::{fs, io};

use open_shen_install::astrolabe::{self, Note};
use tracing::{debug, warn};

use super::{GameError, Install};
use crate::mods::{self, InstallMods, Mod, ModsError, Placement, Plan, Target};
use crate::openshen::patch_config::{self, Change, PatchConfigError};
use crate::openshen::swap::PatchSwap;
use crate::openshen::{self, AddressError, Edition, ServerAddress, ServerMode};
use crate::settings::{self, Lenient};

/// The patch reads its settings from beside the game executable.
const PATCH_CONFIG: &str = "config.toml";

/// The backup folder of a game whose `config.ini` names no version.
const UNKNOWN_VERSION: &str = "unknown";

/// The game's arguments, the patch it needs and where its mods go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchPlan {
    pub args: Vec<String>,
    pub edition: Option<Edition>,
    pub mods: Plan,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchRefusal {
    #[error("the server mode was set by a newer version")]
    UnknownMode,
    #[error("no client patch release supports Offline yet")]
    OfflineUnavailable,
    #[error("hosted address: {0}")]
    Hosted(#[from] AddressError),
    #[error("mods are enabled on official servers and the ban-risk notice isn't accepted")]
    BanRisk,
    #[error(transparent)]
    Mods(#[from] ModsError),
}

/// What a launch put in the game folder, persisted before each file moves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchFiles {
    pub placement: Option<Placement>,
    pub swap: Option<PatchSwap>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchFilesError {
    #[error(transparent)]
    Game(#[from] GameError),
    #[error(transparent)]
    Mods(#[from] ModsError),
    #[error("client patch: {0}")]
    Patch(#[from] open_shen_install::Error),
    #[error(transparent)]
    PatchConfig(#[from] PatchConfigError),
    #[error("file access: {0}")]
    Io(#[from] io::Error),
    #[error("the launch record couldn't be saved, so no file was moved")]
    NotSaved,
}

impl LaunchFiles {
    pub fn is_clean(&self) -> bool {
        self.swap.is_none() && self.placement.as_ref().is_none_or(Placement::is_clean)
    }
}

/// Should an Official launch show the ban-risk notice first?
pub fn needs_ban_risk_notice(install: &settings::Install) -> bool {
    install.server_mode == Lenient::Known(ServerMode::Official)
        && install
            .mods
            .known()
            .is_some_and(|mods| !mods.enabled.is_empty() && !mods.ban_risk_accepted)
}

/// Plans a launch of `install`, with `library` holding every mod Compass has.
///
/// `local_http_port` is the Local server's, as its config file binds it.
pub fn launch_plan(
    install: &settings::Install,
    library: &[Mod],
    local_http_port: u16,
) -> Result<LaunchPlan, LaunchRefusal> {
    let Some(&mode) = install.server_mode.known() else {
        return Err(LaunchRefusal::UnknownMode);
    };
    if mode == ServerMode::Offline {
        return Err(LaunchRefusal::OfflineUnavailable);
    }
    if needs_ban_risk_notice(install) {
        return Err(LaunchRefusal::BanRisk);
    }

    let hosted = match (mode, &install.hosted_address) {
        (ServerMode::Hosted, Some(typed)) => Some(ServerAddress::parse(typed)?),
        _ => None,
    };
    let mut args = install.launch_args.clone();
    args.extend(openshen::launch_args(
        mode,
        hosted.as_ref(),
        local_http_port,
    )?);

    // A mods table a newer version wrote launches without mods.
    let enabled: Vec<Mod> = install
        .mods
        .known()
        .into_iter()
        .flat_map(|mods| &mods.enabled)
        .filter_map(|id| library.iter().find(|loaded| loaded.id == *id))
        .cloned()
        .collect();
    let target = match mode {
        ServerMode::Official => Target::Official,
        _ => Target::OpenShen,
    };

    Ok(LaunchPlan {
        args,
        edition: mode.patch_edition(),
        mods: mods::plan(&enabled, target)?,
    })
}

/// Puts the mods and the patch in place, calling `persist` before each file moves.
///
/// Whatever a crash left is settled first. A failure undoes what was done.
pub fn stage(
    game: &Install,
    mods: &Plan,
    client: Option<&Path>,
    backup_root: &Path,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    if mods.copies.is_empty() && client.is_none() && files.is_clean() {
        return Ok(());
    }

    refuse_while_running(game)?;
    settle(game, backup_root, files, persist)?;

    let staged = place(game, mods, client, backup_root, files, persist);
    if staged.is_err()
        && let Err(error) = settle(game, backup_root, files, persist)
    {
        warn!("can't undo a launch that failed halfway: {error}");
    }

    staged
}

fn place(
    game: &Install,
    mods: &Plan,
    client: Option<&Path>,
    backup_root: &Path,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    if !mods.copies.is_empty() {
        let mut record = InstallMods::default();
        record.record_placement(mods, game.folder())?;
        files.placement = record.placement;
        save(files, persist)?;

        let placement = files.placement.as_mut().expect("recorded above");
        let placed = placement.place(game.folder());
        save(files, persist)?;
        placed?;
    }

    let Some(client) = client else {
        return Ok(());
    };

    let game_version = game
        .installed_version()
        .ok()
        .flatten()
        .map_or_else(|| UNKNOWN_VERSION.to_owned(), |version| version.to_string());
    files.swap = Some(PatchSwap {
        client_sha256: astrolabe::sha256_file(client)?,
        game_version: game_version.clone(),
        chainload: mods.chainload.clone(),
    });
    save(files, persist)?;

    let backup = backup_root.join(&game_version);
    fs::create_dir_all(&backup)?;
    astrolabe::patch_game(game.folder(), client, &backup, None, &log_note)?;
    let config = game.folder().join(PATCH_CONFIG);
    for entry in &mods.chainload {
        patch_config::set_chainload_in_file(&config, entry, Change::Add)?;
    }

    Ok(())
}

/// Undoes what `files` records, keeping in it only what couldn't be undone.
///
/// With nothing recorded it touches nothing, not even the process list.
pub fn settle(
    game: &Install,
    backup_root: &Path,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    if files.is_clean() {
        return Ok(());
    }

    refuse_while_running(game)?;
    if let Some(swap) = files.swap.clone() {
        astrolabe::restore_game(
            game.folder(),
            &backup_root.join(&swap.game_version),
            Some(&swap.client_sha256),
            &log_note,
        )?;
        // The original is back, so a config the user broke can't hold it hostage.
        let config = game.folder().join(PATCH_CONFIG);
        for entry in &swap.chainload {
            if let Err(error) = patch_config::set_chainload_in_file(&config, entry, Change::Remove)
            {
                warn!("can't take {entry} out of the patch's chainload list: {error}");
            }
        }

        files.swap = None;
        save(files, persist)?;
    }

    if let Some(placement) = files.placement.as_mut()
        && !placement.is_clean()
    {
        let cleaned = placement.clean(game.folder());
        if placement.is_clean() {
            files.placement = None;
        }
        save(files, persist)?;
        cleaned?;
    }

    Ok(())
}

fn refuse_while_running(game: &Install) -> Result<(), GameError> {
    if game.is_running() {
        return Err(GameError::GameRunning);
    }

    Ok(())
}

fn save(
    files: &LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    if persist(files) {
        Ok(())
    } else {
        Err(LaunchFilesError::NotSaved)
    }
}

fn log_note(note: Note) {
    match note {
        Note::Log(line) => debug!("{line}"),
        Note::Warn(line) => warn!("{line}"),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::hyp::Region;
    use crate::mods::{ChainloadDll, ModId, ModManifest, ProxyDll};

    const ARGS: [&str; 2] = ["-screen-fullscreen", "0"];

    fn install(mode: ServerMode) -> settings::Install {
        settings::Install {
            server_mode: Lenient::Known(mode),
            launch_args: ARGS.map(str::to_owned).to_vec(),
            ..settings::Install::default()
        }
    }

    #[derive(Clone, Copy)]
    enum Notice {
        Accepted,
        Unaccepted,
    }

    fn with_mods(
        mut install: settings::Install,
        ids: &[&str],
        notice: Notice,
    ) -> settings::Install {
        install.mods = Lenient::Known(InstallMods {
            enabled: ids.iter().map(|id| mod_id(id)).collect(),
            ban_risk_accepted: matches!(notice, Notice::Accepted),
            ..InstallMods::default()
        });
        install
    }

    fn mod_id(id: &str) -> ModId {
        ModId::try_from(id.to_owned()).expect("valid id")
    }

    #[derive(Clone, Copy)]
    enum Loads<'a> {
        Proxy(&'a str),
        Chainload,
    }

    fn library_mod(dir: &Path, id: &str, loads: Loads<'_>) -> Mod {
        let file = "mod.dll".to_owned();
        let (proxy, chainload) = match loads {
            Loads::Proxy(name) => (Some(ProxyDll { file, name: name.to_owned() }), None),
            Loads::Chainload => (None, Some(ChainloadDll { file })),
        };

        Mod {
            id: mod_id(id),
            dir: dir.join(id),
            manifest: ModManifest {
                name: id.to_owned(),
                proxy,
                chainload,
                companion: None,
            },
        }
    }

    fn args_with(extra: &[&str]) -> Vec<String> {
        ARGS.iter()
            .chain(extra)
            .map(|arg| (*arg).to_owned())
            .collect()
    }

    #[test]
    fn official_without_mods_adds_nothing_to_the_launch() {
        let library = [library_mod(
            Path::new("/data/mods"),
            "reshade",
            Loads::Proxy("dxgi.dll"),
        )];

        let plan = launch_plan(&install(ServerMode::Official), &library, 8080).expect("plans");

        assert_eq!(
            plan,
            LaunchPlan { args: args_with(&[]), ..LaunchPlan::default() }
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn official_without_mods_builds_the_linux_command_as_before() {
        use std::collections::BTreeMap;

        use crate::compat::{
            Companion, LaunchInput, Runner, RunnerSource, SteamRuntime, Wrappers, launch_command,
        };

        let install = install(ServerMode::Official);
        let plan = launch_plan(&install, &[], 8080).expect("plans");
        let runner = Runner {
            name: "GE-Proton10-26".to_owned(),
            path: PathBuf::from("/data/runners/GE-Proton10-26"),
            source: RunnerSource::Downloaded,
            runtime: Some(SteamRuntime::Sniper),
        };
        let (wrappers, env) = (Wrappers::default(), BTreeMap::new());
        let input = |args: &[String], overrides: &[String]| {
            let input = LaunchInput {
                install_dir: Path::new("/games/GI"),
                exe: "GenshinImpact.exe",
                args,
                runner: &runner,
                prefix: Path::new("/data/prefixes/global-1"),
                steamrt_root: Path::new("/data/steamrt"),
                wrappers: &wrappers,
                dll_overrides: overrides,
                companion: Companion::Off,
                env: &env,
            };
            launch_command(&input).expect("builds")
        };

        let before = input(&install.launch_args, &[]);
        let now = input(&plan.args, &plan.mods.dll_overrides);

        assert_eq!(now, before, "same command and environment");
        assert_eq!(
            now.env["WINEDLLOVERRIDES"], "lsteamclient=d",
            "no mod overrides"
        );
        assert!(
            !now.args.iter().any(|arg| arg == "--server"),
            "no server flag"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_proxy_mods_override_reaches_the_linux_command() {
        use std::collections::BTreeMap;

        use crate::compat::{
            Companion, LaunchInput, Runner, RunnerSource, Wrappers, launch_command,
        };

        let library = [library_mod(
            Path::new("/data/mods"),
            "reshade",
            Loads::Proxy("dxgi.dll"),
        )];
        let install = with_mods(
            install(ServerMode::Official),
            &["reshade"],
            Notice::Accepted,
        );
        let plan = launch_plan(&install, &library, 8080).expect("plans");
        let runner = Runner {
            name: "System Wine".to_owned(),
            path: PathBuf::from("/usr/bin/wine"),
            source: RunnerSource::SystemWine,
            runtime: None,
        };
        let (wrappers, env) = (Wrappers::default(), BTreeMap::new());
        let input = LaunchInput {
            install_dir: Path::new("/games/GI"),
            exe: "GenshinImpact.exe",
            args: &plan.args,
            runner: &runner,
            prefix: Path::new("/data/prefixes/global-1"),
            steamrt_root: Path::new("/data/steamrt"),
            wrappers: &wrappers,
            dll_overrides: &plan.mods.dll_overrides,
            companion: Companion::Off,
            env: &env,
        };

        let command = launch_command(&input).expect("builds");

        assert_eq!(command.env["WINEDLLOVERRIDES"], "lsteamclient=d;dxgi=n,b");
    }

    #[test]
    fn hosted_sends_its_address_with_the_port_written_out() {
        let mut hosted = install(ServerMode::Hosted);
        hosted.hosted_address = Some(" play.example.org ".to_owned());

        let plan = launch_plan(&hosted, &[], 8080).expect("plans");

        assert_eq!(
            plan.args,
            args_with(&["--server", "play.example.org:8080"]),
            "args"
        );
        assert_eq!(plan.edition, Some(Edition::Patch), "edition");
    }

    #[test]
    fn hosted_without_a_good_address_is_refused() {
        let mut hosted = install(ServerMode::Hosted);
        let missing = launch_plan(&hosted, &[], 8080);
        hosted.hosted_address = Some("https://play.example.org".to_owned());
        let schemed = launch_plan(&hosted, &[], 8080);

        assert!(
            matches!(missing, Err(LaunchRefusal::Hosted(AddressError::Empty))),
            "missing: {missing:?}"
        );
        assert!(
            matches!(schemed, Err(LaunchRefusal::Hosted(AddressError::Scheme))),
            "scheme: {schemed:?}"
        );
    }

    #[test]
    fn the_local_server_is_reached_on_loopback_at_its_bound_port() {
        let plan = launch_plan(&install(ServerMode::LocalServer), &[], 18080).expect("plans");

        assert_eq!(plan.args, args_with(&["--server", "127.0.0.1:18080"]));
    }

    #[test]
    fn offline_and_a_mode_this_version_cant_read_are_refused() {
        let mut unknown = install(ServerMode::Official);
        unknown.server_mode = Lenient::Unknown(toml::Value::from("lan"));

        let offline = launch_plan(&install(ServerMode::Offline), &[], 8080);
        let unknown = launch_plan(&unknown, &[], 8080);

        assert!(
            matches!(offline, Err(LaunchRefusal::OfflineUnavailable)),
            "offline: {offline:?}"
        );
        assert!(
            matches!(unknown, Err(LaunchRefusal::UnknownMode)),
            "unknown: {unknown:?}"
        );
    }

    #[test]
    fn an_official_launch_with_mods_needs_the_notice_accepted() {
        let library = [library_mod(
            Path::new("/data/mods"),
            "reshade",
            Loads::Proxy("dxgi.dll"),
        )];
        let unaccepted = with_mods(
            install(ServerMode::Official),
            &["reshade"],
            Notice::Unaccepted,
        );
        let accepted = with_mods(
            install(ServerMode::Official),
            &["reshade"],
            Notice::Accepted,
        );
        let open_shen = with_mods(
            install(ServerMode::LocalServer),
            &["reshade"],
            Notice::Unaccepted,
        );

        let refused = launch_plan(&unaccepted, &library, 8080);
        let placed = launch_plan(&accepted, &library, 8080).expect("plans");
        let not_asked = launch_plan(&open_shen, &library, 8080);

        assert!(needs_ban_risk_notice(&unaccepted), "notice");
        assert!(
            matches!(refused, Err(LaunchRefusal::BanRisk)),
            "refused: {refused:?}"
        );
        assert_eq!(
            placed.mods.dll_overrides,
            ["dxgi=n,b"],
            "placed once accepted"
        );
        assert!(!needs_ban_risk_notice(&open_shen), "no notice in Open Shen");
        assert!(not_asked.is_ok(), "open shen: {not_asked:?}");
    }

    #[test]
    fn only_enabled_mods_in_the_library_are_planned() {
        let library = [
            library_mod(Path::new("/data/mods"), "reshade", Loads::Proxy("dxgi.dll")),
            library_mod(Path::new("/data/mods"), "gi-dlss", Loads::Chainload),
        ];
        let install = with_mods(
            install(ServerMode::LocalServer),
            &["gi-dlss", "gone"],
            Notice::Unaccepted,
        );

        let plan = launch_plan(&install, &library, 8080).expect("plans");

        assert_eq!(plan.mods.chainload, ["mods/gi-dlss/mod.dll"], "chainload");
        assert!(plan.mods.dll_overrides.is_empty(), "reshade stays off");
    }

    #[test]
    fn two_proxies_of_one_name_are_refused() {
        let library = [
            library_mod(Path::new("/data/mods"), "reshade", Loads::Proxy("dxgi.dll")),
            library_mod(Path::new("/data/mods"), "other", Loads::Proxy("DXGI.dll")),
        ];
        let install = with_mods(
            install(ServerMode::Official),
            &["reshade", "other"],
            Notice::Accepted,
        );

        let refused = launch_plan(&install, &library, 8080);

        assert!(
            matches!(
                refused,
                Err(LaunchRefusal::Mods(ModsError::ProxyConflict { .. }))
            ),
            "{refused:?}"
        );
    }

    /// A game folder, a patch, a chainload mod and a proxy mod, all in one temp folder.
    struct Bench {
        _root: tempfile::TempDir,
        game: Install,
        client: PathBuf,
        backup_root: PathBuf,
        library: Vec<Mod>,
    }

    const ORIGINAL: &[u8] = b"the game's own Astrolabe.dll";
    const CLIENT: &[u8] = b"the client patch";

    impl Bench {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("temp dir");
            let folder = root.path().join("game");
            let plugins = folder.join(Region::Global.data_folder()).join("Plugins");
            fs::create_dir_all(&plugins).expect("plugins");
            fs::write(folder.join(Region::Global.executable()), b"").expect("exe");
            fs::write(plugins.join("Astrolabe.dll"), ORIGINAL).expect("original");
            fs::write(folder.join("config.ini"), "[General]\ngame_version=7.2.0\n").expect("ini");

            let client = root.path().join("client.dll");
            fs::write(&client, CLIENT).expect("client");

            let mods_dir = root.path().join("mods");
            let library = vec![
                library_mod(&mods_dir, "reshade", Loads::Proxy("dxgi.dll")),
                library_mod(&mods_dir, "gi-dlss", Loads::Chainload),
            ];
            for loaded in &library {
                fs::create_dir_all(&loaded.dir).expect("mod dir");
                fs::write(loaded.dir.join("mod.dll"), loaded.id.as_str()).expect("mod file");
            }

            Self {
                game: Install::open(&folder).expect("a game folder"),
                client,
                backup_root: root.path().join("astrolabe").join("global-1"),
                library,
                _root: root,
            }
        }

        fn path(&self, relative: &str) -> PathBuf {
            self.game.folder().join(relative)
        }

        fn astrolabe(&self) -> Vec<u8> {
            fs::read(self.path("GenshinImpact_Data/Plugins/Astrolabe.dll")).expect("astrolabe")
        }

        fn open_shen_plan(&self) -> LaunchPlan {
            let install = with_mods(
                install(ServerMode::LocalServer),
                &["reshade", "gi-dlss"],
                Notice::Unaccepted,
            );
            launch_plan(&install, &self.library, 8080).expect("plans")
        }

        fn stage(&self, plan: &LaunchPlan, files: &mut LaunchFiles) -> Vec<LaunchFiles> {
            let mut saved = Vec::new();
            let mut persist = |files: &LaunchFiles| {
                saved.push(files.clone());
                true
            };
            let client = plan.edition.map(|_| self.client.as_path());
            stage(
                &self.game,
                &plan.mods,
                client,
                &self.backup_root,
                files,
                &mut persist,
            )
            .expect("stages");
            saved
        }

        fn settle(&self, files: &mut LaunchFiles) -> Vec<LaunchFiles> {
            let mut saved = Vec::new();
            let mut persist = |files: &LaunchFiles| {
                saved.push(files.clone());
                true
            };
            settle(&self.game, &self.backup_root, files, &mut persist).expect("settles");
            saved
        }

        fn assert_vanilla(&self) {
            assert_eq!(self.astrolabe(), ORIGINAL, "original back");
            assert!(
                !self.path("AstrolabeOrig.dll").exists(),
                "no AstrolabeOrig.dll"
            );
            assert!(!self.path("dxgi.dll").exists(), "proxy gone");
            assert!(!self.path("mods").exists(), "chainload folder gone");
            let config = fs::read_to_string(self.path(PATCH_CONFIG)).unwrap_or_default();
            assert!(
                !config.contains("gi-dlss"),
                "chainload entry gone: {config}"
            );
        }
    }

    #[test]
    fn an_open_shen_launch_swaps_in_the_patch_and_mods_then_puts_everything_back() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        let saved = bench.stage(&plan, &mut files);

        assert_eq!(bench.astrolabe(), CLIENT, "patch in Plugins");
        assert_eq!(
            fs::read(bench.path("AstrolabeOrig.dll")).expect("orig"),
            ORIGINAL,
            "orig"
        );
        assert_eq!(
            fs::read(bench.path("dxgi.dll")).expect("proxy"),
            b"reshade",
            "proxy"
        );
        assert_eq!(
            fs::read(bench.path("mods/gi-dlss/mod.dll")).expect("chainload"),
            b"gi-dlss",
            "chainload file"
        );
        let config = fs::read_to_string(bench.path(PATCH_CONFIG)).expect("config");
        assert!(
            config.contains("mods/gi-dlss/mod.dll"),
            "chainload entry: {config}"
        );
        let swap = files.swap.clone().expect("swap recorded");
        assert_eq!(swap.game_version, "7.2.0", "version");
        assert_eq!(swap.chainload, ["mods/gi-dlss/mod.dll"], "entries recorded");
        assert!(
            saved
                .iter()
                .any(|record| record.swap.is_some() && record.placement.is_some()),
            "the swap was saved"
        );

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "record cleared: {files:?}");
    }

    #[test]
    fn each_record_is_saved_before_its_files_move() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        let mut seen = Vec::new();
        let mut persist = |record: &LaunchFiles| {
            let proxy = bench.path("dxgi.dll").exists();
            let patched = bench.astrolabe() == CLIENT;
            seen.push((
                record.placement.is_some(),
                record.swap.is_some(),
                proxy,
                patched,
            ));
            true
        };

        stage(
            &bench.game,
            &plan.mods,
            Some(&bench.client),
            &bench.backup_root,
            &mut files,
            &mut persist,
        )
        .expect("stages");

        let placement_first = seen
            .iter()
            .find(|(placement, ..)| *placement)
            .expect("placement");
        let swap_first = seen.iter().find(|(_, swap, ..)| *swap).expect("swap");
        assert!(!placement_first.2, "placement saved before the proxy moved");
        assert!(!swap_first.3, "swap saved before the patch moved");
    }

    #[test]
    fn a_failed_save_moves_no_file() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        let staged = stage(
            &bench.game,
            &plan.mods,
            Some(&bench.client),
            &bench.backup_root,
            &mut files,
            &mut |_| false,
        );

        assert!(
            matches!(staged, Err(LaunchFilesError::NotSaved)),
            "{staged:?}"
        );
        bench.assert_vanilla();
    }

    #[test]
    fn a_failed_swap_undoes_the_mods_already_placed() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        let missing = bench.backup_root.join("no-such-client.dll");

        let staged = stage(
            &bench.game,
            &plan.mods,
            Some(&missing),
            &bench.backup_root,
            &mut files,
            &mut |_| true,
        );

        assert!(staged.is_err(), "missing patch fails");
        bench.assert_vanilla();
        assert!(files.is_clean(), "nothing left recorded: {files:?}");
    }

    #[test]
    fn official_without_mods_touches_and_saves_nothing() {
        let bench = Bench::new();
        let plan =
            launch_plan(&install(ServerMode::Official), &bench.library, 8080).expect("plans");
        let mut files = LaunchFiles::default();

        let saved = bench.stage(&plan, &mut files);
        let settled = bench.settle(&mut files);

        assert!(saved.is_empty() && settled.is_empty(), "no save");
        assert_eq!(bench.astrolabe(), ORIGINAL, "untouched");
        assert!(!bench.path(PATCH_CONFIG).exists(), "no patch config");
    }

    fn crashed_swap(bench: &Bench) -> LaunchFiles {
        LaunchFiles {
            placement: None,
            swap: Some(PatchSwap {
                client_sha256: astrolabe::sha256_file(&bench.client).expect("hash"),
                game_version: "7.2.0".to_owned(),
                chainload: Vec::new(),
            }),
        }
    }

    #[test]
    fn a_crash_right_after_the_swap_was_saved_settles_to_vanilla() {
        let bench = Bench::new();
        let mut files = crashed_swap(&bench);

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "{files:?}");
    }

    #[test]
    fn a_crash_after_the_original_was_copied_settles_to_vanilla() {
        let bench = Bench::new();
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");
        let mut files = crashed_swap(&bench);

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "{files:?}");
    }

    #[test]
    fn a_crash_while_the_game_ran_patched_settles_to_vanilla() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        bench.stage(&plan, &mut files);
        let mut reloaded = files.clone();

        bench.settle(&mut reloaded);

        bench.assert_vanilla();
        assert!(reloaded.is_clean(), "{reloaded:?}");
    }

    #[test]
    fn a_crash_with_mods_half_placed_settles_to_vanilla() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut record = InstallMods::default();
        record
            .record_placement(&plan.mods, bench.game.folder())
            .expect("records");
        fs::write(bench.path("dxgi.dll"), b"reshade").expect("one placed");
        let mut files = LaunchFiles { placement: record.placement, swap: None };

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "{files:?}");
    }

    #[test]
    fn a_new_launch_settles_what_the_last_one_left_first() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = crashed_swap(&bench);
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");

        bench.stage(&plan, &mut files);
        bench.settle(&mut files);

        bench.assert_vanilla();
    }
}

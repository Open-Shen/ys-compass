use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{debug, warn};

use super::ModsError;
use super::library::{CompanionStart, Mod, ModId, ModManifest, ProxyDll};
use crate::openshen::patch_config::GM_OVERLAY;

/// The client patch already is this proxy, so in Open Shen modes other proxies of it chainload.
const ASTROLABE: &str = "Astrolabe.dll";

/// Added to a target's name while it's copied, so the target itself only ever exists whole.
const PART_SUFFIX: &str = ".compass-part";

/// Relative to the game folder, like the patch's `chainload` entries.
pub(super) const CHAINLOAD_DIR: &str = "mods";

/// Which servers the launch goes to: the official ones, or any Open Shen mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Official,
    OpenShen,
}

/// One file to put in the game folder, `to` relative to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileCopy {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanionStep {
    pub id: ModId,
    /// The mod's name, for an error that names the program.
    pub name: String,
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub start: CompanionStart,
}

/// One program a launch starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start<'a> {
    Game,
    Companion(&'a CompanionStep),
}

/// What a launch does with the enabled mods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub copies: Vec<FileCopy>,
    /// Entries for the patch's `chainload` list: `mods/<id>/<file>`.
    pub chainload: Vec<String>,
    pub companions: Vec<CompanionStep>,
    /// `name=n,b` for `WINEDLLOVERRIDES`, read only by the Linux launch.
    pub dll_overrides: Vec<String>,
    /// Mods with nothing that loads on this target, such as a chainload on official servers.
    pub skipped: Vec<ModId>,
    /// The kept GM panel, so an unrecorded `mods/gm_overlay.dll` matching it reads as ours.
    pub kept_gm_overlay: Option<PathBuf>,
}

/// A placed file and its hash, so cleanup leaves a file that changed alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedFile {
    pub from: PathBuf,
    /// Relative to the game folder.
    pub to: PathBuf,
    pub size: u64,
    pub sha256: String,
}

/// The paths a placement writes, persisted before it writes them so a crash is cleaned up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub files: Vec<PlacedFile>,
    /// Folders the placement creates, relative to the game folder, outermost first.
    pub dirs: Vec<PathBuf>,
}

/// The mods half of an install's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstallMods {
    pub enabled: Vec<ModId>,
    /// Should the enabled mods load? Off keeps `enabled` as it is.
    pub others_enabled: bool,
    pub ban_risk_accepted: bool,
    pub placement: Option<Placement>,
    /// Keys a newer version wrote, kept for the save.
    #[serde(flatten)]
    pub extra: toml::Table,
}

enum Dll<'a> {
    Proxy(&'a ProxyDll),
    Chainload(&'a str),
}

/// Decides where each mod goes for `target`.
///
/// Two proxies of one name are refused, and so are two companions that start the game.
pub fn plan(mods: &[Mod], target: Target) -> Result<Plan, ModsError> {
    let mut plan = Plan::default();
    let mut proxies: Vec<(String, &str)> = Vec::new();
    let mut wrapping: Option<&str> = None;
    for loaded in mods {
        let manifest = &loaded.manifest;
        let dll = dll_choice(manifest, target);
        match dll {
            Some(Dll::Proxy(proxy)) => {
                let key = proxy.name.to_ascii_lowercase();
                if let Some((_, holder)) = proxies.iter().find(|(seen, _)| *seen == key) {
                    return Err(ModsError::ProxyConflict {
                        name: proxy.name.clone(),
                        holder: (*holder).to_owned(),
                        other: manifest.name.clone(),
                    });
                }

                proxies.push((key, &manifest.name));
                plan.add_proxy(loaded, proxy);
            }
            Some(Dll::Chainload(file)) => plan.add_chainload(loaded, file),
            None => {}
        }

        // The game a wrapping companion starts can't be given `--server`.
        let companion = manifest.companion.as_ref().filter(|companion| {
            target == Target::Official || companion.start != CompanionStart::Wrapping
        });
        if let Some(companion) = companion {
            if companion.start == CompanionStart::Wrapping {
                if let Some(holder) = wrapping {
                    return Err(ModsError::WrappingConflict {
                        holder: holder.to_owned(),
                        other: manifest.name.clone(),
                    });
                }

                wrapping = Some(&manifest.name);
            }

            plan.companions.push(CompanionStep {
                id: loaded.id.clone(),
                name: manifest.name.clone(),
                exe: loaded.dir.join(&companion.exe),
                args: companion.args.clone(),
                start: companion.start,
            });
        } else if dll.is_none() {
            plan.skipped.push(loaded.id.clone());
        }
    }

    Ok(plan)
}

/// The game and its companions in the order a launch starts them, each group in plan order.
///
/// A wrapping companion takes the game's place, since it starts the game itself.
pub fn start_order(companions: &[CompanionStep]) -> Vec<Start<'_>> {
    let starting = |start: CompanionStart| {
        companions
            .iter()
            .filter(move |step| step.start == start)
            .map(Start::Companion)
    };
    let game = starting(CompanionStart::Wrapping)
        .next()
        .unwrap_or(Start::Game);

    starting(CompanionStart::Before)
        .chain([game])
        .chain(starting(CompanionStart::After))
        .collect()
}

/// Open Shen prefers the chainload, which an `Astrolabe.dll` proxy also becomes.
fn dll_choice(manifest: &ModManifest, target: Target) -> Option<Dll<'_>> {
    match target {
        Target::Official => manifest.proxy.as_ref().map(Dll::Proxy),
        Target::OpenShen => {
            if let Some(chainload) = &manifest.chainload {
                return Some(Dll::Chainload(&chainload.file));
            }

            let proxy = manifest.proxy.as_ref()?;
            if proxy.name.eq_ignore_ascii_case(ASTROLABE) {
                Some(Dll::Chainload(&proxy.file))
            } else {
                Some(Dll::Proxy(proxy))
            }
        }
    }
}

impl Plan {
    fn add_proxy(&mut self, loaded: &Mod, proxy: &ProxyDll) {
        let stem = match proxy.name.rsplit_once('.') {
            Some((stem, extension)) if extension.eq_ignore_ascii_case("dll") => stem,
            _ => &proxy.name,
        };

        self.copies.push(FileCopy {
            from: loaded.dir.join(&proxy.file),
            to: PathBuf::from(&proxy.name),
        });
        self.dll_overrides.push(format!("{stem}=n,b"));
    }

    /// Each mod gets its own folder under `mods/`, so two mods' files never collide.
    fn add_chainload(&mut self, loaded: &Mod, file: &str) {
        let name = Path::new(file).file_name().map_or_else(
            || file.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let entry = format!("{CHAINLOAD_DIR}/{}/{name}", loaded.id);

        self.copies.push(FileCopy {
            from: loaded.dir.join(file),
            to: PathBuf::from(&entry),
        });
        self.chainload.push(entry);
    }

    /// Adds the GM panel at the patch's own entry for it, outside every mod's folder.
    pub fn add_gm_overlay(&mut self, dll: PathBuf) {
        self.copies
            .push(FileCopy { from: dll, to: PathBuf::from(GM_OVERLAY) });
        self.chainload.push(GM_OVERLAY.to_owned());
    }

    pub(crate) fn without_gm_overlay(&self) -> Self {
        let mut plan = self.clone();
        plan.copies.retain(|copy| copy.to != Path::new(GM_OVERLAY));
        plan.chainload.retain(|entry| entry != GM_OVERLAY);

        plan
    }

    /// Refuses any target that already exists, so cleanup never deletes a game file.
    fn placement(&self, game_dir: &Path) -> Result<Placement, ModsError> {
        let mut placement = Placement::default();
        for copy in &self.copies {
            let target = game_dir.join(&copy.to);
            if target.symlink_metadata().is_ok() {
                return Err(ModsError::Occupied(target));
            }

            let mut missing = Vec::new();
            let mut dir = copy.to.parent();
            while let Some(parent) = dir
                && !parent.as_os_str().is_empty()
                && !game_dir.join(parent).exists()
                && !placement.dirs.iter().any(|planned| planned == parent)
            {
                missing.push(parent.to_path_buf());
                dir = parent.parent();
            }

            let (size, sha256) = fingerprint(&copy.from)?;
            placement.dirs.extend(missing.into_iter().rev());
            placement.files.push(PlacedFile {
                from: copy.from.clone(),
                to: copy.to.clone(),
                size,
                sha256,
            });
        }

        Ok(placement)
    }
}

impl Default for InstallMods {
    fn default() -> Self {
        Self {
            enabled: Vec::new(),
            others_enabled: true,
            ban_risk_accepted: false,
            placement: None,
            extra: toml::Table::new(),
        }
    }
}

impl InstallMods {
    /// Lists the enabled mods a launch places.
    pub fn loaded(&self) -> &[ModId] {
        if self.others_enabled {
            &self.enabled
        } else {
            &[]
        }
    }

    /// Records where `plan` writes, to persist before `Placement::place`.
    ///
    /// Refused while the last placement still has files left to clean.
    pub fn record_placement(&mut self, plan: &Plan, game_dir: &Path) -> Result<(), ModsError> {
        if self
            .placement
            .as_ref()
            .is_some_and(|placement| !placement.is_clean())
        {
            return Err(ModsError::Uncleaned);
        }

        self.placement = Some(plan.placement(game_dir)?);

        Ok(())
    }
}

impl Placement {
    /// Copies the recorded files into the game folder.
    ///
    /// A target that appeared since is dropped from the record, so persist it again.
    /// The caller checks the game isn't running from `game_dir`.
    pub fn place(&mut self, game_dir: &Path) -> Result<(), ModsError> {
        for index in 0..self.files.len() {
            let file = &self.files[index];
            let Some(target) = inside(game_dir, &file.to) else {
                return Err(ModsError::BadPath(file.to.display().to_string()));
            };

            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }

            if target.symlink_metadata().is_ok() {
                self.files.remove(index);
                return Err(ModsError::Occupied(target));
            }

            copy_whole(&file.from, &target)?;
        }

        Ok(())
    }

    /// Removes what the placement wrote, keeping only what it couldn't remove.
    ///
    /// A file gone or changed since placing counts as done.
    /// Nothing outside `game_dir` is touched.
    pub fn clean(&mut self, game_dir: &Path) -> Result<(), ModsError> {
        let mut failure = None;
        self.files
            .retain(|file| match remove_if_unchanged(game_dir, file) {
                Ok(()) => false,
                Err(error) => {
                    warn!("can't remove {}: {error}", file.to.display());
                    failure.get_or_insert(error);
                    true
                }
            });

        let mut kept = Vec::new();
        for dir in self.dirs.iter().rev() {
            if self.files.iter().any(|file| file.to.starts_with(dir)) {
                kept.push(dir.clone());
                continue;
            }

            if let Err(error) = remove_dir_if_empty(game_dir, dir) {
                warn!("can't remove {}: {error}", dir.display());
                failure.get_or_insert(error);
                kept.push(dir.clone());
            }
        }

        kept.reverse();
        self.dirs = kept;

        failure.map_or(Ok(()), Err)
    }

    pub fn is_clean(&self) -> bool {
        self.files.is_empty() && self.dirs.is_empty()
    }
}

/// `relative` under `game_dir`, or `None` when it's empty or climbs out.
fn inside(game_dir: &Path, relative: &Path) -> Option<PathBuf> {
    let normal = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)));

    (normal && !relative.as_os_str().is_empty()).then(|| game_dir.join(relative))
}

/// Copies through a temp file beside `target`, then renames it into place.
fn copy_whole(from: &Path, target: &Path) -> io::Result<()> {
    let part = part_path(target);
    let copied = fs::copy(from, &part).and_then(|_| fs::rename(&part, target));
    if copied.is_err() {
        remove_part(target).unwrap_or_else(|error| {
            warn!("can't remove {}: {error}", part.display());
        });
    }

    copied
}

fn part_path(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(PART_SUFFIX);
    PathBuf::from(name)
}

fn remove_part(target: &Path) -> io::Result<()> {
    match fs::remove_file(part_path(target)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn fingerprint(path: &Path) -> io::Result<(u64, String)> {
    let mut hasher = Sha256::new();
    let size = io::copy(&mut File::open(path)?, &mut hasher)?;

    Ok((size, format!("{:x}", hasher.finalize())))
}

fn remove_if_unchanged(game_dir: &Path, file: &PlacedFile) -> Result<(), ModsError> {
    let Some(target) = inside(game_dir, &file.to) else {
        warn!(
            "not cleaning {}, it's outside the game folder",
            file.to.display()
        );
        return Ok(());
    };

    // A copy cut off by a crash only ever left the temp file.
    remove_part(&target)?;

    match fingerprint(&target) {
        Ok((size, sha256)) if size == file.size && sha256 == file.sha256 => {}
        Ok(_) => {
            debug!(
                "keeping {}, it changed since it was placed",
                target.display()
            );
            return Ok(());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }

    match fs::remove_file(&target) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn remove_dir_if_empty(game_dir: &Path, dir: &Path) -> Result<(), ModsError> {
    let Some(path) = inside(game_dir, dir) else {
        warn!(
            "not cleaning {}, it's outside the game folder",
            dir.display()
        );
        return Ok(());
    };

    match fs::remove_dir(&path) {
        Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {
            debug!("keeping {}, something else is in it", path.display());
            Ok(())
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::library::{ChainloadDll, CompanionProgram, Preset};

    fn preset(id: &str, preset: Preset, file: &str) -> Mod {
        Mod {
            id: ModId::try_from(id.to_owned()).expect("valid id"),
            dir: PathBuf::from("/data/mods").join(id),
            manifest: preset.manifest(file),
        }
    }

    fn proxy(id: &str, file: &str, name: &str) -> Mod {
        Mod {
            id: ModId::try_from(id.to_owned()).expect("valid id"),
            dir: PathBuf::from("/data/mods").join(id),
            manifest: ModManifest {
                name: id.to_owned(),
                proxy: Some(ProxyDll { file: file.to_owned(), name: name.to_owned() }),
                chainload: None,
                companion: None,
            },
        }
    }

    fn copy(from: &str, to: &str) -> FileCopy {
        FileCopy { from: PathBuf::from(from), to: PathBuf::from(to) }
    }

    #[test]
    fn reshade_on_official_servers_is_a_proxy_with_an_override() {
        let mods = [preset("reshade", Preset::ReShade, "ReShade64.dll")];

        let plan = plan(&mods, Target::Official).expect("plans");

        assert_eq!(
            plan.copies,
            [copy("/data/mods/reshade/ReShade64.dll", "dxgi.dll")],
            "copy"
        );
        assert_eq!(plan.dll_overrides, ["dxgi=n,b"], "override");
        assert!(
            plan.chainload.is_empty() && plan.skipped.is_empty(),
            "nothing else"
        );
    }

    #[test]
    fn gi_dlss_is_a_proxy_on_official_and_a_chainload_in_open_shen() {
        let mods = [preset("gi-dlss", Preset::GiDlss, "gi_dlss.dll")];

        let official = plan(&mods, Target::Official).expect("plans");
        let open_shen = plan(&mods, Target::OpenShen).expect("plans");

        assert_eq!(
            official.copies,
            [copy("/data/mods/gi-dlss/gi_dlss.dll", "Astrolabe.dll")],
            "official proxy"
        );
        assert_eq!(
            official.dll_overrides,
            ["Astrolabe=n,b"],
            "official override"
        );
        assert_eq!(
            open_shen.copies,
            [copy(
                "/data/mods/gi-dlss/gi_dlss.dll",
                "mods/gi-dlss/gi_dlss.dll"
            )],
            "open shen copy"
        );
        assert_eq!(
            open_shen.chainload,
            ["mods/gi-dlss/gi_dlss.dll"],
            "chainload entry"
        );
        assert!(
            open_shen.dll_overrides.is_empty(),
            "no override for a chainload"
        );
    }

    #[test]
    fn an_astrolabe_proxy_without_a_chainload_variant_chainloads_in_open_shen() {
        let mods = [proxy("dlss", "x64/dlss.dll", "ASTROLABE.DLL")];

        let plan = plan(&mods, Target::OpenShen).expect("plans");

        assert_eq!(
            plan.copies,
            [copy("/data/mods/dlss/x64/dlss.dll", "mods/dlss/dlss.dll")],
            "copy"
        );
        assert_eq!(plan.chainload, ["mods/dlss/dlss.dll"], "chainload entry");
    }

    #[test]
    fn other_proxies_stay_proxies_in_open_shen() {
        let mods = [preset("reshade", Preset::ReShade, "ReShade64.dll")];

        let plan = plan(&mods, Target::OpenShen).expect("plans");

        assert_eq!(
            plan.copies,
            [copy("/data/mods/reshade/ReShade64.dll", "dxgi.dll")],
            "copy"
        );
        assert!(plan.chainload.is_empty(), "no chainload");
    }

    #[test]
    fn a_chainload_only_mod_is_skipped_on_official_servers() {
        let gm = Mod {
            id: ModId::try_from("panel".to_owned()).expect("valid id"),
            dir: PathBuf::from("/data/mods/panel"),
            manifest: ModManifest {
                name: "Panel".to_owned(),
                proxy: None,
                chainload: Some(ChainloadDll { file: "panel.dll".to_owned() }),
                companion: None,
            },
        };

        let plan = plan(&[gm], Target::Official).expect("plans");

        assert!(plan.copies.is_empty(), "nothing copied");
        assert_eq!(
            plan.skipped,
            [ModId::try_from("panel".to_owned()).expect("valid id")],
            "skipped"
        );
    }

    #[test]
    fn two_proxies_of_one_name_conflict_naming_the_holder() {
        let mods = [
            preset("reshade", Preset::ReShade, "ReShade64.dll"),
            proxy("other", "other.dll", "DXGI.dll"),
        ];

        let refused = plan(&mods, Target::Official);

        assert!(
            matches!(
                refused,
                Err(ModsError::ProxyConflict { ref holder, ref other, .. })
                    if holder == "ReShade" && other == "other"
            ),
            "conflict: {refused:?}"
        );
    }

    #[test]
    fn two_astrolabe_proxies_dont_conflict_in_open_shen() {
        let mods = [
            proxy("one", "one.dll", "Astrolabe.dll"),
            proxy("two", "two.dll", "Astrolabe.dll"),
        ];

        assert!(plan(&mods, Target::Official).is_err(), "official conflict");
        let open_shen = plan(&mods, Target::OpenShen).expect("both chainload");
        assert_eq!(
            open_shen.chainload,
            ["mods/one/one.dll", "mods/two/two.dll"],
            "entries"
        );
    }

    #[test]
    fn companions_start_from_the_library_on_every_target() {
        let mut mods = [preset("xxmi", Preset::Xxmi, "xxmi.exe")];
        mods[0].manifest.companion = Some(CompanionProgram {
            exe: "xxmi.exe".to_owned(),
            args: vec!["--nogui".to_owned()],
            start: CompanionStart::Before,
        });

        for target in [Target::Official, Target::OpenShen] {
            let plan = plan(&mods, target).expect("plans");
            assert_eq!(
                plan.companions,
                [CompanionStep {
                    id: ModId::try_from("xxmi".to_owned()).expect("valid id"),
                    name: "XXMI".to_owned(),
                    exe: PathBuf::from("/data/mods/xxmi/xxmi.exe"),
                    args: vec!["--nogui".to_owned()],
                    start: CompanionStart::Before,
                }],
                "companion on {target:?}"
            );
            assert!(plan.skipped.is_empty(), "not skipped on {target:?}");
        }
    }

    #[test]
    fn a_wrapping_companion_is_skipped_on_open_shen_servers() {
        let mods = [preset("unlocker", Preset::FpsUnlocker, "unlocker.exe")];

        let official = plan(&mods, Target::Official).expect("plans");
        let open_shen = plan(&mods, Target::OpenShen).expect("plans");

        assert_eq!(official.companions.len(), 1, "starts on official");
        assert!(open_shen.companions.is_empty(), "no companion in open shen");
        assert_eq!(
            open_shen.skipped,
            [ModId::try_from("unlocker".to_owned()).expect("valid id")],
            "skipped in open shen"
        );
    }

    fn companion(id: &str, start: CompanionStart) -> Mod {
        Mod {
            id: ModId::try_from(id.to_owned()).expect("valid id"),
            dir: PathBuf::from("/data/mods").join(id),
            manifest: ModManifest {
                name: id.to_owned(),
                proxy: None,
                chainload: None,
                companion: Some(CompanionProgram {
                    exe: format!("{id}.exe"),
                    args: Vec::new(),
                    start,
                }),
            },
        }
    }

    fn names(order: &[Start<'_>]) -> Vec<String> {
        order
            .iter()
            .map(|start| match start {
                Start::Game => "game".to_owned(),
                Start::Companion(step) => step.id.to_string(),
            })
            .collect()
    }

    #[test]
    fn two_wrapping_companions_conflict_naming_the_holder() {
        let mods = [
            companion("unlocker", CompanionStart::Wrapping),
            companion("loader", CompanionStart::Before),
            companion("other", CompanionStart::Wrapping),
        ];

        let refused = plan(&mods, Target::Official);

        assert!(
            matches!(
                refused,
                Err(ModsError::WrappingConflict { ref holder, ref other })
                    if holder == "unlocker" && other == "other"
            ),
            "conflict: {refused:?}"
        );
    }

    #[test]
    fn companions_start_before_then_the_game_then_after_in_plan_order() {
        let mods = [
            companion("late-b", CompanionStart::After),
            companion("early-b", CompanionStart::Before),
            companion("late-a", CompanionStart::After),
            companion("early-a", CompanionStart::Before),
        ];
        let plan = plan(&mods, Target::OpenShen).expect("plans");

        let order = start_order(&plan.companions);

        let expected = ["early-b", "early-a", "game", "late-b", "late-a"];
        assert_eq!(names(&order), expected);
    }

    #[test]
    fn a_wrapping_companion_starts_in_the_games_place() {
        let mods = [
            companion("overlay", CompanionStart::After),
            companion("unlocker", CompanionStart::Wrapping),
            companion("loader", CompanionStart::Before),
        ];
        let plan = plan(&mods, Target::Official).expect("plans");

        let order = start_order(&plan.companions);

        assert_eq!(names(&order), ["loader", "unlocker", "overlay"]);
    }

    struct Game {
        temp: tempfile::TempDir,
        dir: PathBuf,
        plan: Plan,
    }

    fn game_with_two_mods() -> Game {
        let temp = tempfile::tempdir().expect("temp dir");
        let library = temp.path().join("library");
        let dir = temp.path().join("game");
        fs::create_dir_all(&library).expect("library");
        fs::create_dir_all(dir.join("mods/someone-else")).expect("game with a mods folder");
        fs::write(library.join("ReShade64.dll"), "reshade").expect("reshade");
        fs::write(library.join("gi_dlss.dll"), "dlss").expect("dlss");

        let plan = Plan {
            copies: vec![
                FileCopy {
                    from: library.join("ReShade64.dll"),
                    to: PathBuf::from("dxgi.dll"),
                },
                FileCopy {
                    from: library.join("gi_dlss.dll"),
                    to: Path::new("mods").join("gi-dlss").join("gi_dlss.dll"),
                },
            ],
            ..Plan::default()
        };

        Game { temp, dir, plan }
    }

    fn sha256_of(text: &str) -> String {
        format!("{:x}", Sha256::digest(text.as_bytes()))
    }

    #[test]
    fn placing_records_every_path_and_cleaning_removes_them() {
        let game = game_with_two_mods();

        let mut placement = game.plan.placement(&game.dir).expect("record");
        assert_eq!(
            placement,
            Placement {
                files: vec![
                    PlacedFile {
                        from: game.plan.copies[0].from.clone(),
                        to: PathBuf::from("dxgi.dll"),
                        size: 7,
                        sha256: sha256_of("reshade"),
                    },
                    PlacedFile {
                        from: game.plan.copies[1].from.clone(),
                        to: game.plan.copies[1].to.clone(),
                        size: 4,
                        sha256: sha256_of("dlss"),
                    },
                ],
                dirs: vec![Path::new("mods").join("gi-dlss")],
            },
            "record lists files with their hashes and only the folders it creates"
        );

        placement.place(&game.dir).expect("places");
        assert_eq!(
            fs::read_to_string(game.dir.join("dxgi.dll")).expect("placed"),
            "reshade",
            "proxy"
        );
        assert!(
            game.dir.join("mods/gi-dlss/gi_dlss.dll").is_file(),
            "chainload placed"
        );

        placement.clean(&game.dir).expect("cleans");
        assert!(placement.is_clean(), "record emptied");
        assert!(!game.dir.join("dxgi.dll").exists(), "proxy removed");
        assert!(
            !game.dir.join("mods/gi-dlss").exists(),
            "created folder removed"
        );
        assert!(
            game.dir.join("mods/someone-else").is_dir(),
            "existing folders kept"
        );
    }

    #[test]
    fn a_target_that_already_exists_is_refused_before_anything_moves() {
        let game = game_with_two_mods();
        fs::write(game.dir.join("dxgi.dll"), "the game's own").expect("existing file");

        let refused = game.plan.placement(&game.dir);

        assert!(
            matches!(refused, Err(ModsError::Occupied(_))),
            "refused: {refused:?}"
        );
        assert_eq!(
            fs::read_to_string(game.dir.join("dxgi.dll")).expect("still there"),
            "the game's own",
            "untouched"
        );
    }

    #[test]
    fn a_recorded_placement_cut_short_by_a_crash_still_cleans_up() {
        let game = game_with_two_mods();
        let mut placement = game.plan.placement(&game.dir).expect("record");
        fs::copy(&game.plan.copies[0].from, game.dir.join("dxgi.dll")).expect("first copy only");

        placement.clean(&game.dir).expect("cleans what got placed");

        assert!(placement.is_clean(), "record emptied");
        assert!(!game.dir.join("dxgi.dll").exists(), "placed file removed");
        assert!(
            game.dir.join("mods/someone-else").is_dir(),
            "existing folders kept"
        );
    }

    #[test]
    fn placing_leaves_no_temp_copy_beside_a_placed_file() {
        let game = game_with_two_mods();
        let mut placement = game.plan.placement(&game.dir).expect("record");

        placement.place(&game.dir).expect("places");

        assert!(
            !part_path(&game.dir.join("dxgi.dll")).exists(),
            "no temp copy"
        );
        assert_eq!(
            fs::read_to_string(game.dir.join("dxgi.dll")).expect("placed"),
            "reshade"
        );
    }

    #[test]
    fn a_copy_cut_off_midway_leaves_only_a_temp_file_that_cleaning_removes() {
        let game = game_with_two_mods();
        let mut placement = game.plan.placement(&game.dir).expect("record");
        let part = part_path(&game.dir.join("dxgi.dll"));
        fs::write(&part, "resh").expect("half a copy");

        placement.clean(&game.dir).expect("cleans");

        assert!(!part.exists(), "temp copy removed");
        assert!(!game.dir.join("dxgi.dll").exists(), "never placed");
        assert!(placement.is_clean(), "record emptied");
    }

    #[test]
    fn a_failed_copy_leaves_neither_the_target_nor_a_temp_copy() {
        let game = game_with_two_mods();
        let mut placement = game.plan.placement(&game.dir).expect("record");
        fs::remove_file(&game.plan.copies[0].from).expect("source gone");

        let placed = placement.place(&game.dir);

        assert!(placed.is_err(), "copy fails");
        let target = game.dir.join("dxgi.dll");
        assert!(!target.exists(), "no target");
        assert!(!part_path(&target).exists(), "no temp copy");
    }

    #[test]
    fn cleaning_leaves_a_file_that_changed_since_it_was_placed() {
        let game = game_with_two_mods();
        let mut placement = game.plan.placement(&game.dir).expect("record");
        placement.place(&game.dir).expect("places");
        fs::write(game.dir.join("dxgi.dll"), "the user's own").expect("replaced by hand");

        placement.clean(&game.dir).expect("cleans");

        assert_eq!(
            fs::read_to_string(game.dir.join("dxgi.dll")).expect("kept"),
            "the user's own",
            "changed file kept"
        );
        assert!(placement.is_clean(), "dropped from the record");
    }

    #[test]
    fn a_file_that_appears_before_placing_is_dropped_from_the_record() {
        let game = game_with_two_mods();
        let mut placement = game.plan.placement(&game.dir).expect("record");
        fs::write(game.dir.join("dxgi.dll"), "someone else's").expect("appears");

        let refused = placement.place(&game.dir);

        assert!(
            matches!(refused, Err(ModsError::Occupied(_))),
            "refused: {refused:?}"
        );
        assert!(
            placement
                .files
                .iter()
                .all(|file| file.to != Path::new("dxgi.dll")),
            "dropped from the record"
        );

        placement.clean(&game.dir).expect("cleans");
        assert_eq!(
            fs::read_to_string(game.dir.join("dxgi.dll")).expect("kept"),
            "someone else's",
            "never deleted"
        );
    }

    #[test]
    fn cleaning_never_touches_a_path_outside_the_game_folder() {
        let game = game_with_two_mods();
        let outside = game.temp.path().join("outside.dll");
        fs::write(&outside, "reshade").expect("outside file");
        let mut placement = Placement {
            files: vec![PlacedFile {
                from: game.plan.copies[0].from.clone(),
                to: Path::new("..").join("outside.dll"),
                size: 7,
                sha256: sha256_of("reshade"),
            }],
            dirs: vec![PathBuf::from("..")],
        };

        let cleaned = placement.clean(&game.dir);

        assert!(outside.is_file(), "outside file kept: {cleaned:?}");
        assert!(game.dir.is_dir(), "game folder kept");
    }

    #[test]
    fn a_mods_table_saved_before_the_master_switch_reads_with_other_mods_on() {
        let mods: InstallMods = toml::from_str("enabled = [\"reshade\"]").expect("parses");

        assert!(mods.others_enabled, "on by default");
        assert_eq!(mods.loaded().len(), 1, "reshade loads");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_removal_stays_in_the_record_and_blocks_the_next_placement() {
        use std::os::unix::fs::PermissionsExt;

        let game = game_with_two_mods();
        let mut mods = InstallMods::default();
        mods.record_placement(&game.plan, &game.dir)
            .expect("record");
        let placement = mods.placement.as_mut().expect("recorded");
        placement.place(&game.dir).expect("places");

        let locked = fs::Permissions::from_mode(0o555);
        fs::set_permissions(&game.dir, locked).expect("lock the game folder");
        let cleaned = placement.clean(&game.dir);
        let unlocked = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&game.dir, unlocked).expect("unlock the game folder");

        assert!(cleaned.is_err(), "clean reports the failure");
        assert!(
            !game.dir.join("mods/gi-dlss/gi_dlss.dll").exists(),
            "later files still removed"
        );
        let left: Vec<&Path> = placement
            .files
            .iter()
            .map(|file| file.to.as_path())
            .collect();
        assert_eq!(left, [Path::new("dxgi.dll")], "only the stuck file left");

        let refused = mods.record_placement(&game.plan, &game.dir);
        assert!(
            matches!(refused, Err(ModsError::Uncleaned)),
            "refused: {refused:?}"
        );
    }
}

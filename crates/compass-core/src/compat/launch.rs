use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::CompatError;
use super::runners::{Runner, RunnerId, RunnerSource};

const ENTRY_POINT: &str = "_v2-entry-point";
const VERB_WAIT: &str = "waitforexitandrun";
const VERB_RUN: &str = "run";
const DLL_OVERRIDES: &str = "WINEDLLOVERRIDES";
const COMMAND_MARKER: &str = "%command%";

/// Relative to a Proton runner's folder.
const WINESERVER: &str = "files/bin/wineserver";

/// Genshin has no use for Steam's client DLL.
const BASE_DLL_OVERRIDE: &str = "lsteamclient=d";

/// Keeps Proton's xalia helper out of the game.
const STEAM_COMPAT_CONFIG: &str = "noxalia";

/// Name the prefix Compass boots and stops; a user value moves the game out of it.
pub const PREFIX_ENV: [&str; 2] = ["WINEPREFIX", "STEAM_COMPAT_DATA_PATH"];

/// Set every launch; a user value hides the game or runner from Proton, or flips the arch.
pub const RUNTIME_ENV: [&str; 4] = [
    "WINEARCH",
    "STEAM_COMPAT_INSTALL_PATH",
    "STEAM_COMPAT_LIBRARY_PATHS",
    "STEAM_COMPAT_TOOL_PATHS",
];

/// Whether a companion program runs in the prefix beside the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Companion {
    Off,
    On,
}

/// The launch wrappers an install turned on.
///
/// The UI disables the ones `find_on_path` can't find.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wrappers {
    pub gamemode: bool,
    pub mangohud: bool,
    pub gamescope: bool,
    pub gamescope_args: String,
    /// A shell line with `%command%` where the launch command goes, or empty.
    pub command_template: String,
    /// Keys a newer version wrote, kept for the save.
    #[serde(flatten)]
    pub extra: toml::Table,
}

/// The Linux half of an install's settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinuxOptions {
    pub runner: Option<RunnerId>,
    pub prefix: Option<PathBuf>,
    pub wrappers: Wrappers,
    /// Keys a newer version wrote, kept for the save.
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl LinuxOptions {
    /// The Proton prefix folder, the one holding `pfx`.
    ///
    /// Another launcher's `.../pfx` is taken as the folder above it.
    pub fn prefix_dir(&self, prefixes_root: &Path, install_id: &str) -> PathBuf {
        let Some(prefix) = &self.prefix else {
            return prefixes_root.join(install_id);
        };

        match prefix.parent() {
            Some(parent) if prefix.file_name() == Some("pfx".as_ref()) => parent.to_owned(),
            _ => prefix.clone(),
        }
    }
}

/// Everything the launch command is built from.
#[derive(Clone, Copy, Debug)]
pub struct LaunchInput<'a> {
    pub install_dir: &'a Path,
    /// Relative to `install_dir`: `GenshinImpact.exe`.
    pub exe: &'a str,
    pub args: &'a [String],
    pub runner: &'a Runner,
    pub prefix: &'a Path,
    /// Holds one folder per runtime edition: `steamrt3/`, `steamrt4/`.
    pub steamrt_root: &'a Path,
    pub wrappers: &'a Wrappers,
    /// `name=n,b` entries from the mods, merged after `lsteamclient=d`.
    pub dll_overrides: &'a [String],
    pub companion: Companion,
    /// The install's own variables, which win over everything Compass sets.
    pub env: &'a BTreeMap<String, String>,
}

/// A program to spawn, with the variables to add to the inherited environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: PathBuf,
}

impl LaunchCommand {
    fn from_words(mut words: Vec<String>, env: BTreeMap<String, String>, cwd: &Path) -> Self {
        let program = words.remove(0);

        Self { program, args: words, env, cwd: cwd.to_path_buf() }
    }

    pub fn command(&self) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(&self.program);
        command
            .args(&self.args)
            .envs(&self.env)
            .current_dir(&self.cwd);

        command
    }

    /// Runs the command to the end, failing on a non-zero exit.
    pub async fn run(&self) -> Result<(), CompatError> {
        let status = self.command().status().await?;
        if !status.success() {
            return Err(CompatError::Failed { program: self.program.clone(), status });
        }

        Ok(())
    }
}

/// The game's launch command: Proton in the runtime it asks for or on the host, or system Wine.
pub fn launch_command(input: &LaunchInput<'_>) -> Result<LaunchCommand, CompatError> {
    let mut game = vec![game_path(input)];
    game.extend(input.args.iter().cloned());

    let verb = match input.companion {
        Companion::Off => VERB_WAIT,
        Companion::On => VERB_RUN,
    };

    let mut words = match input.runner.source {
        RunnerSource::SystemWine => wine_words(input.runner, game),
        RunnerSource::Downloaded | RunnerSource::Steam => proton_words(input, verb, game),
    };

    let wrappers = input.wrappers;
    if wrappers.gamemode {
        words.insert(0, "gamemoderun".to_owned());
    }

    if wrappers.gamescope {
        let mut gamescope = vec!["gamescope".to_owned()];
        gamescope.extend(
            wrappers
                .gamescope_args
                .split_whitespace()
                .map(str::to_owned),
        );
        gamescope.push("--".to_owned());
        words.splice(0..0, gamescope);
    }

    if !wrappers.command_template.trim().is_empty() {
        let command = words
            .iter()
            .map(|word| shell_quote(word))
            .collect::<Vec<_>>()
            .join(" ");
        words = vec![
            "sh".to_owned(),
            "-c".to_owned(),
            fill_template(&wrappers.command_template, &command),
        ];
    }

    let mut env = base_env(input)?;
    if wrappers.mangohud {
        env.insert("MANGOHUD".to_owned(), "1".to_owned());
    }

    apply_user_env(&mut env, input);

    Ok(LaunchCommand::from_words(words, env, input.install_dir))
}

/// Boots a new prefix so `pfx/user.reg` exists before Compass writes registry keys into it.
pub fn first_run_command(input: &LaunchInput<'_>) -> Result<LaunchCommand, CompatError> {
    let words = match input.runner.source {
        RunnerSource::SystemWine => wine_words(
            input.runner,
            vec!["wineboot".to_owned(), "--init".to_owned()],
        ),
        RunnerSource::Downloaded | RunnerSource::Steam => {
            proton_words(input, VERB_RUN, vec!["wineboot".to_owned()])
        }
    };

    let mut env = base_env(input)?;
    apply_user_env(&mut env, input);

    Ok(LaunchCommand::from_words(words, env, input.install_dir))
}

/// A companion program in the game's prefix, run outside the runtime from its own folder.
pub fn companion_command(
    input: &LaunchInput<'_>,
    exe: &Path,
    args: &[String],
) -> Result<LaunchCommand, CompatError> {
    let mut words = match input.runner.source {
        RunnerSource::SystemWine => wine_words(input.runner, vec![exe.display().to_string()]),
        RunnerSource::Downloaded | RunnerSource::Steam => {
            if exe.to_string_lossy().contains(':') {
                return Err(CompatError::ColonInPath(exe.to_path_buf()));
            }

            vec![
                input.runner.path.join("proton").display().to_string(),
                VERB_RUN.to_owned(),
                format!("z:\\{}", exe.display()),
            ]
        }
    };

    words.extend(args.iter().cloned());

    let mut env = base_env(input)?;
    apply_user_env(&mut env, input);

    let folder = exe.parent().unwrap_or(input.install_dir);

    Ok(LaunchCommand::from_words(words, env, folder))
}

/// Stops every program left in the prefix, so the next `waitforexitandrun` doesn't wait on one.
pub fn stop_prefix_command(input: &LaunchInput<'_>) -> LaunchCommand {
    let wineserver = match input.runner.source {
        RunnerSource::SystemWine => "wineserver".to_owned(),
        RunnerSource::Downloaded | RunnerSource::Steam => {
            input.runner.path.join(WINESERVER).display().to_string()
        }
    };
    let pfx = input.prefix.join("pfx").display().to_string();
    let env = BTreeMap::from([("WINEPREFIX".to_owned(), pfx)]);

    LaunchCommand::from_words(vec![wineserver, "-k".to_owned()], env, input.prefix)
}

pub fn needs_first_run(prefix: &Path) -> bool {
    !prefix.join("pfx").join("user.reg").exists()
}

pub fn find_on_path(binary: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;

    env::split_paths(&path)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
}

/// Proton sees `z:\` plus the Unix path, slashes and all: `z:\/games/GI/GenshinImpact.exe`.
fn game_path(input: &LaunchInput<'_>) -> String {
    match input.runner.source {
        RunnerSource::SystemWine => input.install_dir.join(input.exe).display().to_string(),
        RunnerSource::Downloaded | RunnerSource::Steam => {
            format!("z:\\{}/{}", input.install_dir.display(), input.exe)
        }
    }
}

fn proton_words(input: &LaunchInput<'_>, verb: &str, command: Vec<String>) -> Vec<String> {
    let mut words = match input.runner.runtime {
        Some(runtime) => vec![
            input
                .steamrt_root
                .join(runtime.edition())
                .join(ENTRY_POINT)
                .display()
                .to_string(),
            format!("--verb={verb}"),
            "--".to_owned(),
        ],
        None => Vec::new(),
    };

    words.push(input.runner.path.join("proton").display().to_string());
    words.push(verb.to_owned());
    words.extend(command);

    words
}

fn wine_words(runner: &Runner, command: Vec<String>) -> Vec<String> {
    let mut words = vec![runner.path.display().to_string()];
    words.extend(command);

    words
}

/// Steam appends `%command%` to a template that doesn't name it.
fn fill_template(template: &str, command: &str) -> String {
    if template.contains(COMMAND_MARKER) {
        template.replace(COMMAND_MARKER, command)
    } else {
        format!("{} {command}", template.trim_end())
    }
}

fn base_env(input: &LaunchInput<'_>) -> Result<BTreeMap<String, String>, CompatError> {
    let pfx = input.prefix.join("pfx");
    let mut env = BTreeMap::from([("WINEPREFIX".to_owned(), pfx.display().to_string())]);
    if input.runner.source == RunnerSource::SystemWine {
        return Ok(env);
    }

    for path in [input.install_dir, &pfx] {
        if path.to_string_lossy().contains(':') {
            return Err(CompatError::ColonInPath(path.to_path_buf()));
        }
    }

    let install = input.install_dir.display();
    let prefix = input.prefix.display();
    let proton = [
        ("WINEARCH", "win64".to_owned()),
        ("SteamOS", "1".to_owned()),
        ("STEAM_COMPAT_DATA_PATH", prefix.to_string()),
        ("STEAM_COMPAT_INSTALL_PATH", install.to_string()),
        ("STEAM_COMPAT_CLIENT_INSTALL_PATH", String::new()),
        (
            "STEAM_COMPAT_TOOL_PATHS",
            input.runner.path.display().to_string(),
        ),
        (
            "STEAM_COMPAT_LIBRARY_PATHS",
            format!("{install}:{}", pfx.display()),
        ),
        (
            "STEAM_COMPAT_SHADER_PATH",
            input.prefix.join("shadercache").display().to_string(),
        ),
        ("STEAM_COMPAT_APP_ID", "0".to_owned()),
        ("SteamGameId", "0".to_owned()),
        ("PROTONFIXES_DISABLE", "1".to_owned()),
        ("STEAM_COMPAT_CONFIG", STEAM_COMPAT_CONFIG.to_owned()),
    ];
    env.extend(proton.map(|(key, value)| (key.to_owned(), value)));

    Ok(env)
}

/// Lays the user's variables over `env`, merging their `WINEDLLOVERRIDES` instead of replacing.
fn apply_user_env(env: &mut BTreeMap<String, String>, input: &LaunchInput<'_>) {
    let mut overrides = vec![BASE_DLL_OVERRIDE];
    overrides.extend(input.dll_overrides.iter().map(String::as_str));
    overrides.extend(input.env.get(DLL_OVERRIDES).map(String::as_str));

    for (key, value) in input.env {
        env.insert(key.clone(), value.clone());
    }

    env.insert(DLL_OVERRIDES.to_owned(), merge_dll_overrides(&overrides));
}

/// Merges override lists per DLL, a later entry replacing an earlier one in place.
///
/// `d3d11,dxgi=n,b` counts as one entry for each DLL it names.
fn merge_dll_overrides(lists: &[&str]) -> String {
    let mut merged: Vec<(String, String)> = Vec::new();
    for entry in lists.iter().flat_map(|list| list.split(';')) {
        let (dlls, mode) = match entry.split_once('=') {
            Some((dlls, mode)) => (dlls, Some(mode.trim())),
            None => (entry, None),
        };

        for dll in dlls.split(',').map(str::trim).filter(|dll| !dll.is_empty()) {
            let single = mode.map_or_else(|| dll.to_owned(), |mode| format!("{dll}={mode}"));
            let key = dll.to_ascii_lowercase();
            match merged.iter_mut().find(|(seen, _)| *seen == key) {
                Some(slot) => slot.1 = single,
                None => merged.push((key, single)),
            }
        }
    }

    merged
        .into_iter()
        .map(|(_, entry)| entry)
        .collect::<Vec<_>>()
        .join(";")
}

fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::SteamRuntime;

    #[test]
    fn a_prefix_named_pfx_resolves_to_the_folder_above_it() {
        let options = |prefix: &str| LinuxOptions {
            prefix: Some(PathBuf::from(prefix)),
            ..LinuxOptions::default()
        };
        let root = Path::new("/data/prefixes");

        let twintail = options("/ttl/prefixes/hk4e_global/abc/pfx");
        assert_eq!(
            twintail.prefix_dir(root, "1"),
            Path::new("/ttl/prefixes/hk4e_global/abc")
        );
        let trailing = options("/ttl/abc/pfx/");
        assert_eq!(trailing.prefix_dir(root, "1"), Path::new("/ttl/abc"));
        let own = options("/games/prefix");
        assert_eq!(own.prefix_dir(root, "1"), Path::new("/games/prefix"));
        assert_eq!(
            LinuxOptions::default().prefix_dir(root, "1"),
            root.join("1")
        );
    }

    struct Fixture {
        runner: Runner,
        install_dir: PathBuf,
        wrappers: Wrappers,
        args: Vec<String>,
        dll_overrides: Vec<String>,
        companion: Companion,
        env: BTreeMap<String, String>,
    }

    impl Fixture {
        fn proton() -> Self {
            Self::with_runner(Runner {
                name: "GE-Proton10-26".to_owned(),
                path: PathBuf::from("/data/runners/GE-Proton10-26"),
                source: RunnerSource::Downloaded,
                runtime: Some(SteamRuntime::Sniper),
            })
        }

        fn wine() -> Self {
            Self::with_runner(Runner {
                name: "System Wine".to_owned(),
                path: PathBuf::from("/usr/bin/wine"),
                source: RunnerSource::SystemWine,
                runtime: None,
            })
        }

        fn with_runner(runner: Runner) -> Self {
            Self {
                runner,
                install_dir: PathBuf::from("/games/GI"),
                wrappers: Wrappers::default(),
                args: vec!["-screen-fullscreen".to_owned()],
                dll_overrides: Vec::new(),
                companion: Companion::Off,
                env: BTreeMap::new(),
            }
        }

        fn input(&self) -> LaunchInput<'_> {
            LaunchInput {
                install_dir: &self.install_dir,
                exe: "GenshinImpact.exe",
                args: &self.args,
                runner: &self.runner,
                prefix: Path::new("/data/prefixes/main"),
                steamrt_root: Path::new("/data/steamrt"),
                wrappers: &self.wrappers,
                dll_overrides: &self.dll_overrides,
                companion: self.companion,
                env: &self.env,
            }
        }

        fn launch(&self) -> LaunchCommand {
            launch_command(&self.input()).expect("builds")
        }
    }

    fn shown(base: &str, rest: &str) -> String {
        Path::new(base).join(rest).display().to_string()
    }

    fn entry_point() -> String {
        entry_point_of("steamrt3")
    }

    fn entry_point_of(edition: &str) -> String {
        let root = Path::new("/data/steamrt").join(edition);

        root.join("_v2-entry-point").display().to_string()
    }

    fn proton_script() -> String {
        shown("/data/runners/GE-Proton10-26", "proton")
    }

    fn proton_args() -> Vec<String> {
        vec![
            "--verb=waitforexitandrun".to_owned(),
            "--".to_owned(),
            proton_script(),
            "waitforexitandrun".to_owned(),
            r"z:\/games/GI/GenshinImpact.exe".to_owned(),
            "-screen-fullscreen".to_owned(),
        ]
    }

    fn env_of(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn proton_launches_through_the_runtime_with_the_full_environment() {
        let command = Fixture::proton().launch();
        let pfx = shown("/data/prefixes/main", "pfx");
        let library_paths = format!("/games/GI:{pfx}");
        let shader_path = shown("/data/prefixes/main", "shadercache");

        assert_eq!(command.program, entry_point(), "program");
        assert_eq!(command.args, proton_args(), "args");
        assert_eq!(command.cwd, Path::new("/games/GI"), "cwd");
        assert_eq!(
            command.env,
            env_of(&[
                ("WINEPREFIX", &pfx),
                ("WINEARCH", "win64"),
                ("SteamOS", "1"),
                ("STEAM_COMPAT_DATA_PATH", "/data/prefixes/main"),
                ("STEAM_COMPAT_INSTALL_PATH", "/games/GI"),
                ("STEAM_COMPAT_CLIENT_INSTALL_PATH", ""),
                ("STEAM_COMPAT_TOOL_PATHS", "/data/runners/GE-Proton10-26"),
                ("STEAM_COMPAT_LIBRARY_PATHS", &library_paths),
                ("STEAM_COMPAT_SHADER_PATH", &shader_path),
                ("STEAM_COMPAT_APP_ID", "0"),
                ("SteamGameId", "0"),
                ("PROTONFIXES_DISABLE", "1"),
                ("STEAM_COMPAT_CONFIG", "noxalia"),
                ("WINEDLLOVERRIDES", "lsteamclient=d"),
            ]),
            "environment"
        );
    }

    #[test]
    fn every_reserved_name_is_one_a_proton_launch_sets() {
        let command = Fixture::proton().launch();

        for name in PREFIX_ENV.iter().chain(&RUNTIME_ENV) {
            assert!(command.env.contains_key(*name), "{name}");
        }
    }

    #[test]
    fn a_proton_that_wants_no_sniper_runs_without_the_runtime() {
        let mut fixture = Fixture::proton();
        fixture.runner.runtime = None;

        let command = fixture.launch();

        assert_eq!(command.program, proton_script(), "program");
        assert_eq!(command.args, proton_args()[3..], "args");
    }

    #[test]
    fn a_proton_that_wants_steamrt4_runs_in_its_own_runtime_folder() {
        let mut fixture = Fixture::proton();
        fixture.runner.runtime = Some(SteamRuntime::Steamrt4);

        let command = fixture.launch();

        assert_eq!(command.program, entry_point_of("steamrt4"), "program");
        assert_eq!(command.args, proton_args(), "args");
    }

    #[test]
    fn a_companion_switches_the_verb_to_run() {
        let mut fixture = Fixture::proton();
        fixture.companion = Companion::On;

        let command = fixture.launch();

        assert_eq!(command.args[0], "--verb=run", "runtime verb");
        assert_eq!(command.args[3], "run", "proton verb");
    }

    #[test]
    fn gamemode_wraps_the_runtime() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.gamemode = true;

        let command = fixture.launch();

        assert_eq!(command.program, "gamemoderun", "program");
        assert_eq!(command.args[0], entry_point(), "runtime next");
        assert_eq!(command.args[1..], proton_args(), "rest unchanged");
    }

    #[test]
    fn gamescope_wraps_gamemode_with_its_own_arguments() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.gamemode = true;
        fixture.wrappers.gamescope = true;
        fixture.wrappers.gamescope_args = " -W 1920  -H 1080 ".to_owned();

        let command = fixture.launch();

        assert_eq!(command.program, "gamescope", "program");
        assert_eq!(
            command.args[..7],
            [
                "-W",
                "1920",
                "-H",
                "1080",
                "--",
                "gamemoderun",
                &entry_point()
            ],
            "gamescope args, then gamemode, then the runtime"
        );
    }

    #[test]
    fn mangohud_only_sets_its_variable() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.mangohud = true;

        let command = fixture.launch();

        assert_eq!(
            command.env.get("MANGOHUD").map(String::as_str),
            Some("1"),
            "MANGOHUD"
        );
        assert_eq!(command.args, proton_args(), "args unchanged");
    }

    #[test]
    fn a_template_runs_the_quoted_command_through_sh() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.command_template = "strace -f %command% 2>/tmp/log".to_owned();

        let command = fixture.launch();
        let quoted = format!(
            r"'{}' '--verb=waitforexitandrun' '--' '{}' 'waitforexitandrun' 'z:\/games/GI/GenshinImpact.exe' '-screen-fullscreen'",
            entry_point(),
            proton_script()
        );

        assert_eq!(command.program, "sh", "program");
        assert_eq!(
            command.args,
            ["-c".to_owned(), format!("strace -f {quoted} 2>/tmp/log")],
            "sh -c line"
        );
    }

    #[test]
    fn a_template_without_command_gets_the_command_appended() {
        let mut fixture = Fixture::wine();
        fixture.wrappers.command_template = "env FOO=1".to_owned();

        let command = fixture.launch();
        let game = shown("/games/GI", "GenshinImpact.exe");

        assert_eq!(
            command.args,
            [
                "-c".to_owned(),
                format!("env FOO=1 '/usr/bin/wine' '{game}' '-screen-fullscreen'")
            ],
            "command after the template"
        );
    }

    #[test]
    fn shell_quoting_survives_single_quotes() {
        assert_eq!(shell_quote("it's"), r"'it'\''s'", "quote escaped");
    }

    #[test]
    fn system_wine_runs_the_exe_with_only_the_prefix_and_overrides() {
        let mut fixture = Fixture::wine();
        fixture.wrappers.gamemode = true;

        let command = fixture.launch();

        assert_eq!(command.program, "gamemoderun", "program");
        assert_eq!(
            command.args,
            [
                "/usr/bin/wine".to_owned(),
                shown("/games/GI", "GenshinImpact.exe"),
                "-screen-fullscreen".to_owned()
            ],
            "args"
        );
        assert_eq!(
            command.env,
            env_of(&[
                ("WINEPREFIX", &shown("/data/prefixes/main", "pfx")),
                ("WINEDLLOVERRIDES", "lsteamclient=d"),
            ]),
            "environment"
        );
    }

    #[test]
    fn mod_overrides_follow_lsteamclient_and_the_user_wins() {
        let mut fixture = Fixture::proton();
        fixture.dll_overrides = vec!["dxgi=n,b".to_owned(), "version=n,b".to_owned()];
        fixture.env = env_of(&[
            ("WINEDLLOVERRIDES", "DXGI=b;winhttp=n,b"),
            ("STEAM_COMPAT_CONFIG", "custom"),
            ("DXVK_HUD", "fps"),
        ]);

        let command = fixture.launch();

        assert_eq!(
            command.env.get("WINEDLLOVERRIDES").map(String::as_str),
            Some("lsteamclient=d;DXGI=b;version=n,b;winhttp=n,b"),
            "merged by DLL name, user's entry in the mod's place"
        );
        assert_eq!(
            command.env.get("STEAM_COMPAT_CONFIG").map(String::as_str),
            Some("custom"),
            "user replaces a base variable"
        );
        assert_eq!(
            command.env.get("DXVK_HUD").map(String::as_str),
            Some("fps"),
            "user extra"
        );
    }

    #[test]
    fn an_override_naming_several_dlls_merges_per_dll() {
        let mut fixture = Fixture::proton();
        fixture.dll_overrides = vec!["dxgi=n,b".to_owned()];
        fixture.env = env_of(&[("WINEDLLOVERRIDES", "d3d11, DXGI=b")]);

        let command = fixture.launch();

        assert_eq!(
            command.env.get("WINEDLLOVERRIDES").map(String::as_str),
            Some("lsteamclient=d;DXGI=b;d3d11=b"),
            "user's list split, its dxgi in the mod's place"
        );
    }

    #[test]
    fn the_user_can_turn_mangohud_back_off() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.mangohud = true;
        fixture.env = env_of(&[("MANGOHUD", "0")]);

        let command = fixture.launch();

        assert_eq!(
            command.env.get("MANGOHUD").map(String::as_str),
            Some("0"),
            "user wins"
        );
    }

    #[test]
    fn an_install_path_with_a_colon_is_refused_under_proton() {
        let mut fixture = Fixture::proton();
        fixture.install_dir = PathBuf::from("/games/Genshin: v6");

        let refused = launch_command(&fixture.input());

        assert!(
            matches!(refused, Err(CompatError::ColonInPath(_))),
            "refused: {refused:?}"
        );
    }

    #[test]
    fn the_first_run_boots_the_prefix_under_the_runtime() {
        let command = first_run_command(&Fixture::proton().input()).expect("builds");

        assert_eq!(command.program, entry_point(), "program");
        assert_eq!(
            command.args,
            [
                "--verb=run".to_owned(),
                "--".to_owned(),
                proton_script(),
                "run".to_owned(),
                "wineboot".to_owned()
            ],
            "args"
        );
        assert_eq!(
            command
                .env
                .get("STEAM_COMPAT_DATA_PATH")
                .map(String::as_str),
            Some("/data/prefixes/main"),
            "launch environment"
        );

        let wine = first_run_command(&Fixture::wine().input()).expect("builds");
        assert_eq!(wine.args, ["wineboot", "--init"], "system Wine");
    }

    #[test]
    fn companions_run_through_proton_run_in_the_prefix() {
        let fixture = Fixture::proton();
        let exe = Path::new("/data/mods/xxmi").join("XXMI Launcher.exe");

        let command =
            companion_command(&fixture.input(), &exe, &["--nogui".to_owned()]).expect("builds");

        assert_eq!(command.program, proton_script(), "program");
        assert_eq!(
            command.args,
            [
                "run".to_owned(),
                format!(r"z:\{}", exe.display()),
                "--nogui".to_owned()
            ],
            "args"
        );
        assert_eq!(
            command.env.get("WINEPREFIX").map(String::as_str),
            Some(shown("/data/prefixes/main", "pfx").as_str()),
            "same prefix as the game"
        );
        assert_eq!(command.cwd, Path::new("/data/mods/xxmi"), "its own folder");
    }

    #[test]
    fn companions_under_system_wine_run_the_exe_in_the_prefix() {
        let fixture = Fixture::wine();
        let exe = Path::new("/data/mods/unlocker").join("unlocker.exe");

        let command = companion_command(&fixture.input(), &exe, &[]).expect("builds");

        assert_eq!(command.program, "/usr/bin/wine", "program");
        assert_eq!(command.args, [exe.display().to_string()], "args");
        assert_eq!(
            command.env.get("WINEPREFIX").map(String::as_str),
            Some(shown("/data/prefixes/main", "pfx").as_str()),
            "same prefix as the game"
        );
    }

    #[test]
    fn a_companion_path_with_a_colon_is_refused_under_proton() {
        let exe = Path::new("/data/mods/fps: v2").join("unlocker.exe");

        let refused = companion_command(&Fixture::proton().input(), &exe, &[]);

        assert!(
            matches!(refused, Err(CompatError::ColonInPath(ref path)) if *path == exe),
            "refused: {refused:?}"
        );
        assert!(
            companion_command(&Fixture::wine().input(), &exe, &[]).is_ok(),
            "system Wine takes it"
        );
    }

    #[test]
    fn stopping_the_prefix_runs_the_runners_own_wineserver() {
        let pfx = shown("/data/prefixes/main", "pfx");

        let proton = stop_prefix_command(&Fixture::proton().input());
        let wine = stop_prefix_command(&Fixture::wine().input());

        assert_eq!(
            proton.program,
            shown("/data/runners/GE-Proton10-26", "files/bin/wineserver"),
            "proton"
        );
        assert_eq!(wine.program, "wineserver", "system Wine");
        for command in [proton, wine] {
            assert_eq!(command.args, ["-k"], "args");
            assert_eq!(command.env, env_of(&[("WINEPREFIX", &pfx)]), "env");
        }
    }

    #[test]
    fn a_prefix_needs_its_first_run_until_user_reg_exists() {
        let prefix = tempfile::tempdir().expect("temp dir");
        assert!(needs_first_run(prefix.path()), "empty prefix");

        std::fs::create_dir_all(prefix.path().join("pfx")).expect("pfx");
        std::fs::write(prefix.path().join("pfx/user.reg"), "").expect("user.reg");
        assert!(!needs_first_run(prefix.path()), "booted prefix");
    }
}

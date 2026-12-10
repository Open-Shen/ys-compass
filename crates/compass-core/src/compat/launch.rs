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

/// Genshin has no use for Steam's client DLL.
const BASE_DLL_OVERRIDE: &str = "lsteamclient=d";

/// Keeps Proton's xalia helper out of the game.
const STEAM_COMPAT_CONFIG: &str = "noxalia";

/// Whether a companion program runs in the prefix beside the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Companion {
    Off,
    On,
}

/// The launch wrappers an install turned on.
///
/// The UI disables the ones `find_on_path` can't find.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wrappers {
    pub gamemode: bool,
    pub mangohud: bool,
    pub gamescope: bool,
    pub gamescope_args: String,
    /// A shell line with `%command%` where the launch command goes, or empty.
    pub command_template: String,
}

/// The Linux half of an install's settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinuxOptions {
    pub runner: Option<RunnerId>,
    pub prefix: Option<PathBuf>,
    pub wrappers: Wrappers,
}

impl LinuxOptions {
    pub fn prefix_dir(&self, prefixes_root: &Path, install_id: &str) -> PathBuf {
        self.prefix
            .clone()
            .unwrap_or_else(|| prefixes_root.join(install_id))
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
    pub steamrt: &'a Path,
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

/// The game's launch command: Proton inside the Steam Linux Runtime, or system Wine.
pub fn launch_command(input: &LaunchInput<'_>) -> LaunchCommand {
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
        let line = wrappers.command_template.replace("%command%", &command);
        words = vec!["sh".to_owned(), "-c".to_owned(), line];
    }

    let mut env = base_env(input);
    if wrappers.mangohud {
        env.insert("MANGOHUD".to_owned(), "1".to_owned());
    }

    apply_user_env(&mut env, input);

    LaunchCommand::from_words(words, env, input.install_dir)
}

/// Boots a new prefix so `pfx/user.reg` exists before Compass writes registry keys into it.
pub fn first_run_command(input: &LaunchInput<'_>) -> LaunchCommand {
    let words = match input.runner.source {
        RunnerSource::SystemWine => wine_words(
            input.runner,
            vec!["wineboot".to_owned(), "--init".to_owned()],
        ),
        RunnerSource::Downloaded | RunnerSource::Steam => {
            proton_words(input, VERB_RUN, vec!["wineboot".to_owned()])
        }
    };

    let mut env = base_env(input);
    apply_user_env(&mut env, input);

    LaunchCommand::from_words(words, env, input.install_dir)
}

/// A companion program in the game's prefix, run outside the runtime.
pub fn companion_command(input: &LaunchInput<'_>, exe: &Path, args: &[String]) -> LaunchCommand {
    let mut words = match input.runner.source {
        RunnerSource::SystemWine => wine_words(input.runner, vec![exe.display().to_string()]),
        RunnerSource::Downloaded | RunnerSource::Steam => vec![
            input.runner.path.join("proton").display().to_string(),
            VERB_RUN.to_owned(),
            format!("z:\\{}", exe.display()),
        ],
    };
    words.extend(args.iter().cloned());

    let mut env = base_env(input);
    apply_user_env(&mut env, input);

    LaunchCommand::from_words(words, env, input.install_dir)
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
    let mut words = vec![
        input.steamrt.join(ENTRY_POINT).display().to_string(),
        format!("--verb={verb}"),
        "--".to_owned(),
        input.runner.path.join("proton").display().to_string(),
        verb.to_owned(),
    ];
    words.extend(command);

    words
}

fn wine_words(runner: &Runner, command: Vec<String>) -> Vec<String> {
    let mut words = vec![runner.path.display().to_string()];
    words.extend(command);

    words
}

fn base_env(input: &LaunchInput<'_>) -> BTreeMap<String, String> {
    let pfx = input.prefix.join("pfx");
    let mut env = BTreeMap::from([("WINEPREFIX".to_owned(), pfx.display().to_string())]);
    if input.runner.source == RunnerSource::SystemWine {
        return env;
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

    env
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

/// Joins `;`-separated override lists, a later entry for the same DLL replacing the earlier one.
fn merge_dll_overrides(lists: &[&str]) -> String {
    let mut merged: Vec<(String, &str)> = Vec::new();
    for entry in lists.iter().flat_map(|list| list.split(';')).map(str::trim) {
        if entry.is_empty() {
            continue;
        }

        let dll = entry
            .split_once('=')
            .map_or(entry, |(dll, _)| dll)
            .trim()
            .to_ascii_lowercase();
        match merged.iter_mut().find(|(seen, _)| *seen == dll) {
            Some(slot) => slot.1 = entry,
            None => merged.push((dll, entry)),
        }
    }

    merged
        .iter()
        .map(|(_, entry)| *entry)
        .collect::<Vec<_>>()
        .join(";")
}

fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

// Paths are spelled the Unix way, and compat only runs on Linux.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    struct Fixture {
        runner: Runner,
        wrappers: Wrappers,
        args: Vec<String>,
        dll_overrides: Vec<String>,
        companion: Companion,
        env: BTreeMap<String, String>,
    }

    impl Fixture {
        fn proton() -> Self {
            Self::with_runner(Runner {
                name: "GE-Proton11-17".to_owned(),
                path: PathBuf::from("/data/runners/GE-Proton11-17"),
                source: RunnerSource::Downloaded,
            })
        }

        fn wine() -> Self {
            Self::with_runner(Runner {
                name: "System Wine".to_owned(),
                path: PathBuf::from("/usr/bin/wine"),
                source: RunnerSource::SystemWine,
            })
        }

        fn with_runner(runner: Runner) -> Self {
            Self {
                runner,
                wrappers: Wrappers::default(),
                args: vec!["-screen-fullscreen".to_owned()],
                dll_overrides: Vec::new(),
                companion: Companion::Off,
                env: BTreeMap::new(),
            }
        }

        fn input(&self) -> LaunchInput<'_> {
            LaunchInput {
                install_dir: Path::new("/games/GI"),
                exe: "GenshinImpact.exe",
                args: &self.args,
                runner: &self.runner,
                prefix: Path::new("/data/prefixes/main"),
                steamrt: Path::new("/data/steamrt"),
                wrappers: &self.wrappers,
                dll_overrides: &self.dll_overrides,
                companion: self.companion,
                env: &self.env,
            }
        }
    }

    const PROTON_ARGS: [&str; 6] = [
        "--verb=waitforexitandrun",
        "--",
        "/data/runners/GE-Proton11-17/proton",
        "waitforexitandrun",
        r"z:\/games/GI/GenshinImpact.exe",
        "-screen-fullscreen",
    ];

    fn env_of(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn proton_launches_through_the_runtime_with_the_full_environment() {
        let command = launch_command(&Fixture::proton().input());

        assert_eq!(command.program, "/data/steamrt/_v2-entry-point", "program");
        assert_eq!(command.args, PROTON_ARGS, "args");
        assert_eq!(command.cwd, Path::new("/games/GI"), "cwd");
        assert_eq!(
            command.env,
            env_of(&[
                ("WINEPREFIX", "/data/prefixes/main/pfx"),
                ("WINEARCH", "win64"),
                ("SteamOS", "1"),
                ("STEAM_COMPAT_DATA_PATH", "/data/prefixes/main"),
                ("STEAM_COMPAT_INSTALL_PATH", "/games/GI"),
                ("STEAM_COMPAT_CLIENT_INSTALL_PATH", ""),
                ("STEAM_COMPAT_TOOL_PATHS", "/data/runners/GE-Proton11-17"),
                (
                    "STEAM_COMPAT_LIBRARY_PATHS",
                    "/games/GI:/data/prefixes/main/pfx"
                ),
                (
                    "STEAM_COMPAT_SHADER_PATH",
                    "/data/prefixes/main/shadercache"
                ),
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
    fn a_companion_switches_the_verb_to_run() {
        let mut fixture = Fixture::proton();
        fixture.companion = Companion::On;

        let command = launch_command(&fixture.input());

        assert_eq!(command.args[0], "--verb=run", "runtime verb");
        assert_eq!(command.args[3], "run", "proton verb");
    }

    #[test]
    fn gamemode_wraps_the_runtime() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.gamemode = true;

        let command = launch_command(&fixture.input());

        assert_eq!(command.program, "gamemoderun", "program");
        assert_eq!(
            command.args[0], "/data/steamrt/_v2-entry-point",
            "runtime next"
        );
        assert_eq!(command.args[1..], PROTON_ARGS, "rest unchanged");
    }

    #[test]
    fn gamescope_wraps_gamemode_with_its_own_arguments() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.gamemode = true;
        fixture.wrappers.gamescope = true;
        fixture.wrappers.gamescope_args = " -W 1920  -H 1080 ".to_owned();

        let command = launch_command(&fixture.input());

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
                "/data/steamrt/_v2-entry-point"
            ],
            "gamescope args, then gamemode, then the runtime"
        );
    }

    #[test]
    fn mangohud_only_sets_its_variable() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.mangohud = true;

        let command = launch_command(&fixture.input());

        assert_eq!(
            command.env.get("MANGOHUD").map(String::as_str),
            Some("1"),
            "MANGOHUD"
        );
        assert_eq!(command.args, PROTON_ARGS, "args unchanged");
    }

    #[test]
    fn a_template_runs_the_quoted_command_through_sh() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.command_template = "strace -f %command% 2>/tmp/log".to_owned();

        let command = launch_command(&fixture.input());

        assert_eq!(command.program, "sh", "program");
        assert_eq!(
            command.args,
            [
                "-c",
                r"strace -f '/data/steamrt/_v2-entry-point' '--verb=waitforexitandrun' '--' '/data/runners/GE-Proton11-17/proton' 'waitforexitandrun' 'z:\/games/GI/GenshinImpact.exe' '-screen-fullscreen' 2>/tmp/log"
            ],
            "sh -c line"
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

        let command = launch_command(&fixture.input());

        assert_eq!(command.program, "gamemoderun", "program");
        assert_eq!(
            command.args,
            [
                "/usr/bin/wine",
                "/games/GI/GenshinImpact.exe",
                "-screen-fullscreen"
            ],
            "args"
        );
        assert_eq!(
            command.env,
            env_of(&[
                ("WINEPREFIX", "/data/prefixes/main/pfx"),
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

        let command = launch_command(&fixture.input());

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
    fn the_user_can_turn_mangohud_back_off() {
        let mut fixture = Fixture::proton();
        fixture.wrappers.mangohud = true;
        fixture.env = env_of(&[("MANGOHUD", "0")]);

        let command = launch_command(&fixture.input());

        assert_eq!(
            command.env.get("MANGOHUD").map(String::as_str),
            Some("0"),
            "user wins"
        );
    }

    #[test]
    fn the_first_run_boots_the_prefix_under_the_runtime() {
        let command = first_run_command(&Fixture::proton().input());

        assert_eq!(command.program, "/data/steamrt/_v2-entry-point", "program");
        assert_eq!(
            command.args,
            [
                "--verb=run",
                "--",
                "/data/runners/GE-Proton11-17/proton",
                "run",
                "wineboot"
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

        let wine = first_run_command(&Fixture::wine().input());
        assert_eq!(wine.args, ["wineboot", "--init"], "system Wine");
    }

    #[test]
    fn companions_run_through_proton_run_in_the_prefix() {
        let fixture = Fixture::proton();

        let command = companion_command(
            &fixture.input(),
            Path::new("/data/mods/xxmi/XXMI Launcher.exe"),
            &["--nogui".to_owned()],
        );

        assert_eq!(
            command.program, "/data/runners/GE-Proton11-17/proton",
            "program"
        );
        assert_eq!(
            command.args,
            ["run", r"z:\/data/mods/xxmi/XXMI Launcher.exe", "--nogui"],
            "args"
        );
        assert_eq!(
            command.env.get("WINEPREFIX").map(String::as_str),
            Some("/data/prefixes/main/pfx"),
            "same prefix as the game"
        );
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

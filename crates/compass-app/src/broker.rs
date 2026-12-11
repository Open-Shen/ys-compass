//! The elevated helper that Windows launches and HKLM writes go through, and what it accepts.

#[cfg(windows)]
mod windows;

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use compass_core::hyp::Region;
use compass_core::openshen::local::ServerPaths;
use compass_core::openshen::offline::Layout;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

#[cfg(windows)]
pub(crate) use windows::{BrokerError, launch, ready, register, serve, start_for_session};

/// Far above any launch's arguments and environment, far below what a flood could make us hold.
const MAX_FRAME_BYTES: usize = 64 * 1024;
pub(crate) const SUBCOMMAND: &str = "--broker";
const PIPE_PREFIX: &str = r"\\.\pipe\ys-compass-broker-";

/// The leaf certificate's subject on the global and the CN game exes, as their signatures read.
const PUBLISHERS: [&str; 2] = ["COGNOSPHERE PTE. LTD.", "miHoYo Co.,Ltd."];

/// Variables Windows or the .NET runtime load code from, which an elevated game mustn't take.
const CODE_LOADING_NAMES: [&str; 4] = [
    "PATH",
    "__COMPAT_LAYER",
    "COR_ENABLE_PROFILING",
    "COR_PROFILER",
];
const CODE_LOADING_PREFIXES: [&str; 3] = ["COR_PROFILER_PATH", "CORECLR_", "DOTNET_"];

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Request {
    Launch(LaunchRequest),
    Register(RegisterRequest),
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaunchRequest {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) kind: Program,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Program {
    Game,
    Companion,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegisterRequest {
    pub(crate) install_dir: PathBuf,
    pub(crate) user_dir: PathBuf,
    pub(crate) layout: Layout,
    pub(crate) registry: Registry,
}

/// Which HKLM write a registration is, as `offline::Target` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Registry {
    Offline,
    /// Rewritten only while it already names this binary.
    Installer,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Reply {
    Launched { pid: u32 },
    Registered,
    Refused(String),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("{} isn't an absolute path free of `..`", .0.display())]
    NotAbsolute(PathBuf),
    #[error("{} isn't a file", .0.display())]
    Missing(PathBuf),
    #[error("{} isn't the game's executable", .0.display())]
    NotTheGame(PathBuf),
    #[error("{} isn't an .exe", .0.display())]
    NotAnExe(PathBuf),
    #[error("{} is outside the mod library", .0.display())]
    OutsideLibrary(PathBuf),
    #[error("a companion starts with no environment variables")]
    CompanionEnv,
    #[error("the game can't take `{0}`, which loads code into it")]
    LoadsCode(String),
}

/// A launch the checks passed: the resolved program, run from its own folder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Checked {
    pub(crate) program: PathBuf,
    pub(crate) cwd: PathBuf,
}

/// The broker's command line after the exe: `--broker <pipe> <compass pid>`.
fn arguments(pipe: &str, parent: u32) -> String {
    format!("{SUBCOMMAND} {pipe} {parent}")
}

/// Reads the pipe and Compass's pid back from the arguments after `--broker`.
fn parse_arguments(mut args: impl Iterator<Item = String>) -> Option<(String, u32)> {
    let pipe = args.next()?;
    let parent = args.next()?.parse().ok()?;
    let suffix = pipe.strip_prefix(PIPE_PREFIX)?;
    let ours = !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_hexdigit());

    (ours && args.next().is_none()).then_some((pipe, parent))
}

/// Refuses a launch of anything but the game, or a companion from the mod library.
pub(crate) fn check_launch(request: &LaunchRequest, library: &Path) -> Result<Checked, Refusal> {
    if !is_plain_absolute(&request.program) {
        return Err(Refusal::NotAbsolute(request.program.clone()));
    }

    // Judged by what it resolves to, so a link can't dress up another program.
    let program = fs::canonicalize(&request.program)
        .ok()
        .filter(|program| program.is_file())
        .ok_or_else(|| Refusal::Missing(request.program.clone()))?;

    match request.kind {
        Program::Game if !is_game(&program) => return Err(Refusal::NotTheGame(program)),
        Program::Game => check_game_env(&request.env)?,
        Program::Companion => check_companion(request, &program, library)?,
    }

    let cwd = program
        .parent()
        .expect("a canonical file sits in a folder")
        .to_owned();

    Ok(Checked { program, cwd })
}

fn is_game(program: &Path) -> bool {
    let name = program.file_name().unwrap_or_default();

    Region::ALL
        .iter()
        .any(|region| name.eq_ignore_ascii_case(region.executable()))
}

/// Is `subject` a name the game's publisher signs its exe with?
fn is_publisher(subject: &str) -> bool {
    PUBLISHERS.contains(&subject)
}

fn check_game_env(env: &[(String, String)]) -> Result<(), Refusal> {
    let loads_code = |name: &str| {
        let name = name.to_ascii_uppercase();
        CODE_LOADING_NAMES.contains(&name.as_str())
            || CODE_LOADING_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
    };

    match env.iter().find(|(name, _)| loads_code(name)) {
        Some((name, _)) => Err(Refusal::LoadsCode(name.clone())),
        None => Ok(()),
    }
}

fn check_companion(request: &LaunchRequest, program: &Path, library: &Path) -> Result<(), Refusal> {
    if !request.env.is_empty() {
        return Err(Refusal::CompanionEnv);
    }

    let is_exe = program
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    if !is_exe {
        return Err(Refusal::NotAnExe(program.to_owned()));
    }

    let inside = fs::canonicalize(library).is_ok_and(|library| program.starts_with(library));
    if !inside {
        return Err(Refusal::OutsideLibrary(program.to_owned()));
    }

    Ok(())
}

/// Refuses a registration unless it names an `open-shen` binary by a plain absolute path.
pub(crate) fn check_register(request: &RegisterRequest) -> Result<ServerPaths, Refusal> {
    for dir in [&request.install_dir, &request.user_dir] {
        if !is_plain_absolute(dir) {
            return Err(Refusal::NotAbsolute(dir.clone()));
        }
    }

    let paths = ServerPaths::from_dirs(&request.install_dir, &request.user_dir);
    if !paths.binary.is_file() {
        return Err(Refusal::Missing(paths.binary));
    }

    Ok(paths)
}

fn is_plain_absolute(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|part| part == Component::ParentDir)
}

async fn write_frame<T: Serialize>(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &T,
) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    let length = u32::try_from(body.len())
        .ok()
        .filter(|_| body.len() <= MAX_FRAME_BYTES)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "message too large"))?;

    stream
        .write_all(&[&length.to_le_bytes()[..], &body].concat())
        .await?;

    stream.flush().await
}

/// Reads one message, refusing an oversized frame before allocating for it.
async fn read_frame<T: DeserializeOwned>(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    let length = stream.read_u32_le().await?;
    let length = usize::try_from(length)
        .ok()
        .filter(|length| *length <= MAX_FRAME_BYTES)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "oversized frame"))?;

    let mut body = vec![0; length];
    stream.read_exact(&mut body).await?;

    Ok(serde_json::from_slice(&body)?)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn game(program: PathBuf) -> LaunchRequest {
        LaunchRequest {
            program,
            args: Vec::new(),
            env: Vec::new(),
            kind: Program::Game,
        }
    }

    fn companion(program: PathBuf) -> LaunchRequest {
        LaunchRequest { kind: Program::Companion, ..game(program) }
    }

    fn touch(path: &Path) -> PathBuf {
        fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        fs::write(path, b"").expect("file");

        fs::canonicalize(path).expect("canonical")
    }

    async fn round_trip<T: Serialize + DeserializeOwned>(message: &T) -> io::Result<T> {
        let (mut ours, mut theirs) = tokio::io::duplex(MAX_FRAME_BYTES + 8);
        write_frame(&mut ours, message).await?;

        read_frame(&mut theirs).await
    }

    async fn read_bytes(bytes: &[u8]) -> io::Result<Request> {
        let (mut ours, mut theirs) = tokio::io::duplex(bytes.len() + 1);
        ours.write_all(bytes).await.expect("written");
        drop(ours);

        read_frame(&mut theirs).await
    }

    fn frame(body: &str) -> Vec<u8> {
        let length = u32::try_from(body.len()).expect("short body");

        [&length.to_le_bytes()[..], body.as_bytes()].concat()
    }

    #[tokio::test]
    async fn requests_and_replies_round_trip_through_a_frame() {
        let launch = Request::Launch(LaunchRequest {
            program: PathBuf::from(r"C:\Games\GenshinImpact.exe"),
            args: vec!["-screen-width".to_owned(), "a \"b\"".to_owned()],
            env: vec![("DXVK_HUD".to_owned(), "1".to_owned())],
            kind: Program::Game,
        });
        let register = Request::Register(RegisterRequest {
            install_dir: PathBuf::from(r"C:\Open Shen"),
            user_dir: PathBuf::from(r"C:\Users\me\Open Shen"),
            layout: Layout::Portable,
            registry: Registry::Installer,
        });

        assert_eq!(round_trip(&launch).await.unwrap(), launch, "launch");
        assert_eq!(round_trip(&register).await.unwrap(), register, "register");
        for reply in [
            Reply::Launched { pid: 4242 },
            Reply::Registered,
            Reply::Refused("no".to_owned()),
        ] {
            assert_eq!(round_trip(&reply).await.unwrap(), reply, "reply");
        }
    }

    #[tokio::test]
    async fn an_oversized_frame_is_refused_both_ways() {
        let huge = u32::try_from(MAX_FRAME_BYTES + 1).expect("fits");
        let read = read_bytes(&huge.to_le_bytes()).await;
        let written = round_trip(&Reply::Refused("x".repeat(MAX_FRAME_BYTES))).await;

        assert_eq!(
            read.map_err(|error| error.kind()),
            Err(io::ErrorKind::InvalidData),
            "read"
        );
        assert!(written.is_err(), "written");
    }

    #[tokio::test]
    async fn malformed_and_unknown_messages_are_refused() {
        let launch = r#"{"Launch":{"program":"a","args":[],"env":[],"kind":"Game"}}"#;
        let extra = r#"{"Launch":{"program":"a","args":[],"env":[],"kind":"Game","shell":true}}"#;

        assert!(
            read_bytes(&frame(launch)).await.is_ok(),
            "the shape itself reads"
        );
        for body in [r#"{"Run":{"command":"cmd"}}"#, extra, r#"{"Launch":"#, ""] {
            assert!(read_bytes(&frame(body)).await.is_err(), "{body}");
        }
        assert!(read_bytes(&frame(launch)[..6]).await.is_err(), "cut short");
    }

    #[test]
    fn the_arguments_read_back_and_refuse_anything_else() {
        let pipe = format!("{PIPE_PREFIX}00ff");
        let parse = |line: &str| parse_arguments(line.split(' ').map(str::to_owned));

        let line = arguments(&pipe, 7);
        let after = line
            .strip_prefix(&format!("{SUBCOMMAND} "))
            .expect("subcommand first");

        assert_eq!(parse(after), Some((pipe.clone(), 7)), "round trip");
        assert_eq!(parse(&format!("{pipe} x")), None, "pid");
        assert_eq!(parse(&format!("{pipe} 7 8")), None, "extra");
        assert_eq!(parse(r"\\.\pipe\other 7"), None, "foreign pipe");
        assert_eq!(parse(&format!("{PIPE_PREFIX}zz 7")), None, "not hex");
        assert_eq!(parse(&format!("{PIPE_PREFIX} 7")), None, "no suffix");
    }

    #[test]
    fn the_game_launches_by_either_name_in_any_case_from_its_folder() {
        let root = tempfile::tempdir().unwrap();
        let global = touch(&root.path().join("global/genshinimpact.EXE"));
        let cn = touch(&root.path().join("cn/YuanShen.exe"));
        let library = root.path().join("mods");

        let checked = check_launch(&game(global.clone()), &library).unwrap();

        assert_eq!(
            checked,
            Checked {
                cwd: global.parent().unwrap().to_owned(),
                program: global
            },
            "global"
        );
        assert!(check_launch(&game(cn), &library).is_ok(), "cn");
    }

    #[test]
    fn a_game_launch_refuses_other_programs() {
        let root = tempfile::tempdir().unwrap();
        let other = touch(&root.path().join("game/cmd.exe"));
        let library = root.path().join("mods");
        let check = |path: PathBuf| check_launch(&game(path), &library);

        assert!(
            matches!(check(other), Err(Refusal::NotTheGame(_))),
            "another name"
        );
        assert!(
            matches!(
                check(PathBuf::from("game/GenshinImpact.exe")),
                Err(Refusal::NotAbsolute(_))
            ),
            "relative"
        );
        assert!(
            matches!(
                check(root.path().join("game/GenshinImpact.exe")),
                Err(Refusal::Missing(_))
            ),
            "missing"
        );
        assert!(
            matches!(check(root.path().join("game")), Err(Refusal::Missing(_))),
            "a folder"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_named_like_the_game_is_judged_by_its_target() {
        let root = tempfile::tempdir().unwrap();
        let target = touch(&root.path().join("elsewhere/cmd.exe"));
        let link = root.path().join("game/GenshinImpact.exe");
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let refused = check_launch(&game(link), &root.path().join("mods"));

        assert!(
            matches!(refused, Err(Refusal::NotTheGame(_))),
            "{refused:?}"
        );
    }

    #[test]
    fn only_the_publishers_exact_names_sign_the_game() {
        assert!(is_publisher("COGNOSPHERE PTE. LTD."), "global");
        assert!(is_publisher("miHoYo Co.,Ltd."), "cn");
        for subject in [
            "",
            "COGNOSPHERE PTE. LTD",
            "cognosphere pte. ltd.",
            "COGNOSPHERE PTE. LTD. ",
            "Evil miHoYo Co.,Ltd.",
            "miHoYo Co., Ltd.",
        ] {
            assert!(!is_publisher(subject), "{subject:?}");
        }
    }

    #[test]
    fn the_game_refuses_variables_that_load_code() {
        let env = |name: &str| vec![(name.to_owned(), "x".to_owned())];
        let refused = [
            "PATH",
            "Path",
            "__COMPAT_LAYER",
            "COR_ENABLE_PROFILING",
            "cor_profiler",
            "COR_PROFILER_PATH_64",
            "CORECLR_PROFILER",
            "DOTNET_STARTUPHOOKS",
        ];

        for name in refused {
            let refusal = check_game_env(&env(name));
            assert!(
                matches!(refusal, Err(Refusal::LoadsCode(ref named)) if named == name),
                "{name}"
            );
        }
        for name in ["DXVK_HUD", "PATHEXT", "COR_PROFILERX", "MY_DOTNET_"] {
            assert!(check_game_env(&env(name)).is_ok(), "{name}");
        }
    }

    #[test]
    fn a_companion_launches_only_from_the_mod_library() {
        let root = tempfile::tempdir().unwrap();
        let library = root.path().join("mods");
        let inside = touch(&library.join("xxmi/XXMI Launcher.EXE"));
        let outside = touch(&root.path().join("elsewhere/tool.exe"));
        let script = touch(&library.join("xxmi/run.bat"));
        let check = |request: LaunchRequest| check_launch(&request, &library);

        let checked = check(companion(inside.clone())).unwrap();
        let mut with_env = companion(inside.clone());
        with_env.env.push(("PATH".to_owned(), "x".to_owned()));
        let climbing = library.join("xxmi/../../elsewhere/tool.exe");

        assert_eq!(checked.program, inside, "inside");
        assert!(
            matches!(check(companion(outside)), Err(Refusal::OutsideLibrary(_))),
            "outside"
        );
        assert!(
            matches!(check(companion(climbing)), Err(Refusal::NotAbsolute(_))),
            "through .."
        );
        assert!(
            matches!(check(companion(script)), Err(Refusal::NotAnExe(_))),
            "not an exe"
        );
        assert!(
            matches!(check(with_env), Err(Refusal::CompanionEnv)),
            "environment"
        );
    }

    #[test]
    fn a_registration_names_only_an_open_shen_binary_by_a_plain_path() {
        let root = tempfile::tempdir().unwrap();
        let install_dir = root.path().join("open-shen");
        let user_dir = root.path().join("user");
        let binary = open_shen_install::paths::server_exe(&install_dir);
        let request = |install_dir: PathBuf, user_dir: PathBuf| RegisterRequest {
            install_dir,
            user_dir,
            layout: Layout::Installed,
            registry: Registry::Offline,
        };

        let missing = check_register(&request(install_dir.clone(), user_dir.clone()));
        touch(&binary);
        let paths = check_register(&request(install_dir.clone(), user_dir.clone())).unwrap();
        let relative = check_register(&request(PathBuf::from("open-shen"), user_dir.clone()));
        let climbing = check_register(&request(install_dir, root.path().join("a/../b")));

        assert!(matches!(missing, Err(Refusal::Missing(_))), "{missing:?}");
        assert_eq!(paths.binary, binary, "binary");
        assert_eq!(paths.user_dir(), user_dir, "user folder");
        assert!(
            matches!(relative, Err(Refusal::NotAbsolute(_))),
            "{relative:?}"
        );
        assert!(
            matches!(climbing, Err(Refusal::NotAbsolute(_))),
            "{climbing:?}"
        );
    }
}

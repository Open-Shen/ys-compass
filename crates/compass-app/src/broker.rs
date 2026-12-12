//! The elevated helper that Windows launches and HKLM writes go through, and what it accepts.

#[cfg(windows)]
mod windows;

#[cfg(any(windows, test))]
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};

use compass_core::hyp::Region;
use compass_core::openshen::local::ServerPaths;
use compass_core::openshen::offline::{Layout, OfflineError};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

#[cfg(windows)]
use windows::resolve_file;
#[cfg(windows)]
pub(crate) use windows::{
    launch, leave, list, ready, register, relocate, running, serve, start_for_session, unlock,
};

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

#[cfg_attr(
    all(not(windows), not(test)),
    expect(dead_code, reason = "only Windows has these attributes")
)]
const REPARSE_POINT: u32 = 0x400;
/// `IO_REPARSE_TAG_WOF`, which `compact /exe` leaves on a file it compressed.
#[cfg_attr(
    all(not(windows), not(test)),
    expect(dead_code, reason = "only Windows has these attributes")
)]
const WOF_REPARSE_TAG: u32 = 0x8000_0017;
/// `WOF_PROVIDER_FILE`: compressed in the file itself, not backed by a WIM image.
#[cfg_attr(
    all(not(windows), not(test)),
    expect(dead_code, reason = "only Windows has these attributes")
)]
const WOF_PROVIDER_FILE: u32 = 2;

/// `FILE_ATTRIBUTE_*` flags of a file whose bytes a filter or a cloud provider may swap under us.
#[cfg_attr(
    all(not(windows), not(test)),
    expect(dead_code, reason = "only Windows has these attributes")
)]
const UNSETTLED_ATTRIBUTES: [(u32, &str); 5] = [
    (REPARSE_POINT, "a reparse point"),
    (0x1000, "offline"),
    (0x40_0000, "only partly on the disk"),
    (0x8_0000, "pinned by a cloud provider"),
    (0x10_0000, "unpinned by a cloud provider"),
];

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Request {
    Launch(LaunchRequest),
    Verify(GameRequest),
    Release(ReleaseRequest),
    Register(RegisterRequest),
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaunchRequest {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GameRequest {
    pub(crate) program: PathBuf,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReleaseRequest {
    pub(crate) folder: PathBuf,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegisterRequest {
    pub(crate) install_dir: PathBuf,
    pub(crate) user_dir: PathBuf,
    pub(crate) layout: Layout,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Reply {
    Launched { pid: u32 },
    Verified,
    Released,
    Registered,
    Refused(String),
}

#[cfg_attr(
    not(windows),
    expect(dead_code, reason = "only the tests build it off Windows")
)]
#[derive(Debug, thiserror::Error)]
pub(crate) enum BrokerError {
    #[error("the administrator prompt was declined")]
    Declined,
    #[error("starting the elevated helper: {0}")]
    Start(io::Error),
    #[error("the elevated helper didn't connect in time")]
    NotConnected,
    #[error("no elevated helper is running")]
    NotRunning,
    #[error("pid {0}, not the elevated helper, took its pipe")]
    Foreign(u32),
    #[error("lost the elevated helper: {0}")]
    Lost(io::Error),
    #[error("the elevated helper didn't answer in time")]
    TimedOut,
    #[error("the elevated helper refused: {0}")]
    Refused(String),
    #[error("the request can't be sent: {0}")]
    Unsendable(io::Error),
    #[error(transparent)]
    Offline(#[from] OfflineError),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("{} isn't an absolute path free of `..`", .0.display())]
    NotAbsolute(PathBuf),
    #[error("{} isn't a file", .0.display())]
    Missing(PathBuf),
    #[error("{} isn't the game's executable", .0.display())]
    NotTheGame(PathBuf),
    #[error("{} is a share, pipe or device path", .0.display())]
    Device(PathBuf),
    #[error("{} isn't the server's binary", .0.display())]
    NotTheServer(PathBuf),
    #[error("the game can't take `{0}`, which loads code into it")]
    LoadsCode(String),
}

/// A launch the checks passed: the resolved program, run from its own folder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Checked {
    pub(crate) program: PathBuf,
    pub(crate) cwd: PathBuf,
}

/// Install folders whose game no `Verify` may lock: a job writes them, or their install left.
#[cfg(any(windows, test))]
#[derive(Debug)]
struct Holds {
    jobs: BTreeMap<PathBuf, usize>,
    left: BTreeSet<PathBuf>,
}

#[cfg(any(windows, test))]
impl Holds {
    const fn new() -> Self {
        Self { jobs: BTreeMap::new(), left: BTreeSet::new() }
    }

    /// Counts a job on `folder`, which only a listed install runs.
    fn begin(&mut self, folder: &Path) {
        self.left.remove(folder);
        *self.jobs.entry(folder.to_owned()).or_default() += 1;
    }

    fn end(&mut self, folder: &Path) {
        let Some(jobs) = self.jobs.get_mut(folder) else {
            return;
        };

        *jobs -= 1;
        if *jobs == 0 {
            self.jobs.remove(folder);
        }
    }

    /// Keeps a queued startup `Verify` off `folder` until it's listed again.
    fn leave(&mut self, folder: PathBuf) {
        self.left.insert(folder);
    }

    fn enter(&mut self, folder: &Path) {
        self.left.remove(folder);
    }

    fn may_lock(&self, folder: &Path) -> bool {
        !self.jobs.contains_key(folder) && !self.left.contains(folder)
    }
}

/// A game file's place in its volume's change journal: the journal's id and the file's last USN.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    journal: u64,
    usn: i64,
}

#[cfg(any(windows, test))]
impl Stamp {
    /// Was it read from a live journal? A failed read gives 0 for either.
    fn is_journaled(self) -> bool {
        self.journal != 0 && self.usn > 0
    }
}

/// Is the held game untouched since its check, by the same journal's USN?
#[cfg(any(windows, test))]
fn untouched(held: Stamp, now: Stamp) -> bool {
    held.is_journaled() && now == held
}

/// The broker's command line after the exe: `--broker <pipe> <compass pid>`.
fn arguments(pipe: &str, parent: u32) -> String {
    format!("{SUBCOMMAND} {pipe} {parent}")
}

/// Reads the pipe and Compass's pid back from the arguments after `--broker`.
fn parse_arguments(mut args: impl Iterator<Item = OsString>) -> Option<(String, u32)> {
    let pipe = args.next()?.into_string().ok()?;
    let parent = args.next()?.to_str()?.parse().ok()?;
    let suffix = pipe.strip_prefix(PIPE_PREFIX)?;
    let ours = !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_hexdigit());

    (ours && args.next().is_none()).then_some((pipe, parent))
}

/// Gives the game's pid, or `None` when its launch may have started without a reply.
pub(crate) fn launched(outcome: Result<u32, BrokerError>) -> Result<Option<u32>, BrokerError> {
    match outcome {
        Ok(pid) => Ok(Some(pid)),
        Err(BrokerError::TimedOut) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Refuses a launch of anything but the game.
pub(crate) fn check_launch(request: &LaunchRequest) -> Result<Checked, Refusal> {
    let checked = check_game(&request.program)?;
    check_game_env(&request.env)?;

    Ok(checked)
}

/// Resolves `program` to the game's exe, refusing anything else.
fn check_game(program: &Path) -> Result<Checked, Refusal> {
    // Before anything opens it, since the elevated broker would connect to someone's pipe.
    if is_device_path(program) {
        return Err(Refusal::Device(program.to_owned()));
    }

    if !is_plain_absolute(program) {
        return Err(Refusal::NotAbsolute(program.to_owned()));
    }

    // Judged by what it resolves to, so a link can't dress up another program.
    let resolved = resolve_file(program).ok_or_else(|| Refusal::Missing(program.to_owned()))?;

    if !is_game(&resolved) {
        return Err(Refusal::NotTheGame(resolved));
    }

    let cwd = resolved
        .parent()
        .expect("a canonical file sits in a folder")
        .to_owned();

    Ok(Checked { program: resolved, cwd })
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

/// Why a game file with `attributes`, reparse `tag` and WOF `provider` may not run what we checked.
#[cfg_attr(
    all(not(windows), not(test)),
    expect(dead_code, reason = "only Windows has these attributes")
)]
fn unsettled(attributes: u32, tag: u32, provider: u32) -> Option<&'static str> {
    // WOF's file provider keeps the bytes in the file itself, on this volume.
    let attributes = if tag == WOF_REPARSE_TAG && provider == WOF_PROVIDER_FILE {
        attributes & !REPARSE_POINT
    } else {
        attributes
    };

    UNSETTLED_ATTRIBUTES
        .iter()
        .find(|(flag, _)| attributes & flag != 0)
        .map(|(_, why)| *why)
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

/// Refuses a registration unless it names an `open-shen` binary by a plain absolute path.
pub(crate) fn check_register(request: &RegisterRequest) -> Result<ServerPaths, Refusal> {
    for dir in [&request.install_dir, &request.user_dir] {
        // HKLM keeps the plain form, so a verbatim drive path is refused too.
        if is_device_path(dir) || is_verbatim_drive(dir) {
            return Err(Refusal::Device(dir.clone()));
        }

        if !is_plain_absolute(dir) {
            return Err(Refusal::NotAbsolute(dir.clone()));
        }
    }

    let paths = ServerPaths::from_dirs(&request.install_dir, &request.user_dir);
    // Judged by what it resolves to, so a link can't have the broker hash another file.
    let resolved =
        resolve_file(&paths.binary).ok_or_else(|| Refusal::Missing(paths.binary.clone()))?;
    let expected = paths.binary.file_name().unwrap_or_default();
    if !resolved
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(expected))
    {
        return Err(Refusal::NotTheServer(resolved));
    }

    Ok(paths)
}

/// Is `path` a `\\` path but `\\?\C:\`, which can reach a share, a pipe or a device?
fn is_device_path(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('/', "\\");

    text.starts_with(r"\\") && !is_verbatim_drive(path)
}

fn is_verbatim_drive(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('/', "\\");

    text.strip_prefix(r"\\?\").is_some_and(
        |rest| matches!(rest.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()),
    )
}

/// The canonical path of the regular file `path` names, if it names one.
#[cfg(not(windows))]
fn resolve_file(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path)
        .ok()
        .filter(|resolved| resolved.is_file())
}

fn is_plain_absolute(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|part| part == Component::ParentDir)
}

/// Frames `message` as its length, then its JSON, refusing one over the limit.
fn encode_frame<T: Serialize>(message: &T) -> io::Result<Vec<u8>> {
    let body = serde_json::to_vec(message)?;
    let length = u32::try_from(body.len())
        .ok()
        .filter(|_| body.len() <= MAX_FRAME_BYTES)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "message too large"))?;

    Ok([&length.to_le_bytes()[..], &body].concat())
}

async fn send(stream: &mut (impl AsyncWrite + Unpin), frame: &[u8]) -> io::Result<()> {
    stream.write_all(frame).await?;
    stream.flush().await
}

async fn write_frame<T: Serialize>(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &T,
) -> io::Result<()> {
    send(stream, &encode_frame(message)?).await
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
        LaunchRequest { program, args: Vec::new(), env: Vec::new() }
    }

    fn register(install_dir: PathBuf, user_dir: PathBuf) -> RegisterRequest {
        RegisterRequest { install_dir, user_dir, layout: Layout::Installed }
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
        });
        let verify = Request::Verify(GameRequest {
            program: PathBuf::from(r"C:\Games\GenshinImpact.exe"),
        });
        let release = Request::Release(ReleaseRequest { folder: PathBuf::from(r"C:\Games") });
        let register = Request::Register(RegisterRequest {
            install_dir: PathBuf::from(r"C:\Open Shen"),
            user_dir: PathBuf::from(r"C:\Users\me\Open Shen"),
            layout: Layout::Portable,
        });

        assert_eq!(round_trip(&launch).await.unwrap(), launch, "launch");
        assert_eq!(round_trip(&verify).await.unwrap(), verify, "verify");
        assert_eq!(round_trip(&release).await.unwrap(), release, "release");
        assert_eq!(round_trip(&register).await.unwrap(), register, "register");
        for reply in [
            Reply::Launched { pid: 4242 },
            Reply::Verified,
            Reply::Released,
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
        let encoded = encode_frame(&Reply::Refused("x".repeat(MAX_FRAME_BYTES)));

        assert_eq!(
            read.map_err(|error| error.kind()),
            Err(io::ErrorKind::InvalidData),
            "read"
        );
        assert_eq!(
            encoded.err().map(|error| error.kind()),
            Some(io::ErrorKind::InvalidInput),
            "encoded"
        );
    }

    #[tokio::test]
    async fn malformed_and_unknown_messages_are_refused() {
        let launch = r#"{"Launch":{"program":"a","args":[],"env":[]}}"#;
        let extra = r#"{"Launch":{"program":"a","args":[],"env":[],"shell":true}}"#;
        let verify_extra = r#"{"Verify":{"program":"a","args":[]}}"#;
        let release_extra = r#"{"Release":{"folder":"a","all":true}}"#;
        let release_by_program = r#"{"Release":{"program":"a"}}"#;

        assert!(
            read_bytes(&frame(launch)).await.is_ok(),
            "the shape itself reads"
        );
        for body in [
            r#"{"Run":{"command":"cmd"}}"#,
            extra,
            verify_extra,
            release_extra,
            release_by_program,
            r#"{"Launch":"#,
            "",
        ] {
            assert!(read_bytes(&frame(body)).await.is_err(), "{body}");
        }
        assert!(read_bytes(&frame(launch)[..6]).await.is_err(), "cut short");
    }

    #[test]
    fn a_launch_whose_reply_timed_out_may_still_have_started() {
        let failed = [
            BrokerError::Declined,
            BrokerError::Refused("no".to_owned()),
            BrokerError::Lost(io::Error::other("gone")),
        ];

        assert!(matches!(launched(Ok(7)), Ok(Some(7))), "replied");
        assert!(
            matches!(launched(Err(BrokerError::TimedOut)), Ok(None)),
            "timed out"
        );
        for error in failed {
            assert!(launched(Err(error)).is_err(), "failed");
        }
    }

    #[test]
    fn the_arguments_read_back_and_refuse_anything_else() {
        let pipe = format!("{PIPE_PREFIX}00ff");
        let parse = |line: &str| parse_arguments(line.split(' ').map(OsString::from));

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

        let checked = check_launch(&game(global.clone())).unwrap();

        assert_eq!(
            checked,
            Checked {
                cwd: global.parent().unwrap().to_owned(),
                program: global
            },
            "global"
        );
        assert!(check_launch(&game(cn)).is_ok(), "cn");
    }

    #[test]
    fn a_game_path_off_a_drive_is_refused_before_it_opens() {
        let devices = [
            r"\\.\pipe\GenshinImpact.exe",
            r"\\?\pipe\GenshinImpact.exe",
            r"\\?\GLOBALROOT\Device\NamedPipe\GenshinImpact.exe",
            r"\\.\C:\Games\GenshinImpact.exe",
            r"\\?\UNC\host\share\GenshinImpact.exe",
            r"\\host\share\GenshinImpact.exe",
            r"\\?\C:GenshinImpact.exe",
            "//./pipe/GenshinImpact.exe",
        ];

        for device in devices {
            let refused = check_game(Path::new(device));
            assert!(
                matches!(refused, Err(Refusal::Device(_))),
                "{device}: {refused:?}"
            );
        }
        for drive in [
            r"C:\Games\GenshinImpact.exe",
            r"\\?\C:\Games\GenshinImpact.exe",
        ] {
            let checked = check_game(Path::new(drive));
            assert!(
                !matches!(checked, Err(Refusal::Device(_))),
                "{drive}: {checked:?}"
            );
        }
    }

    #[test]
    fn a_game_launch_refuses_other_programs() {
        let root = tempfile::tempdir().unwrap();
        let other = touch(&root.path().join("game/cmd.exe"));
        let check = |path: PathBuf| check_launch(&game(path));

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

        let refused = check_launch(&game(link));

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
    fn a_folder_stays_unlocked_until_its_last_job_ends() {
        let (game, other) = (Path::new(r"C:\Games\a"), Path::new(r"C:\Games\b"));
        let mut holds = Holds::new();

        holds.begin(game);
        holds.begin(game);
        holds.end(game);

        assert!(!holds.may_lock(game), "one job left");
        assert!(holds.may_lock(other), "another folder");

        holds.end(game);

        assert!(holds.may_lock(game), "no job left");
    }

    #[test]
    fn ending_a_job_that_never_began_counts_nothing() {
        let game = Path::new(r"C:\Games\a");
        let mut holds = Holds::new();

        holds.end(game);
        holds.begin(game);

        assert!(!holds.may_lock(game), "the job after it still counts");

        holds.end(game);
        holds.end(game);

        assert!(holds.may_lock(game), "no job left");
    }

    #[test]
    fn a_folder_its_install_left_locks_again_after_a_job() {
        let game = Path::new(r"C:\Games\a");
        let mut holds = Holds::new();

        holds.leave(game.to_owned());

        assert!(!holds.may_lock(game), "left");

        holds.begin(game);

        assert!(!holds.may_lock(game), "a job on the listed folder");

        holds.end(game);

        assert!(holds.may_lock(game), "after that job");
    }

    #[test]
    fn a_folder_its_install_left_locks_again_once_listed_again() {
        let game = Path::new(r"C:\Games\a");
        let mut holds = Holds::new();

        holds.leave(game.to_owned());
        holds.enter(game);

        assert!(holds.may_lock(game));
    }

    #[test]
    fn a_held_game_is_untouched_only_while_its_journal_and_usn_hold() {
        let held = Stamp { journal: 0x01DA_2B3C_4D5E_6F70, usn: 0x1234_5678 };

        assert!(untouched(held, held));
        assert!(held.is_journaled());

        let later = Stamp { usn: held.usn + 0x60, ..held };
        assert!(!untouched(held, later), "a later change");
        let recreated = Stamp { journal: held.journal + 1, ..held };
        assert!(!untouched(held, recreated), "a new journal");
        let failed = Stamp { journal: 0, usn: 0 };
        assert!(!untouched(held, failed), "a read that failed");

        for unjournaled in [
            failed,
            Stamp { journal: 0, ..held },
            Stamp { usn: 0, ..held },
            Stamp { usn: -1, ..held },
        ] {
            assert!(!unjournaled.is_journaled(), "{unjournaled:?}");
            assert!(!untouched(unjournaled, unjournaled), "{unjournaled:?}");
        }
    }

    #[test]
    fn a_reparse_point_or_cloud_file_is_unsettled() {
        for (flag, why) in UNSETTLED_ATTRIBUTES {
            assert_eq!(unsettled(flag, 0, 0), Some(why), "{flag:#x}");
            assert_eq!(
                unsettled(flag | 0x20, 0, 0),
                Some(why),
                "{flag:#x} and archive"
            );
        }
        // 0x40000 by handle is `FILE_ATTRIBUTE_EA`, which Code Integrity stamps on exes it ran.
        for plain in [0, 0x1, 0x20, 0x21, 0x80, 0x800, 0x2000, 0x4_0000] {
            assert_eq!(unsettled(plain, 0, 0), None, "{plain:#x}");
        }
    }

    #[test]
    fn only_a_compressed_overlay_passes_as_a_reparse_point() {
        let cloud = 0x9000_001A;
        let symlink = 0xA000_000C;

        assert_eq!(
            unsettled(REPARSE_POINT | 0x20, WOF_REPARSE_TAG, WOF_PROVIDER_FILE),
            None,
            "WOF"
        );
        for (flag, why) in UNSETTLED_ATTRIBUTES.into_iter().skip(1) {
            let refused = unsettled(REPARSE_POINT | flag, WOF_REPARSE_TAG, WOF_PROVIDER_FILE);
            assert_eq!(refused, Some(why), "WOF and {flag:#x}");
        }
        // 1 is the WIM provider, 0 a provider we couldn't read.
        for provider in [0, 1, 3] {
            let refused = unsettled(REPARSE_POINT, WOF_REPARSE_TAG, provider);
            assert_eq!(refused, Some("a reparse point"), "WOF provider {provider}");
        }
        for tag in [
            cloud,
            symlink,
            0x9000_101A,
            0x8000_0013,
            WOF_REPARSE_TAG + 1,
        ] {
            let refused = unsettled(REPARSE_POINT, tag, WOF_PROVIDER_FILE);
            assert_eq!(refused, Some("a reparse point"), "{tag:#x}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_unsettled_attributes_match_windows() {
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_UNPINNED, WOF_PROVIDER_FILE as FILE,
        };
        use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_WOF;

        let flags = UNSETTLED_ATTRIBUTES.map(|(flag, _)| flag);

        assert_eq!(WOF_REPARSE_TAG, IO_REPARSE_TAG_WOF, "WOF");
        assert_eq!(WOF_PROVIDER_FILE, FILE, "WOF's file provider");
        assert_eq!(
            flags,
            [
                FILE_ATTRIBUTE_REPARSE_POINT,
                FILE_ATTRIBUTE_OFFLINE,
                FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
                FILE_ATTRIBUTE_PINNED,
                FILE_ATTRIBUTE_UNPINNED,
            ]
        );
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
    fn a_registration_names_only_an_open_shen_binary_by_a_plain_path() {
        let root = tempfile::tempdir().unwrap();
        let install_dir = root.path().join("open-shen");
        let user_dir = root.path().join("user");
        let binary = open_shen_install::paths::server_exe(&install_dir);

        let missing = check_register(&register(install_dir.clone(), user_dir.clone()));
        touch(&binary);
        let paths = check_register(&register(install_dir.clone(), user_dir.clone())).unwrap();
        let relative = check_register(&register(PathBuf::from("open-shen"), user_dir.clone()));
        let climbing = check_register(&register(install_dir, root.path().join("a/../b")));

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

    #[test]
    fn a_registration_refuses_device_paths() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("open-shen");
        touch(&open_shen_install::paths::server_exe(&folder));
        let devices = [
            r"\\.\pipe\open-shen",
            r"\\host\pipe\open-shen",
            r"\\?\C:\open-shen",
            "//./pipe/open-shen",
            "//?/C:/open-shen",
        ];

        for device in devices {
            let install = check_register(&register(PathBuf::from(device), folder.clone()));
            let user = check_register(&register(folder.clone(), PathBuf::from(device)));
            assert!(
                matches!(install, Err(Refusal::Device(_))),
                "{device}: {install:?}"
            );
            assert!(
                matches!(user, Err(Refusal::Device(_))),
                "{device}: {user:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_server_linked_to_another_file_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let secret = touch(&root.path().join("elsewhere/secret"));
        let install_dir = root.path().join("open-shen");
        fs::create_dir_all(&install_dir).unwrap();
        let binary = open_shen_install::paths::server_exe(&install_dir);
        std::os::unix::fs::symlink(&secret, &binary).unwrap();

        let refused = check_register(&register(install_dir, root.path().join("user")));

        assert!(
            matches!(refused, Err(Refusal::NotTheServer(_))),
            "{refused:?}"
        );
    }
}

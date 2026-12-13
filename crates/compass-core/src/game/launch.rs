use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::Install;

const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Generous, since a companion that starts the game itself may take its time.
const START_TIMEOUT: Duration = Duration::from_secs(120);

/// What to start.
///
/// The Linux launcher wraps this in its runner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    Starting,
    Running,
    Exited { session: Duration },
    NeverStarted,
}

impl Install {
    pub fn launch_spec(&self, args: Vec<String>) -> LaunchSpec {
        LaunchSpec {
            program: self.executable(),
            args,
            env: Vec::new(),
            cwd: self.folder().into(),
        }
    }
}

/// Starts a companion with the `runas` verb, behind a UAC prompt of its own.
///
/// Blocks until the prompt is answered, so call it off the UI thread (`spawn_blocking`).
/// The spec's environment doesn't go along: a companion carries none.
#[cfg(windows)]
pub fn launch_elevated(spec: &LaunchSpec) -> std::io::Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |text: &OsStr| -> Vec<u16> { text.encode_wide().chain([0]).collect() };
    let arguments: Vec<String> = spec.args.iter().map(|arg| quote_windows_arg(arg)).collect();
    let verb = wide(OsStr::new("runas"));
    let program = wide(without_verbatim_prefix(&spec.program).as_os_str());
    let parameters = wide(OsStr::new(&arguments.join(" ")));
    let directory = wide(without_verbatim_prefix(&spec.cwd).as_os_str());

    // SAFETY: each pointer is a NUL-terminated buffer that outlives the call.
    let instance = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            program.as_ptr(),
            parameters.as_ptr(),
            directory.as_ptr(),
            SW_SHOWNORMAL,
        )
    };

    // Success is any value above 32, a quirk kept from 16-bit Windows.
    let code = instance as isize;
    if code <= 32 {
        return Err(std::io::Error::other(format!(
            "ShellExecuteW failed with code {code}"
        )));
    }

    Ok(())
}

/// Turns a canonical `\\?\C:\games` or `\\?\UNC\host\share` back into the form the shell takes.
#[cfg(any(windows, test))]
pub fn without_verbatim_prefix(path: &std::path::Path) -> std::ffi::OsString {
    use std::ffi::OsString;

    let Some(text) = path.to_str() else {
        return path.as_os_str().to_owned();
    };

    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return OsString::from(format!(r"\\{share}"));
    }

    text.strip_prefix(r"\\?\")
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
        .map_or_else(|| OsString::from(text), OsString::from)
}

/// Checks `Path::starts_with` without the `\\?\` dunce keeps on long or oddly named paths.
pub(crate) fn starts_with_plain(path: &Path, base: &Path) -> bool {
    #[cfg(windows)]
    {
        Path::new(&without_verbatim_prefix(path)).starts_with(without_verbatim_prefix(base))
    }

    #[cfg(not(windows))]
    path.starts_with(base)
}

/// Quotes one argument the way `CommandLineToArgvW` splits it back.
#[cfg(any(windows, test))]
fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }

    // Backslashes only escape when a quote follows them.
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for character in arg.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push(character);
                backslashes = 0;
            }
        }
    }

    quoted.extend(std::iter::repeat_n('\\', backslashes * 2));
    quoted.push('"');

    quoted
}

/// Waits for the install's game to start, then for it to exit, reporting each change on `state`.
pub async fn watch_game(install: &Install, state: &watch::Sender<GameState>) -> GameState {
    let install = install.clone();
    let probe = move || {
        let install = install.clone();
        async move {
            tokio::task::spawn_blocking(move || install.is_running())
                .await
                .unwrap_or(false)
        }
    };

    watch_with(probe, state).await
}

async fn watch_with<F, Fut>(mut running: F, state: &watch::Sender<GameState>) -> GameState
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let deadline = Instant::now() + START_TIMEOUT;
    while !running().await {
        if Instant::now() >= deadline {
            state.send_replace(GameState::NeverStarted);
            return GameState::NeverStarted;
        }

        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let started = Instant::now();
    state.send_replace(GameState::Running);
    loop {
        tokio::time::sleep(POLL_INTERVAL).await;
        if !running().await {
            break;
        }
    }

    let exited = GameState::Exited { session: started.elapsed() };
    state.send_replace(exited);

    exited
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn windows_arguments_are_quoted_only_when_needed() {
        assert_eq!(quote_windows_arg("-screen-width"), "-screen-width", "plain");
        assert_eq!(quote_windows_arg("a b"), "\"a b\"", "space");
        assert_eq!(quote_windows_arg(""), "\"\"", "empty");
        assert_eq!(
            quote_windows_arg(r#"say "hi""#),
            r#""say \"hi\"""#,
            "inner quotes"
        );
        assert_eq!(
            quote_windows_arg(r"C:\a b\"),
            r#""C:\a b\\""#,
            "trailing backslash"
        );
    }

    #[test]
    fn the_verbatim_prefix_comes_off_drive_and_share_paths_only() {
        let strip = |text: &str| without_verbatim_prefix(std::path::Path::new(text));
        assert_eq!(strip(r"\\?\C:\games"), r"C:\games", "drive");
        assert_eq!(strip(r"\\?\UNC\host\share"), r"\\host\share", "share");
        assert_eq!(
            strip(r"\\?\Volume{1}\games"),
            r"\\?\Volume{1}\games",
            "volume guid kept"
        );
        assert_eq!(strip(r"C:\games"), r"C:\games", "plain");
    }

    #[cfg(windows)]
    #[test]
    fn a_verbatim_path_starts_with_its_plain_parent() {
        let games = Path::new(r"B:\Games");
        assert!(
            starts_with_plain(Path::new(r"\\?\B:\Games\Genshin Impact"), games),
            "verbatim child"
        );
        assert!(
            starts_with_plain(Path::new(r"B:\Games\Genshin Impact"), Path::new(r"\\?\B:\")),
            "verbatim parent"
        );
        assert!(
            starts_with_plain(
                Path::new(r"\\?\UNC\host\share\Games"),
                Path::new(r"\\host\share")
            ),
            "share"
        );
        assert!(
            !starts_with_plain(Path::new(r"\\?\B:\Other"), games),
            "other folder"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_watch_reports_running_then_the_session_length() {
        let polls = Arc::new(AtomicU32::new(0));
        let counter = Arc::clone(&polls);
        // Absent for 3 polls, present for 5, then gone.
        let probe = move || {
            let poll = counter.fetch_add(1, Ordering::SeqCst);
            async move { (3..8).contains(&poll) }
        };

        let (state, mut seen) = watch::channel(GameState::Starting);
        let watcher = tokio::spawn(async move { watch_with(probe, &state).await });
        seen.changed().await.expect("state changes");
        assert_eq!(*seen.borrow(), GameState::Running, "running once seen");

        let end = watcher.await.expect("watch finishes");
        assert_eq!(
            end,
            GameState::Exited { session: POLL_INTERVAL * 5 },
            "five polls up"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_game_that_never_appears_times_out() {
        let (state, seen) = watch::channel(GameState::Starting);
        let end = watch_with(|| async { false }, &state).await;
        assert_eq!(end, GameState::NeverStarted, "timed out");
        assert_eq!(*seen.borrow(), GameState::NeverStarted, "reported");
    }
}

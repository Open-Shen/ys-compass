use std::future::Future;
use std::path::PathBuf;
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

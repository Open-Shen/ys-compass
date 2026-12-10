//! How Compass stops a Local server so every player is saved first.

use std::time::Duration;

use super::config::DEFAULT_SHUTDOWN_TIMEOUT_MS;

const CTRL_U: u8 = 0x15;
const CTRL_C: u8 = 0x03;
const KEY_GAP: Duration = Duration::from_millis(150);
/// The server logs `shutdown requested` as soon as it takes the Ctrl+C.
const CONFIRM_WAIT: Duration = Duration::from_secs(2);
/// Past `shutdown_timeout_ms`, so a server that times out still gets to exit on its own.
const EXIT_MARGIN: Duration = Duration::from_secs(5);
/// A second Ctrl+C exits at once with 130, so this only covers a hung process.
const FORCE_GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Unix,
    Windows,
}

impl Os {
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Unix
    };
}

/// Send `graceful` once, `key_gap` apart, then wait up to `wait` for the server to save and exit.
///
/// Never a second Ctrl+C unasked: after `shutdown requested` the server exits without saving.
/// Force stop is the user's call after that: send `force`, then kill after `force_wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopPlan {
    pub graceful: &'static [u8],
    /// Between `graceful` keys: the line editor drops a Ctrl+C read with the Ctrl+U before it.
    pub key_gap: Duration,
    /// No shutdown line by then: a typed line ate the Ctrl+C, so offer the user another.
    pub confirm_wait: Duration,
    pub wait: Duration,
    /// Exits with 130 without saving the players, so the UI has to say data is lost.
    pub force: &'static [u8],
    pub force_wait: Duration,
}

impl StopPlan {
    /// The plan for `config_text`, the server's `open-shen.toml`.
    pub fn new(os: Os, config_text: &str) -> Self {
        // Only Unix's line editor takes Ctrl+U; on Windows a first Ctrl+C clears a typed line.
        let graceful: &'static [u8] = match os {
            Os::Unix => &[CTRL_U, CTRL_C],
            Os::Windows => &[CTRL_C],
        };

        Self {
            graceful,
            key_gap: KEY_GAP,
            confirm_wait: CONFIRM_WAIT,
            wait: shutdown_timeout(config_text) + EXIT_MARGIN,
            force: &[CTRL_C],
            force_wait: FORCE_GRACE,
        }
    }
}

/// `[server] shutdown_timeout_ms`, or Open Shen's default when unset or unreadable.
fn shutdown_timeout(config_text: &str) -> Duration {
    let millis = config_text
        .parse::<toml::Table>()
        .ok()
        .and_then(|table| {
            table
                .get("server")?
                .get("shutdown_timeout_ms")?
                .as_integer()
        })
        .and_then(|millis| u64::try_from(millis).ok())
        .unwrap_or(DEFAULT_SHUTDOWN_TIMEOUT_MS);

    Duration::from_millis(millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_clears_the_line_before_ctrl_c_and_windows_sends_ctrl_c_alone() {
        assert_eq!(StopPlan::new(Os::Unix, "").graceful, b"\x15\x03");
        assert_eq!(StopPlan::new(Os::Windows, "").graceful, b"\x03");
        assert_eq!(StopPlan::new(Os::Unix, "").force, b"\x03");
    }

    #[test]
    fn the_graceful_keys_go_out_apart_so_the_line_editor_reads_each() {
        let plan = StopPlan::new(Os::Unix, "");
        assert!(plan.key_gap >= Duration::from_millis(100), "{plan:?}");
        assert!(plan.key_gap < plan.confirm_wait, "{plan:?}");
    }

    #[test]
    fn a_zero_shutdown_timeout_still_waits_past_the_confirm_window() {
        let plan = StopPlan::new(Os::Windows, "[server]\nshutdown_timeout_ms = 0\n");
        assert!(plan.wait > plan.confirm_wait, "{plan:?}");
    }

    #[test]
    fn the_wait_is_the_configured_timeout_or_90_seconds_plus_a_margin() {
        let custom = "[server]\nregion = \"local\"\nshutdown_timeout_ms = 30000\n";
        assert_eq!(
            StopPlan::new(Os::Unix, custom).wait,
            Duration::from_secs(35)
        );
        assert_eq!(
            StopPlan::new(Os::Unix, "[server]\n").wait,
            Duration::from_secs(95)
        );
        assert_eq!(
            StopPlan::new(Os::Unix, "not toml [").wait,
            Duration::from_secs(95)
        );
        let negative = "[server]\nshutdown_timeout_ms = -1\n";
        assert_eq!(
            StopPlan::new(Os::Unix, negative).wait,
            Duration::from_secs(95)
        );
    }
}

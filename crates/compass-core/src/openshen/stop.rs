//! How Compass stops a Local server so every player is saved first.

use std::time::Duration;

use super::config::DEFAULT_SHUTDOWN_TIMEOUT_MS;

const CTRL_U: u8 = 0x15;
const CTRL_C: u8 = 0x03;
/// The server logs `shutdown requested` as soon as it takes the Ctrl+C.
const CONFIRM_WAIT: Duration = Duration::from_secs(2);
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

/// Send `graceful`, then `retry` once if no shutdown line shows, then wait up to `wait`.
///
/// Force stop is the user's call after that: send `force`, then kill after `force_wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopPlan {
    pub graceful: &'static [u8],
    /// Only while `readiness::is_shutdown_requested` has matched no line within `confirm_wait`.
    pub retry: &'static [u8],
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
            retry: &[CTRL_C],
            confirm_wait: CONFIRM_WAIT,
            wait: shutdown_timeout(config_text),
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
    fn a_missing_shutdown_line_earns_exactly_one_more_ctrl_c_on_both_systems() {
        for os in [Os::Unix, Os::Windows] {
            let plan = StopPlan::new(os, "");
            assert_eq!(plan.retry, b"\x03", "{os:?}");
            assert!(
                plan.confirm_wait < plan.wait,
                "{os:?}: confirm before the long wait"
            );
        }
    }

    #[test]
    fn the_wait_comes_from_the_config_or_defaults_to_90_seconds() {
        let custom = "[server]\nregion = \"local\"\nshutdown_timeout_ms = 30000\n";
        assert_eq!(
            StopPlan::new(Os::Unix, custom).wait,
            Duration::from_secs(30)
        );
        assert_eq!(
            StopPlan::new(Os::Unix, "[server]\n").wait,
            Duration::from_secs(90)
        );
        assert_eq!(
            StopPlan::new(Os::Unix, "not toml [").wait,
            Duration::from_secs(90)
        );
        let negative = "[server]\nshutdown_timeout_ms = -1\n";
        assert_eq!(
            StopPlan::new(Os::Unix, negative).wait,
            Duration::from_secs(90)
        );
    }
}

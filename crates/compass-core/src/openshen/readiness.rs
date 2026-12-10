//! Where a Local server is in its life: starting, ready to take logins, or shutting down.

use std::time::Duration;

use tokio::time::{Instant, sleep};
use tracing::debug;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
#[error("the server's /healthz didn't answer within {0:?}")]
pub struct NotReady(pub Duration);

/// Polls `/healthz` on the HTTP port until it answers 200 or `timeout` passes.
pub async fn wait_until_healthy(
    client: &reqwest::Client,
    http_port: u16,
    timeout: Duration,
) -> Result<(), NotReady> {
    let url = format!("http://127.0.0.1:{http_port}/healthz");
    let deadline = Instant::now() + timeout;
    loop {
        match client.get(&url).timeout(REQUEST_TIMEOUT).send().await {
            Ok(response) if response.status().is_success() => return Ok(()),
            Ok(response) => debug!("/healthz answered {}", response.status()),
            Err(error) => debug!("/healthz not up yet: {error}"),
        }

        if Instant::now() + POLL_INTERVAL > deadline {
            return Err(NotReady(timeout));
        }
        sleep(POLL_INTERVAL).await;
    }
}

/// The game listener's startup line; logged before the gate, sdk and dispatch start.
pub fn is_ready_hint(line: &str) -> bool {
    line.contains("game serving tunnels at")
}

/// Logged when the server takes the first Ctrl+C; another Ctrl+C after it skips the saves.
pub fn is_shutdown_requested(line: &str) -> bool {
    line.trim_end()
        .trim_end_matches("\u{1b}[0m")
        .ends_with("shutdown requested")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_matches_the_game_line_through_colour_codes_and_nothing_else() {
        let coloured = "\u{1b}[2m2026-12-09T10:00:00Z\u{1b}[0m \u{1b}[32m INFO\u{1b}[0m \
                        open_shen_game: game serving tunnels at mem://game-1";
        assert!(is_ready_hint(coloured), "coloured line");
        assert!(
            is_ready_hint("INFO game serving tunnels at 127.0.0.1:22200"),
            "plain line"
        );
        assert!(
            !is_ready_hint("INFO gate listening on 0.0.0.0:22102"),
            "other line"
        );
    }

    #[test]
    fn the_shutdown_line_matches_only_at_the_end_of_a_line() {
        let coloured =
            "\u{1b}[32m INFO\u{1b}[0m open_shen_bootstrap::shutdown: shutdown requested\u{1b}[0m";
        assert!(is_shutdown_requested(coloured), "coloured line");
        assert!(
            is_shutdown_requested("INFO shutdown requested\r\n"),
            "CRLF from ConPTY"
        );
        assert!(
            !is_shutdown_requested(
                "ERROR second shutdown signal, exiting without waiting for servers"
            ),
            "the forced exit line"
        );
        assert!(
            !is_shutdown_requested("WARN shutdown requested by node 3, ignoring"),
            "mid-line"
        );
    }
}

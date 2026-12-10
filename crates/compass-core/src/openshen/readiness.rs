//! Where a Local server is in its life: starting, ready to take logins, or shutting down.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::time::{Instant, sleep};
use tracing::debug;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum NotReady {
    #[error("the server's /healthz didn't answer within {0:?}")]
    Timeout(Duration),
    #[error("the server exited before /healthz answered")]
    Exited,
    #[error("HTTP client: {0}")]
    Client(#[from] reqwest::Error),
}

/// Polls `/healthz` at `http` until it answers 200, `exited` resolves or `timeout` passes.
///
/// Another program answering on the port reads as ready too.
pub async fn wait_until_healthy(
    http: SocketAddr,
    timeout: Duration,
    exited: impl Future<Output = ()>,
) -> Result<(), NotReady> {
    // No proxy: HTTP_PROXY would send a loopback health check off to some other machine.
    let client = reqwest::Client::builder().no_proxy().build()?;
    let url = format!("http://{http}/healthz");
    let deadline = Instant::now() + timeout;
    let poll = async {
        loop {
            match client.get(&url).timeout(REQUEST_TIMEOUT).send().await {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) => debug!("/healthz answered {}", response.status()),
                Err(error) => debug!("/healthz not up yet: {error}"),
            }

            if Instant::now() + POLL_INTERVAL > deadline {
                return Err(NotReady::Timeout(timeout));
            }
            sleep(POLL_INTERVAL).await;
        }
    };

    tokio::select! {
        biased;
        () = exited => Err(NotReady::Exited),
        result = poll => result,
    }
}

/// Matches the game listener's startup line.
///
/// It's logged before the gate, sdk and dispatch start, so it's only a hint.
pub fn is_ready_hint(line: &str) -> bool {
    line.contains("game serving tunnels at")
}

/// `ConPTY` breaks lines at the terminal width, so spawn the server at least this wide.
pub const MIN_PTY_COLUMNS: u16 = 200;
const ESC: char = '\u{1b}';
const BEL: char = '\u{7}';

/// Matches the line logged when the server takes the first Ctrl+C.
///
/// Another Ctrl+C after it skips the saves.
pub fn is_shutdown_requested(line: &str) -> bool {
    strip_escapes(line).contains("shutdown requested")
}

/// `line` without its CSI, OSC and other escape sequences.
fn strip_escapes(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(character) = chars.next() {
        if character != ESC {
            plain.push(character);
            continue;
        }

        match chars.next() {
            // CSI: parameters, then a final byte from `@` to `~`.
            Some('[') => {
                for character in chars.by_ref() {
                    if ('@'..='~').contains(&character) {
                        break;
                    }
                }
            }
            // OSC: up to BEL or ESC `\`.
            Some(']') => {
                while let Some(character) = chars.next() {
                    if character == BEL {
                        break;
                    }
                    if character == ESC {
                        chars.next();
                        break;
                    }
                }
            }
            // Intermediates from space to `/`, then one final byte.
            Some(' '..='/') => {
                for character in chars.by_ref() {
                    if !(' '..='/').contains(&character) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_server_that_exits_before_answering_is_reported_as_exited() {
        let nowhere = SocketAddr::from(([127, 0, 0, 1], 1));
        let result =
            wait_until_healthy(nowhere, Duration::from_secs(60), std::future::ready(())).await;
        assert!(matches!(result, Err(NotReady::Exited)), "{result:?}");
    }

    /// A stub server on a free port that answers every request with `status`.
    async fn stub(status: &'static str) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("free port");
        let address = listener.local_addr().expect("bound");
        let serve = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0; 1024];
                let _ = stream.read(&mut request).await;
                let reply =
                    format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });

        (address, serve)
    }

    #[tokio::test]
    async fn a_port_answering_200_is_ready() {
        let (address, serve) = stub("200 OK").await;

        let result =
            wait_until_healthy(address, Duration::from_secs(5), std::future::pending()).await;

        serve.abort();
        assert!(result.is_ok(), "{result:?}");
    }

    #[tokio::test]
    async fn a_port_nothing_listens_on_times_out() {
        let free = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("free port");
        let address = free.local_addr().expect("bound");
        drop(free);

        let result =
            wait_until_healthy(address, Duration::from_millis(600), std::future::pending()).await;

        assert!(matches!(result, Err(NotReady::Timeout(_))), "{result:?}");
    }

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
    fn the_shutdown_line_matches_through_any_escape_sequence() {
        let coloured =
            "\u{1b}[32m INFO\u{1b}[0m open_shen_bootstrap::shutdown: shutdown requested\u{1b}[0m";
        assert!(is_shutdown_requested(coloured), "colour codes");
        assert!(
            is_shutdown_requested("INFO shutdown requested\r\n"),
            "CRLF from ConPTY"
        );
        assert!(
            is_shutdown_requested("\u{1b}]0;open-shen\u{7}INFO shutdown\u{1b}[1;2m requested"),
            "OSC title and a CSI inside the phrase"
        );
        assert!(
            is_shutdown_requested("\u{1b}(BINFO shutdown\u{1b}7 requested\u{1b}]8;;\u{1b}\\"),
            "charset, cursor save and an OSC ended by ST"
        );
        assert!(
            !is_shutdown_requested(
                "ERROR second shutdown signal, exiting without waiting for servers"
            ),
            "the forced exit line"
        );
    }
}

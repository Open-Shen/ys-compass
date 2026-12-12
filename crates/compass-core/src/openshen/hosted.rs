//! Whether a Hosted address answers as an Open Shen server does for the patch.

use std::error::Error;
use std::iter;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde_json::Value;
use tracing::debug;

use super::{Scheme, ServerAddress};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const REQUIRED_FIELDS: [&str; 3] = ["sdkServer", "dispatchServer", "dispatchKey"];

/// The URL the patch fetches first: the address as typed, `/server.json` for no path or `/`.
pub fn server_json_url(address: &ServerAddress) -> String {
    let origin = ServerAddress {
        scheme: Some(address.scheme.unwrap_or(Scheme::Http)),
        path: String::new(),
        ..address.clone()
    };
    let typed = &address.path;
    let (path, query) = typed.split_at(typed.find('?').unwrap_or(typed.len()));
    let path = if path.is_empty() || path == "/" {
        "/server.json"
    } else {
        path
    };

    format!("{origin}{path}{query}")
}

/// Is this the 200 and `server.json` body the patch needs to start?
pub fn answers_like_open_shen(status: StatusCode, body: &[u8]) -> bool {
    status == StatusCode::OK
        && serde_json::from_slice::<Value>(body).is_ok_and(|json| {
            REQUIRED_FIELDS
                .iter()
                .all(|field| json.get(field).is_some_and(Value::is_string))
        })
}

/// Fetches the address's `server.json` and checks the answer.
pub async fn is_online(http: Client, address: ServerAddress) -> bool {
    let url = server_json_url(&address);
    // The query may carry a token, so it stays out of the log.
    let shown = url.split('?').next().unwrap_or_default();
    let answer = async {
        let response = http.get(&url).timeout(PROBE_TIMEOUT).send().await?;
        let status = response.status();

        Ok::<_, reqwest::Error>((status, response.bytes().await?))
    };

    match answer.await {
        Ok((status, body)) if answers_like_open_shen(status, &body) => true,
        Ok((status, body)) => {
            debug!(
                "{shown} answered {status} without a server.json ({} bytes)",
                body.len()
            );
            false
        }
        Err(error) => {
            let error: &(dyn Error + 'static) = &error.without_url();
            let causes: Vec<String> = iter::successors(Some(error), |&cause| cause.source())
                .map(ToString::to_string)
                .collect();
            debug!("{shown} didn't answer: {}", causes.join(": "));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> String {
        server_json_url(&ServerAddress::parse(text).expect("valid address"))
    }

    #[test]
    fn the_probe_fetches_server_json_where_the_patch_does() {
        assert_eq!(
            url("play.example.org"),
            "http://play.example.org:8080/server.json",
            "bare"
        );
        assert_eq!(
            url("HTTPS://play.example.org:443/"),
            "https://play.example.org/server.json",
            "root"
        );
        assert_eq!(
            url("https://play.example.org/?token=abc"),
            "https://play.example.org/server.json?token=abc",
            "query"
        );
        assert_eq!(
            url("http://[::1]:8081/eu/config.json"),
            "http://[::1]:8081/eu/config.json",
            "path"
        );
    }

    const SERVER_JSON: &str = r#"{"sdkServer":"https://play.example.org","dispatchServer":"https://play.example.org","dispatchKey":"-----BEGIN PUBLIC KEY-----\nMIIB\n-----END PUBLIC KEY-----\n"}"#;

    #[test]
    fn only_a_200_with_the_patchs_fields_counts_as_online() {
        assert!(
            answers_like_open_shen(StatusCode::OK, SERVER_JSON.as_bytes()),
            "server.json"
        );
        assert!(
            !answers_like_open_shen(StatusCode::NOT_FOUND, SERVER_JSON.as_bytes()),
            "error status"
        );
        assert!(
            !answers_like_open_shen(StatusCode::OK, b"<html>It works!</html>"),
            "web page"
        );
        assert!(
            !answers_like_open_shen(StatusCode::OK, br#"{"sdkServer":"x","dispatchServer":"y"}"#),
            "no dispatch key"
        );
        assert!(
            !answers_like_open_shen(
                StatusCode::OK,
                br#"{"sdkServer":"x","dispatchServer":"y","dispatchKey":1}"#
            ),
            "key not a string"
        );
    }
}

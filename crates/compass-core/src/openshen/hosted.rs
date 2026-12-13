//! Whether a Hosted address answers as an Open Shen server does for the patch.

use std::error::Error;
use std::iter;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::redirect::{Attempt, Policy};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use tracing::debug;

use super::socials::{self, ServerSocial};
use super::{DEFAULT_HTTP_PORT, Scheme, ServerAddress};

/// Open Shen's demo server, saved as the address box would save it.
pub const DEFAULT_ADDRESS: &str = "https://openshen.net";

/// The patch's `FETCH_DEADLINE`.
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(3);
/// The patch's `MAX_BODY_LEN`.
const MAX_BODY_LEN: usize = 64 * 1024;
const MAX_REDIRECTS: usize = 10;
const USER_AGENT: &str = concat!("ys-compass/", env!("CARGO_PKG_VERSION"));

const PEM_HEADER: &str = "-----BEGIN PUBLIC KEY-----";
const PEM_FOOTER: &str = "-----END PUBLIC KEY-----";
/// SPKI and PKCS#1 headers of an RSA-2048 key, up to its modulus.
const RSA_2048_SPKI_HEAD: [u8; 33] = [
    0x30, 0x82, 0x01, 0x22, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01,
    0x01, 0x05, 0x00, 0x03, 0x82, 0x01, 0x0f, 0x00, 0x30, 0x82, 0x01, 0x0a, 0x02, 0x82, 0x01, 0x01,
    0x00,
];
const EXPONENT_65537_DER: [u8; 5] = [0x02, 0x03, 0x01, 0x00, 0x01];
const RSA_2048_SPKI_LEN: usize = 294;

/// The fields the patch reads from `server.json`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerJson {
    sdk_server: String,
    dispatch_server: String,
    sdk_key: Option<String>,
    dispatch_key: String,
    #[serde(default)]
    socials: serde_json::Value,
}

/// The origin that answered and the links its `server.json` lists.
#[derive(Debug)]
pub struct Resolved {
    pub origin: ServerAddress,
    pub socials: Vec<ServerSocial>,
}

/// Lists the origins to try in order: a bare host gets https, http, then http on 8080.
///
/// Any other address is tried as typed.
pub fn candidates(address: &ServerAddress) -> Vec<ServerAddress> {
    if !address.bare_host {
        return vec![address.clone()];
    }

    let origin = |scheme: Scheme, port| ServerAddress {
        scheme: Some(scheme),
        port,
        bare_host: false,
        ..address.clone()
    };

    vec![
        origin(Scheme::Https, Scheme::Https.default_port()),
        origin(Scheme::Http, Scheme::Http.default_port()),
        origin(Scheme::Http, DEFAULT_HTTP_PORT),
    ]
}

/// Finds the first of `address`'s candidates whose `server.json` answers like Open Shen.
pub async fn resolve(address: ServerAddress) -> Option<Resolved> {
    let http = match client() {
        Ok(http) => http,
        Err(error) => {
            debug!("can't set up the Hosted probe's HTTP client: {error}");
            return None;
        }
    };

    for origin in candidates(&address) {
        if let Some(socials) = probe(&http, &origin).await {
            return Some(Resolved { origin, socials });
        }
    }

    None
}

/// Builds a client that fetches as the patch's `WinHTTP` session does.
fn client() -> reqwest::Result<Client> {
    let redirects = Policy::custom(|attempt: Attempt<'_>| {
        if attempt.previous().len() > MAX_REDIRECTS
            || is_downgrade(attempt.url(), attempt.previous())
        {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });

    // No proxy: the patch's session uses none, so a proxy could answer where the game can't.
    Client::builder()
        .no_proxy()
        .user_agent(USER_AGENT)
        .redirect(redirects)
        .timeout(ATTEMPT_TIMEOUT)
        .build()
}

/// Is `next` an https to http redirect, which `WinHTTP` refuses to follow?
fn is_downgrade(next: &reqwest::Url, previous: &[reqwest::Url]) -> bool {
    next.scheme() == "http" && previous.last().is_some_and(|url| url.scheme() == "https")
}

/// The socials of the `server.json` at `address`, if it answers like Open Shen.
async fn probe(http: &Client, address: &ServerAddress) -> Option<Vec<ServerSocial>> {
    let url = server_json_url(address);
    // The query may carry a token, so it stays out of the log.
    let shown = url.split('?').next().unwrap_or_default();

    match fetch(http, &url).await {
        Ok((status, body)) => {
            let socials = parse_server_json(status, &body);
            if socials.is_none() {
                debug!(
                    "{shown} answered {status} without a server.json the patch takes ({} bytes)",
                    body.len()
                );
            }
            socials
        }
        Err(error) => {
            let error: &(dyn Error + 'static) = &error.without_url();
            let causes: Vec<String> = iter::successors(Some(error), |&cause| cause.source())
                .map(ToString::to_string)
                .collect();
            debug!("{shown} didn't answer: {}", causes.join(": "));
            None
        }
    }
}

/// Stops reading past `MAX_BODY_LEN`, which is enough to refuse the body.
async fn fetch(http: &Client, url: &str) -> reqwest::Result<(StatusCode, Vec<u8>)> {
    let mut response = http.get(url).send().await?;
    let mut body = Vec::new();
    while body.len() <= MAX_BODY_LEN
        && let Some(chunk) = response.chunk().await?
    {
        body.extend_from_slice(&chunk);
    }

    Ok((response.status(), body))
}

/// Builds the URL the patch fetches first: `/server.json` for no path or `/`.
fn server_json_url(address: &ServerAddress) -> String {
    let typed = &address.path;
    let (path, query) = typed.split_at(typed.find('?').unwrap_or(typed.len()));
    let path = if path.is_empty() || path == "/" {
        "/server.json"
    } else {
        path
    };

    let origin = ServerAddress {
        scheme: Some(address.scheme.unwrap_or(Scheme::Http)),
        path: String::new(),
        ..address.clone()
    };

    format!("{origin}{path}{query}")
}

/// Reads the socials of a 200 and `server.json` body the patch's `parse_server_json` takes.
fn parse_server_json(status: StatusCode, body: &[u8]) -> Option<Vec<ServerSocial>> {
    if status != StatusCode::OK || body.len() > MAX_BODY_LEN {
        return None;
    }
    let json = serde_json::from_slice::<ServerJson>(body).ok()?;

    let taken = is_origin(&json.sdk_server)
        && is_origin(&json.dispatch_server)
        && is_rsa_2048_pem(&json.dispatch_key)
        && json.sdk_key.as_deref().is_none_or(is_rsa_key_value);

    taken.then(|| socials::parse(&json.socials))
}

/// The patch's `parse_origin`: a scheme, then nothing past the host but `/`.
fn is_origin(text: &str) -> bool {
    ServerAddress::parse(text)
        .is_ok_and(|url| url.scheme.is_some() && matches!(url.path.as_str(), "" | "/"))
}

fn is_rsa_2048_pem(pem: &str) -> bool {
    let body = pem
        .trim()
        .strip_prefix(PEM_HEADER)
        .and_then(|rest| rest.strip_suffix(PEM_FOOTER));
    let Some(body) = body else {
        return false;
    };

    let base64: String = body.split_ascii_whitespace().collect();
    STANDARD.decode(base64).is_ok_and(|der| {
        der.len() == RSA_2048_SPKI_LEN
            && der.starts_with(&RSA_2048_SPKI_HEAD)
            && der.ends_with(&EXPONENT_65537_DER)
    })
}

/// The patch's `check_sdk_key_xml`, plus the NUL its `CString` refuses.
fn is_rsa_key_value(xml: &str) -> bool {
    let body = xml
        .strip_prefix("<RSAKeyValue>")
        .and_then(|rest| rest.strip_suffix("</RSAKeyValue>"));
    let Some(body) = body else {
        return false;
    };

    !xml.contains('\0')
        && ["Modulus", "Exponent"]
            .iter()
            .all(|name| has_base64_element(body, name))
}

fn has_base64_element(body: &str, name: &str) -> bool {
    let value = body
        .split_once(&format!("<{name}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
        .map(|(value, _)| value);

    value.is_some_and(|value| !value.is_empty() && STANDARD.decode(value).is_ok())
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;

    fn address(text: &str) -> ServerAddress {
        ServerAddress::parse(text).expect("valid address")
    }

    fn url(text: &str) -> String {
        server_json_url(&address(text))
    }

    #[test]
    fn a_bare_host_is_tried_over_https_then_http_then_8080_and_anything_else_as_typed() {
        let tried: Vec<String> = candidates(&address("openshen.net"))
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            tried,
            [
                "https://openshen.net",
                "http://openshen.net",
                "http://openshen.net:8080"
            ],
            "bare host"
        );
        assert_eq!(
            candidates(&address("[::1]"))[0].to_string(),
            "https://[::1]",
            "bare IPv6"
        );

        for typed in [
            "openshen.net:8080",
            "http://openshen.net",
            "https://openshen.net:8443/eu?token=abc",
        ] {
            assert_eq!(candidates(&address(typed)), [address(typed)], "{typed}");
        }
    }

    #[test]
    fn the_probe_fetches_server_json_where_the_patch_does() {
        assert_eq!(
            url("play.example.org:8080"),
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
            url("https://play.example.org?token=abc"),
            "https://play.example.org/server.json?token=abc",
            "query, no path"
        );
        assert_eq!(
            url("[::1]:9090"),
            "http://[::1]:9090/server.json",
            "bare IPv6"
        );
        assert_eq!(
            url("http://[::1]:8081/eu/config.json"),
            "http://[::1]:8081/eu/config.json",
            "path"
        );
    }

    const DISPATCH_KEY: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAs8en1Bl6pMwxHvSvT8T6
Wgn2pOdunJNmRAHKACu9EgtJb6lSIfbB0+6FIBUfvW5KYIPfRnOpgz+Ur75nMGfh
/PQoU0y4mBS1/KVGuTshhnrPka97eHrk3laNDz+v0z2xOcVb+VCyjmwwkRxh42mT
AZSfgDvUIBYCQmmRRHxr+gXDumsjrk/4b9yKSroGIl5SZY8rPqNd6TgoP3OkdWMp
5Zk5Or5FksIZmV97ZzNZiCVkuHwk3baLG5+T+O3IKx0e4SxRFlHik0Q8aqtgmK1T
Dkj1tT8pen/ESEKTmnQCTMLtBWWUxXmkjODyyEiN8WwJNHbMVUCVTYPTALGco0co
fwIDAQAB
-----END PUBLIC KEY-----
";
    const RSA_1024_KEY: &str = "-----BEGIN PUBLIC KEY-----
MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDCiR0Y2U8hmIUoO6/9NoxUwOTu
CSs15Lud3t44euVJ3KIJdXSuYBftcGbEL4XOPOgK98CjP32k+vTP2t6GpG3Be7a7
OkEUN61toJ2PqlpyjucIVGDcm4i/Cwis+Lhq8sP51HThJ2ErBenqtZz3Ui9jxBeK
IFqK613lOhwxLzJyTwIDAQAB
-----END PUBLIC KEY-----
";
    const SDK_KEY: &str =
        "<RSAKeyValue><Exponent>AQAB</Exponent><Modulus>s8en</Modulus></RSAKeyValue>";

    /// `server.json` with `changes` laid over a body the patch takes.
    fn server_json(changes: serde_json::Value) -> Vec<u8> {
        let mut json = serde_json::json!({
            "sdkServer": "https://play.example.org",
            "dispatchServer": "http://[::1]:8080/",
            "dispatchKey": DISPATCH_KEY,
            "sdkKey": SDK_KEY,
        });
        let serde_json::Value::Object(changes) = changes else {
            panic!("changes must be an object");
        };
        json.as_object_mut().expect("an object").extend(changes);

        serde_json::to_vec(&json).expect("serializes")
    }

    fn online(changes: serde_json::Value) -> bool {
        parse_server_json(StatusCode::OK, &server_json(changes)).is_some()
    }

    #[test]
    fn only_a_200_with_a_server_json_the_patch_takes_counts_as_online() {
        let body = server_json(serde_json::json!({}));
        assert!(
            parse_server_json(StatusCode::OK, &body).is_some(),
            "server.json"
        );
        assert!(
            parse_server_json(StatusCode::NOT_FOUND, &body).is_none(),
            "error status"
        );
        assert!(
            parse_server_json(StatusCode::OK, b"<html>It works!</html>").is_none(),
            "web page"
        );

        let mut padded = body;
        padded.resize(MAX_BODY_LEN + 1, b' ');
        assert!(
            parse_server_json(StatusCode::OK, &padded).is_none(),
            "past 64 KiB"
        );
    }

    #[test]
    fn only_a_server_json_the_patch_takes_gives_its_socials() {
        let socials = serde_json::json!({
            "discord": "https://discord.gg/x",
            "youtube": "javascript:alert(1)"
        });
        let read = |body: &[u8]| {
            parse_server_json(StatusCode::OK, body).map(|found| {
                found
                    .into_iter()
                    .map(|social| social.url)
                    .collect::<Vec<_>>()
            })
        };

        assert_eq!(
            read(&server_json(serde_json::json!({ "socials": socials }))),
            Some(vec!["https://discord.gg/x".to_owned()]),
            "taken"
        );
        assert_eq!(
            read(&server_json(serde_json::json!({}))),
            Some(Vec::new()),
            "no socials"
        );
        assert_eq!(
            read(&serde_json::to_vec(&serde_json::json!({ "socials": socials })).expect("json")),
            None,
            "only socials"
        );
        assert_eq!(
            read(&server_json(
                serde_json::json!({ "socials": socials, "dispatchKey": 1 })
            )),
            None,
            "a body the patch refuses"
        );
    }

    #[test]
    fn the_server_origins_must_be_bare_http_or_https_origins() {
        assert!(
            !online(serde_json::json!({ "dispatchServer": null })),
            "missing"
        );
        assert!(
            !online(serde_json::json!({ "sdkServer": 1 })),
            "not a string"
        );
        assert!(
            !online(serde_json::json!({ "sdkServer": "play.example.org" })),
            "no scheme"
        );
        assert!(
            !online(serde_json::json!({ "sdkServer": "ftp://play.example.org" })),
            "scheme"
        );
        assert!(
            !online(serde_json::json!({ "dispatchServer": "https://play.example.org/eu" })),
            "path"
        );
        assert!(
            !online(serde_json::json!({ "dispatchServer": "https://play.example.org/?a=1" })),
            "query"
        );
    }

    #[test]
    fn the_dispatch_key_must_be_an_rsa_2048_public_key_pem() {
        assert!(
            !online(serde_json::json!({ "dispatchKey": 1 })),
            "not a string"
        );
        assert!(
            !online(
                serde_json::json!({ "dispatchKey": DISPATCH_KEY.replace("PUBLIC", "RSA PUBLIC") })
            ),
            "PKCS#1 header"
        );
        assert!(
            !online(
                serde_json::json!({ "dispatchKey": DISPATCH_KEY.replace("fwIDAQAB", "fwIDAQA!") })
            ),
            "not base64"
        );
        assert!(
            !online(serde_json::json!({ "dispatchKey": RSA_1024_KEY })),
            "RSA-1024"
        );
        assert!(
            online(serde_json::json!({ "dispatchKey": DISPATCH_KEY.replace('\n', "\r\n") })),
            "CRLF"
        );
    }

    #[test]
    fn an_sdk_key_may_be_left_out_but_must_be_rsa_key_value_xml_when_given() {
        assert!(online(serde_json::json!({ "sdkKey": null })), "null");
        let mut absent =
            serde_json::from_slice::<serde_json::Value>(&server_json(serde_json::json!({})))
                .expect("parses");
        absent.as_object_mut().expect("an object").remove("sdkKey");
        let absent = serde_json::to_vec(&absent).expect("serializes");
        assert!(
            parse_server_json(StatusCode::OK, &absent).is_some(),
            "absent"
        );

        assert!(!online(serde_json::json!({ "sdkKey": 1 })), "not a string");
        assert!(
            !online(serde_json::json!({ "sdkKey": "AQAB" })),
            "no RSAKeyValue"
        );
        assert!(
            !online(serde_json::json!({ "sdkKey": SDK_KEY.replace("<Modulus>s8en", "<Modulus>") })),
            "empty Modulus"
        );
        assert!(
            !online(serde_json::json!({ "sdkKey": SDK_KEY.replace("AQAB", "AQ!B") })),
            "Exponent not base64"
        );
        assert!(
            !online(
                serde_json::json!({ "sdkKey": SDK_KEY.replace("</Modulus>", "</Modulus>\u{0}") })
            ),
            "NUL byte"
        );
    }

    #[test]
    fn a_redirect_from_https_to_http_is_refused_as_winhttp_does() {
        let https = reqwest::Url::parse("https://play.example.org/server.json").expect("URL");
        let http = reqwest::Url::parse("http://play.example.org/server.json").expect("URL");

        assert!(
            is_downgrade(&http, slice::from_ref(&https)),
            "https to http"
        );
        assert!(
            !is_downgrade(&https, slice::from_ref(&http)),
            "http to https"
        );
        assert!(!is_downgrade(&http, slice::from_ref(&http)), "http to http");
    }
}

//! The community links a server lists under `socials` in its `server.json`.

use std::time::Duration;

use reqwest::Url;
use serde_json::Value;

const FETCH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum SocialsError {
    #[error("request: {0}")]
    Http(#[from] reqwest::Error),
    #[error("server.json: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    YouTube,
    Twitter,
    Discord,
    Reddit,
    Messenger,
    WhatsApp,
    Homepage,
}

impl Network {
    /// In the rail's order.
    pub const ALL: [Self; 7] = [
        Self::YouTube,
        Self::Twitter,
        Self::Discord,
        Self::Reddit,
        Self::Messenger,
        Self::WhatsApp,
        Self::Homepage,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::YouTube => "youtube",
            Self::Twitter => "twitter",
            Self::Discord => "discord",
            Self::Reddit => "reddit",
            Self::Messenger => "messenger",
            Self::WhatsApp => "whatsapp",
            Self::Homepage => "homepage",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSocial {
    pub network: Network,
    pub url: String,
}

/// Reads `socials` from a `server.json` body, keeping only http and https links.
///
/// Each link comes back as `Url` writes it, so `https://x.org` reads `https://x.org/`.
pub fn parse(body: &str) -> Result<Vec<ServerSocial>, serde_json::Error> {
    let json: Value = serde_json::from_str(body)?;
    let Some(socials) = json.get("socials").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };

    let mut found = Vec::new();
    for network in Network::ALL {
        let url = socials
            .get(network.key())
            .and_then(Value::as_str)
            .and_then(web_link);
        if let Some(url) = url {
            found.push(ServerSocial { network, url });
        }
    }

    Ok(found)
}

/// Fetches `server.json` at `url` and reads its socials.
pub async fn fetch(url: &str) -> Result<Vec<ServerSocial>, SocialsError> {
    // No proxy, like the patch; openshen.net picks the `server.json` by this user agent.
    let client = reqwest::Client::builder()
        .no_proxy()
        .user_agent(concat!("ys-compass/", env!("CARGO_PKG_VERSION")))
        .timeout(FETCH_TIMEOUT)
        .build()?;
    let body = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;

    Ok(parse(&body)?)
}

/// `text` as `Url` writes it, when it's an http or https link with a host.
fn web_link(text: &str) -> Option<String> {
    if !text.starts_with("http://") && !text.starts_with("https://") {
        return None;
    }

    let url = Url::parse(text).ok()?;
    url.host_str()
        .is_some_and(|host| !host.is_empty())
        .then(|| url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn networks(body: &str) -> Vec<(Network, String)> {
        parse(body)
            .expect("valid json")
            .into_iter()
            .map(|social| (social.network, social.url))
            .collect()
    }

    #[test]
    fn every_known_network_is_read_in_the_rail_order() {
        let body = r#"{"sdkServer":"http://x","socials":{
            "homepage":"https://play.example.org/",
            "whatsapp":"https://wa.me/1",
            "messenger":"https://m.me/x",
            "reddit":"https://reddit.com/r/x",
            "discord":"https://discord.gg/x",
            "twitter":"https://x.com/x",
            "youtube":"http://youtube.com/@x"}}"#;
        let read: Vec<Network> = networks(body)
            .into_iter()
            .map(|(network, _)| network)
            .collect();
        assert_eq!(read, Network::ALL);
        assert_eq!(
            networks(body)[0],
            (Network::YouTube, "http://youtube.com/@x".to_owned())
        );
    }

    #[test]
    fn a_server_json_without_socials_has_none() {
        assert_eq!(networks(r#"{"sdkServer":"http://x"}"#), []);
        assert_eq!(networks(r#"{"socials":null}"#), []);
        assert_eq!(networks(r#"{"socials":["https://discord.gg/x"]}"#), []);
        assert_eq!(networks(r#"{"socials":{}}"#), []);
    }

    #[test]
    fn a_value_that_isnt_a_string_is_dropped() {
        let body = r#"{"socials":{"youtube":1,"twitter":{"url":"https://x.com"},
            "reddit":["https://reddit.com"],"messenger":null,"whatsapp":true,
            "discord":"https://discord.gg/x"}}"#;
        assert_eq!(
            networks(body),
            [(Network::Discord, "https://discord.gg/x".to_owned())]
        );
    }

    #[test]
    fn only_http_and_https_links_with_a_host_are_kept() {
        let body = r#"{"socials":{"youtube":"javascript:alert(1)",
            "twitter":"file:///etc/passwd","discord":"discord://invite/x",
            "reddit":"reddit.com/r/x","messenger":"https://","whatsapp":"",
            "homepage":" https://play.example.org"}}"#;
        assert_eq!(networks(body), []);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let body = r#"{"socials":{"tiktok":"https://tiktok.com/@x",
            "YouTube":"https://youtube.com/@x","homepage":"https://play.example.org"}}"#;
        assert_eq!(
            networks(body),
            [(Network::Homepage, "https://play.example.org/".to_owned())]
        );
    }

    #[test]
    fn a_body_that_isnt_json_is_an_error() {
        assert!(parse("<html>Not Found</html>").is_err());
    }
}

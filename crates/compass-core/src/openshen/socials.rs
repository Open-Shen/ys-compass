//! The community links a server lists under `socials` in its `server.json`.

use reqwest::Url;
use serde_json::Value;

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

/// Reads the `socials` value of a `server.json`, keeping only web links.
///
/// Each link comes back as `Url` writes it, so `https://x.org` reads `https://x.org/`.
pub fn parse(socials: &Value) -> Vec<ServerSocial> {
    let Some(socials) = socials.as_object() else {
        return Vec::new();
    };

    Network::ALL
        .into_iter()
        .filter_map(|network| {
            let url = socials.get(network.key())?.as_str().and_then(web_link)?;
            Some(ServerSocial { network, url })
        })
        .collect()
}

/// `text` as `Url` writes it, when it's an http or https link with a host and no user info.
pub fn web_link(text: &str) -> Option<String> {
    if !text.starts_with("http://") && !text.starts_with("https://") {
        return None;
    }

    let url = Url::parse(text).ok()?;
    let host = url.host_str().is_some_and(|host| !host.is_empty());
    let user_info = !url.username().is_empty() || url.password().is_some();

    (host && !user_info).then(|| url.into())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn networks(socials: &Value) -> Vec<(Network, String)> {
        parse(socials)
            .into_iter()
            .map(|social| (social.network, social.url))
            .collect()
    }

    #[test]
    fn every_known_network_is_read_in_the_rail_order() {
        let socials = json!({
            "homepage": "https://play.example.org/",
            "whatsapp": "https://wa.me/1",
            "messenger": "https://m.me/x",
            "reddit": "https://reddit.com/r/x",
            "discord": "https://discord.gg/x",
            "twitter": "https://x.com/x",
            "youtube": "http://youtube.com/@x"
        });
        let read: Vec<Network> = networks(&socials)
            .into_iter()
            .map(|(network, _)| network)
            .collect();
        assert_eq!(read, Network::ALL);
        assert_eq!(
            networks(&socials)[0],
            (Network::YouTube, "http://youtube.com/@x".to_owned())
        );
    }

    #[test]
    fn a_server_json_without_socials_has_none() {
        assert_eq!(networks(&Value::Null), [], "missing");
        assert_eq!(networks(&json!(["https://discord.gg/x"])), [], "a list");
        assert_eq!(networks(&json!("https://discord.gg/x")), [], "a string");
        assert_eq!(networks(&json!({})), [], "empty");
    }

    #[test]
    fn a_value_that_isnt_a_string_is_dropped() {
        let socials = json!({
            "youtube": 1,
            "twitter": { "url": "https://x.com" },
            "reddit": ["https://reddit.com"],
            "messenger": null,
            "whatsapp": true,
            "discord": "https://discord.gg/x"
        });
        assert_eq!(
            networks(&socials),
            [(Network::Discord, "https://discord.gg/x".to_owned())]
        );
    }

    #[test]
    fn only_http_and_https_links_with_a_host_are_kept() {
        let socials = json!({
            "youtube": "javascript:alert(1)",
            "twitter": "file:///etc/passwd",
            "discord": "discord://invite/x",
            "reddit": "reddit.com/r/x",
            "messenger": "https://",
            "whatsapp": "",
            "homepage": " https://play.example.org"
        });
        assert_eq!(networks(&socials), []);
    }

    #[test]
    fn a_link_with_a_user_name_or_password_is_dropped() {
        assert_eq!(web_link("https://discord.gg@evil.example/x"), None, "user");
        assert_eq!(web_link("https://a:b@evil.example/x"), None, "password");
        assert_eq!(web_link("https://:b@evil.example/x"), None, "password only");
        assert_eq!(
            web_link("https://discord.gg/x@y"),
            Some("https://discord.gg/x@y".to_owned()),
            "@ in the path"
        );
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let socials = json!({
            "tiktok": "https://tiktok.com/@x",
            "YouTube": "https://youtube.com/@x",
            "homepage": "https://play.example.org"
        });
        assert_eq!(
            networks(&socials),
            [(Network::Homepage, "https://play.example.org/".to_owned())]
        );
    }
}

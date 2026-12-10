use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize, Serializer};

/// A game version such as `7.2.0`, ordered by number so `7.10.0` comes after `7.2.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

#[derive(Debug, thiserror::Error)]
#[error("{0:?} isn't a version like 7.2.0")]
pub struct BadVersion(pub String);

impl FromStr for Version {
    type Err = BadVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadVersion(text.to_owned());

        // `u32` parsing takes a leading '+', which no tag has.
        if text.contains('+') {
            return Err(bad());
        }

        let mut parts = text.trim().split('.').map(str::parse::<u32>);
        let (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad());
        };

        Ok(Self { major, minor, patch })
    }
}

impl TryFrom<String> for Version {
    type Error = BadVersion;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        text.parse().expect("test versions are well formed")
    }

    #[test]
    fn minor_versions_order_by_number_not_by_text() {
        assert!(
            version("7.10.0") > version("7.2.0"),
            "7.10 is newer than 7.2"
        );
        assert!(version("8.0.0") > version("7.10.5"), "major wins");
    }

    #[test]
    fn a_version_round_trips_through_its_text() {
        assert_eq!(version("7.2.0").to_string(), "7.2.0", "display");
    }

    #[test]
    fn a_version_round_trips_through_serde_as_its_dotted_text() {
        let json = serde_json::json!("7.10.2");
        assert_eq!(
            serde_json::to_value(version("7.10.2")).ok(),
            Some(json.clone())
        );
        assert_eq!(serde_json::from_value(json).ok(), Some(version("7.10.2")));
    }

    #[test]
    fn malformed_versions_are_refused() {
        for text in ["7.2", "7.2.0.1", "7.x.0", "", "+7.2.0", "7.+2.0"] {
            assert!(
                text.parse::<Version>().is_err(),
                "{text:?} should be refused"
            );
        }
    }
}

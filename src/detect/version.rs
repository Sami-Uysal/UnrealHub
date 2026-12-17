use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{cmp::Ordering, fmt};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = match text.get(..2) {
            Some(prefix) if prefix.eq_ignore_ascii_case("ue") => {
                text[2..].trim_start_matches(|c: char| c == '_' || c.is_whitespace())
            }
            _ => text,
        };
        let mut parts = text.splitn(3, '.');
        let major = parts.next()?.parse().ok()?;
        let minor = leading_number(parts.next()?)?;
        let patch = parts.next().and_then(leading_number).unwrap_or(0);
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("not a version"))
    }
}

fn leading_number(text: &str) -> Option<u32> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

pub fn compare_versions(left: &str, right: &str) -> Ordering {
    match (Version::parse(left), Version::parse(right)) {
        (None, None) => left.to_lowercase().cmp(&right.to_lowercase()),
        (a, b) => a.cmp(&b),
    }
}

pub fn version_group(version: &str) -> Option<String> {
    Version::parse(version).map(|version| format!("{}.{}", version.major, version.minor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_numerically_and_groups_patches() {
        let mut versions = ["5.9.2", "4.27.2", "5.10.0", "5.7.3", "Unknown", "5.7.12"];
        versions.sort_by(|a, b| compare_versions(b, a));
        assert_eq!(
            versions,
            ["5.10.0", "5.9.2", "5.7.12", "5.7.3", "4.27.2", "Unknown"]
        );
        assert_eq!(compare_versions("5.7", "5.7.0"), Ordering::Equal);
        assert_eq!(version_group("5.7").as_deref(), Some("5.7"));
        assert_eq!(version_group("5.7.1").as_deref(), Some("5.7"));
        assert_eq!(version_group("UE_5.10.2").as_deref(), Some("5.10"));
        assert_eq!(version_group("{unregistered-guid}"), None);
        assert_eq!(version_group("Unknown"), None);
        assert_eq!(version_group("ığ"), None);
    }
}

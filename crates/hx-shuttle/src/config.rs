//! The `[shuttle]` section of the config file.

use std::net::IpAddr;
use std::time::Duration;

use hx_shuttle_root::policy::{PolicyError, check_private};
use ipnet::Ipv4Net;
use serde::{Deserialize, Deserializer, de};

/// How long the server may be silent when nothing says otherwise.
pub const DEFAULT_DEAD_AFTER: Duration = Duration::from_secs(15);

/// Whatever weakens the lock is a flag only, and not in here.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ShuttleConfig {
    /// The server to use when the command names none.
    pub host: Option<String>,
    /// Keep connected private networks reachable.
    pub lan: bool,
    /// Private networks to keep reachable.
    #[serde(deserialize_with = "deserialize_networks")]
    pub exclude: Vec<Ipv4Net>,
    /// The resolver that the server asks.
    pub dns: Option<IpAddr>,
    /// How long the server may be silent.
    #[serde(deserialize_with = "deserialize_dead_after")]
    pub dead_after: Option<Duration>,
}

/// Why a text is no network for `--exclude`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseNetworkError {
    /// It is not an address with a prefix length.
    #[error("\"{0}\" is not a network like 192.168.1.0/24")]
    Form(String),
    /// The network may not be opened.
    #[error(transparent)]
    Policy(#[from] PolicyError),
}

/// Why a text is no time for `--dead-after`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseDeadAfterError {
    /// It is not a number of seconds or minutes.
    #[error("\"{0}\" is not a time like 15s or 2m")]
    Form(String),
    /// The watchdog cannot keep this time.
    #[error("the time must be between 3s and 60m")]
    Range,
}

/// A private network, for `--exclude`.
///
/// # Errors
///
/// Fails when `text` is no network, or one with public addresses.
pub fn parse_network(text: &str) -> Result<Ipv4Net, ParseNetworkError> {
    let net: Ipv4Net = text
        .parse()
        .map_err(|_| ParseNetworkError::Form(text.to_string()))?;
    check_private(net)?;
    Ok(net.trunc())
}

/// A number of seconds or minutes: `15s`, `2m`.
///
/// # Errors
///
/// Fails when `text` has another form, or names less than 3 seconds or more
/// than an hour.
pub fn parse_dead_after(text: &str) -> Result<Duration, ParseDeadAfterError> {
    let seconds = [('s', 1), ('m', 60)]
        .into_iter()
        .find_map(|(unit, factor)| Some((text.strip_suffix(unit)?, factor)))
        .and_then(|(number, factor)| number.parse::<u64>().ok()?.checked_mul(factor))
        .ok_or_else(|| ParseDeadAfterError::Form(text.to_string()))?;
    // Pings go out every second: docs/adrs/ADR-0010-shuttle-server-helper-and-transport.md
    if !(3..=3600).contains(&seconds) {
        return Err(ParseDeadAfterError::Range);
    }
    Ok(Duration::from_secs(seconds))
}

fn deserialize_networks<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Ipv4Net>, D::Error> {
    let texts = Vec::<String>::deserialize(deserializer)?;
    let nets = texts.iter().map(|text| parse_network(text));
    nets.collect::<Result<_, _>>().map_err(de::Error::custom)
}

fn deserialize_dead_after<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Duration>, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_dead_after(&text).map(Some).map_err(de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_a_number_of_seconds_or_minutes() {
        assert_eq!(parse_dead_after("15s"), Ok(Duration::from_secs(15)));
        assert_eq!(parse_dead_after("2m"), Ok(Duration::from_secs(120)));
        for text in ["", "s", "15", "15h", "2s", "61m", "-5s", "1.5m", "ы"] {
            assert!(parse_dead_after(text).is_err(), "{text}");
        }
    }

    #[test]
    fn networks_must_be_private() {
        assert_eq!(
            parse_network("192.168.1.9/24"),
            Ok("192.168.1.0/24".parse().unwrap())
        );
        for text in ["8.8.8.0/24", "192.168.1.1", "fd00::/8", "x"] {
            assert!(parse_network(text).is_err(), "{text}");
        }
    }

    #[test]
    fn the_section_is_checked_while_it_is_read() {
        let config: ShuttleConfig = serde_json::from_value(serde_json::json!({
            "host": "me@vps", "exclude": ["10.0.0.0/8"], "dead_after": "30s", "dns": "9.9.9.9"
        }))
        .unwrap();
        assert_eq!(config.host.as_deref(), Some("me@vps"));
        assert_eq!(config.dead_after, Some(Duration::from_secs(30)));
        assert!(!config.lan);
        for bad in [
            serde_json::json!({"restore": true}),
            serde_json::json!({"exclude": ["8.8.8.0/24"]}),
            serde_json::json!({"dead_after": "1s"}),
        ] {
            assert!(serde_json::from_value::<ShuttleConfig>(bad).is_err());
        }
    }
}

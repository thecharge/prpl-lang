//! The package's optional NTP client. No endpoint is selected implicitly.
use prpl_diag::manifest::{NTP_DEADLINE, NTP_HOST, NTP_PORT, NTP_RETRIES};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// A single validated endpoint. The deadline covers name resolution and all retries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Settings")]
pub struct Endpoint {
    host: String,
    port: u16,
    deadline_ms: u16,
    retries: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    host: String,
    port: Option<i64>,
    deadline_ms: Option<i64>,
    retries: Option<i64>,
}

fn valid_host(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && name.split('.').any(|label| {
            !label.bytes().all(|b| b.is_ascii_digit())
                && !label
                    .to_ascii_lowercase()
                    .strip_prefix("0x")
                    .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
        })
}

impl TryFrom<Settings> for Endpoint {
    type Error = &'static str;
    fn try_from(raw: Settings) -> Result<Self, Self::Error> {
        if !valid_host(&raw.host) {
            return Err(NTP_HOST);
        }
        let port = u16::try_from(raw.port.unwrap_or(123)).map_err(|_| NTP_PORT)?;
        if port == 0 {
            return Err(NTP_PORT);
        }
        let deadline_ms =
            u16::try_from(raw.deadline_ms.unwrap_or(1000)).map_err(|_| NTP_DEADLINE)?;
        if !(1..=10_000).contains(&deadline_ms) {
            return Err(NTP_DEADLINE);
        }
        let retries = u8::try_from(raw.retries.unwrap_or(0)).map_err(|_| NTP_RETRIES)?;
        if retries > 3 {
            return Err(NTP_RETRIES);
        }
        Ok(Self {
            host: raw.host,
            port,
            deadline_ms,
            retries,
        })
    }
}

impl Endpoint {
    /// Approved host or IP address, without brackets or a port.
    pub fn host(&self) -> &str {
        &self.host
    }
    /// UDP destination port.
    pub const fn port(&self) -> u16 {
        self.port
    }
    /// Total budget in milliseconds.
    pub const fn deadline_ms(&self) -> u16 {
        self.deadline_ms
    }
    /// Additional sends beyond the first request.
    pub const fn retries(&self) -> u8 {
        self.retries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    #[test]
    fn omitted_endpoint_and_server_defaults() {
        assert_eq!(toml::from_str::<Manifest>("").unwrap().ntp, None);
        for host in [
            "time.example.org",
            "localhost",
            "::1",
            "127.0.0.1",
            "time.example.org.",
        ] {
            let config: Manifest = toml::from_str(&format!("[ntp]\nhost='{host}'")).unwrap();
            let e = config.ntp.as_ref().unwrap();
            assert_eq!(
                (e.host(), e.port(), e.deadline_ms(), e.retries()),
                (host, 123, 1000, 0)
            );
            assert_eq!(
                toml::from_str::<Manifest>(&toml::to_string(&config).unwrap()).unwrap(),
                config
            );
        }
    }

    #[test]
    fn reject_invalid_settings_then_accept_limits() {
        for value in [
            "",
            "a..b",
            "127.1",
            "012.0.0.1",
            "0x7f000001",
            " ::1",
            "bad:123",
            "https://example.org",
            "-abc",
            "bad_",
        ] {
            let error = toml::from_str::<Endpoint>(&format!("host='{value}'")).unwrap_err();
            assert!(error.to_string().contains(NTP_HOST));
        }
        let parse = |extra: &str| toml::from_str::<Endpoint>(&format!("host='::1'\n{extra}"));
        for (field, bad, max) in [
            ("port", 0, 65535),
            ("deadline_ms", 0, 10000),
            ("retries", -1, 3),
        ] {
            for number in [bad, max + 1] {
                assert!(parse(&format!("{field}={number}")).is_err());
            }
            assert!(parse(&format!("{field}={max}")).is_ok());
        }
        assert!(parse("retry=2").is_err());
    }
}

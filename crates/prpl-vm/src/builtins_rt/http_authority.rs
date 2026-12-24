//! Validate a single origin-form Host without DNS or percent decoding.
use std::net::Ipv6Addr;

fn host_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~!$&'()*+;=".contains(&b)
}

fn name(s: &str) -> bool {
    let mut bytes = s.bytes();
    !s.is_empty()
        && loop {
            match bytes.next() {
                None => break true,
                Some(b'%') => {
                    if !(0..2).all(|_| bytes.next().is_some_and(|b| b.is_ascii_hexdigit())) {
                        break false;
                    }
                }
                Some(b) if host_byte(b) => {}
                _ => break false,
            }
        }
}

fn literal(s: &str) -> bool {
    if let Some(version) = s.strip_prefix(['v', 'V']) {
        return version.split_once('.').is_some_and(|(v, address)| {
            !v.is_empty()
                && v.bytes().all(|b| b.is_ascii_hexdigit())
                && !address.is_empty()
                && address.bytes().all(|b| b == b':' || host_byte(b))
        });
    }
    s.parse::<Ipv6Addr>().is_ok()
}

pub(super) fn valid(value: &str) -> bool {
    let port = if let Some(bracketed) = value.strip_prefix('[') {
        let Some((ip, suffix)) = bracketed.split_once(']') else {
            return false;
        };
        if !literal(ip) {
            return false;
        }
        if suffix.is_empty() {
            return true;
        }
        let Some(port) = suffix.strip_prefix(':') else {
            return false;
        };
        port
    } else {
        let (host, port) = value.split_once(':').unwrap_or((value, ""));
        if !name(host) {
            return false;
        }
        port
    };
    port.bytes().all(|b| b.is_ascii_digit())
}

//! Credential detection for PRPL source text and decoded string literals.
use prpl_constants::security::{
    CREDENTIAL_PREFIXES, PEM_BEGIN, PEM_DELIMITER, PEM_PRIVATE_KEY, SERVICE_KEY,
};

/// Check source text for a provider prefix, a private key header, or a service key.
pub fn source_has_secret(text: &str) -> bool {
    CREDENTIAL_PREFIXES
        .iter()
        .any(|prefix| text.contains(prefix))
        || text.split(PEM_BEGIN).skip(1).any(private_key_header)
        || service_key(text)
}

fn private_key_header(tail: &str) -> bool {
    let Some((label, _)) = tail.split_once(PEM_DELIMITER) else {
        return false;
    };
    let Some(prefix) = label.strip_suffix(PEM_PRIVATE_KEY) else {
        return false;
    };
    prefix.is_empty()
        || (prefix.ends_with(' ')
            && prefix
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' '))
}

fn service_key(text: &str) -> bool {
    let (marker, minimum) = SERVICE_KEY;
    text.match_indices(marker).any(|(start, _)| {
        let bytes = text.as_bytes();
        let boundary = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let body = &bytes[start + marker.len()..];
        boundary
            && body.get(..minimum).is_some_and(|prefix| {
                prefix
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
            })
    })
}

#[cfg(test)]
mod tests {
    use super::source_has_secret;

    #[test]
    fn headers_and_service_keys_keep_their_boundaries() {
        for label in [
            "PRIVATE KEY",
            "RSA PRIVATE KEY",
            "OPENSSH PRIVATE KEY",
            "ENCRYPTED PRIVATE KEY",
        ] {
            assert!(source_has_secret(&format!("-----BEGIN {label}-----")));
        }
        for label in [
            "CERTIFICATE",
            "PUBLIC KEY",
            "text PRIVATE KEY",
            "XPRIVATE KEY",
        ] {
            assert!(!source_has_secret(&format!("-----BEGIN {label}-----")));
        }
        let body = "a".repeat(20);
        assert!(source_has_secret(&format!("sk-{body}")));
        assert!(source_has_secret(&format!("prefix: sk-{body}")));
        assert!(source_has_secret(&format!("prefix: sk-{}_", &body[1..])));
        assert!(!source_has_secret(&format!("prefix: sk-{}!", &body[1..])));
        assert!(!source_has_secret(&format!("xs{}-{body}", "k")));
        assert!(!source_has_secret(&format!("sk-{}", &body[1..])));
    }
}

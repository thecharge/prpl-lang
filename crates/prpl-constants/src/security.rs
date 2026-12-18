//! Source credential markers shared by the compiler and security commands.

/// Provider-specific credential prefixes checked by the source audit.
pub const CREDENTIAL_PREFIXES: &[&str] = &[
    "AKIA",
    "ASIA",
    "sk_live_",
    "sk_test_",
    "ghp_",
    "gho_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "AIza",
];
/// Prefix and minimum body size for generic service keys.
pub const SERVICE_KEY: (&str, usize) = ("sk-", 20);
/// Opening delimiter and private key label for PEM records.
pub const PEM_BEGIN: &str = "-----BEGIN ";
/// PEM boundaries end with five dashes.
pub const PEM_DELIMITER: &str = "-----";
/// Private key labels can include an algorithm or encoding prefix.
pub const PEM_PRIVATE_KEY: &str = "PRIVATE KEY";

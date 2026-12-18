//! Diagnostics for resolution settings.

use crate::Diagnostic;

/// Exact freeze.
pub fn exact_freeze(source: &str, name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E053,
        source,
        1,
        format!("freeze on '{name}' requires an exact version"),
        "Inline freeze needs an explicit SemVer version.",
        "Add version = \"X.Y.Z\" alongside freeze = true.",
    )
}

/// Missing reason.
pub fn missing_reason(source: &str, package: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E053,
        source,
        1,
        format!("freeze on '{package}' is missing a reason"),
        "Every package freeze requires a plain-English audit reason.",
        "Add reason = \"...\" under 20 words explaining why it is frozen.",
    )
}

/// Reason length.
pub fn reason_length(source: &str, package: &str, words: usize) -> Diagnostic {
    Diagnostic::error(
        crate::code::E053,
        source,
        1,
        format!("freeze reason for '{package}' has {words} words"),
        "Freeze reasons must obey the 20-word plain-English limit.",
        "Shorten the freeze reason to 20 words or fewer.",
    )
}

/// Invalid freeze.
pub fn invalid_freeze(source: &str, version: &dyn std::fmt::Display, package: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E053,
        source,
        1,
        format!("invalid freeze version '{version}' for '{package}'"),
        "Frozen version must be a valid SemVer 2.0.0 string.",
        "Write an exact SemVer version like \"1.4.2\".",
    )
}

/// Conflicting freezes.
pub fn conflicting_freezes(
    source: &str,
    identity: &str,
    previous: &dyn std::fmt::Display,
    version: &dyn std::fmt::Display,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E053,
        source,
        1,
        format!("conflicting freeze versions for '{identity}': {previous} vs {version}"),
        "One package identity cannot be frozen to two different versions.",
        "Align workspace and package freeze versions.",
    )
}

/// Incompatible requirement.
pub fn incompatible_requirement(
    source: &str,
    requester: &str,
    dep_name: &str,
    req_ver: &dyn std::fmt::Display,
    id: &str,
    frozen: &dyn std::fmt::Display,
    reason: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E053,
        source,
        1,
        format!(
            "'{requester}' requires {dep_name} {req_ver}, conflicting with freeze on {id} at {frozen}"
        ),
        format!("Freeze reason: {reason}"),
        "Unfreeze the package or lower the conflicting dependency requirement.",
    )
}

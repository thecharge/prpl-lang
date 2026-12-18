//! Diagnostics for contracts settings.

use crate::Diagnostic;

/// Empty backends.
pub fn empty_backends(source: &str, pkg_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("package '{pkg_name}' has empty memory.supported"),
        "A package must list at least one supported memory backend.",
        "Set memory.supported to [\"tree\", \"slab\", \"auto\"].",
    )
}

/// Unknown backend.
pub fn unknown_backend(source: &str, b: &str, pkg_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("unknown memory backend '{b}' in '{pkg_name}'"),
        "Valid memory backends are tree, slab, auto, and fixed_slab.",
        "Use a valid backend name in memory.supported.",
    )
}

/// Unknown preference.
pub fn unknown_preference(source: &str, pref: &str, pkg_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("unknown preferred backend '{pref}' in '{pkg_name}'"),
        "Valid memory backends are tree, slab, auto, and fixed_slab.",
        "Set memory.preferred to a supported backend name.",
    )
}

/// Unsupported preference.
pub fn unsupported_preference(source: &str, pref: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("preferred backend '{pref}' is not in supported"),
        "The preferred backend must appear in memory.supported.",
        format!("Add \"{pref}\" to memory.supported."),
    )
}

/// Spill policy.
pub fn spill_policy(source: &str, policy: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("invalid spill_policy '{policy}'"),
        "Spill policy must be allow, forbid, or pin_only.",
        "Set memory.spill_policy to allow, forbid, or pin_only.",
    )
}

/// Pointer width.
pub fn pointer_width(source: &str, bad: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("invalid pointer_bits '{bad}'"),
        "Pointer width must be 32, 64, or \"any\".",
        "Set memory.pointer_bits to 32, 64, or \"any\".",
    )
}

/// Isolation.
pub fn isolation(source: &str, isolation: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("invalid memory isolation '{isolation}'"),
        "Isolation must be shared_owner_table or isolated_arena.",
        "Set memory.isolation to shared_owner_table or isolated_arena.",
    )
}

/// Unavailable backend.
pub fn unavailable_backend(source: &str, assigned: &str, pkg_name: &str, list: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("backend '{assigned}' is not supported by '{pkg_name}'"),
        format!("Package '{pkg_name}' only supports: {list}."),
        format!("Assign a supported backend to '{pkg_name}' in cluster.toml."),
    )
}

/// Disk spill.
pub fn disk_spill(source: &str, pkg_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("package '{pkg_name}' forbids disk spill"),
        "Package memory contract sets spill_policy = \"forbid\", which cannot be overridden by spill = \"disk\".",
        "Set memory.spill = \"none\" in cluster.toml or isolate this package in a non-spilling stage.",
    )
}

/// Zero storage.
pub fn zero_storage(source: &str, pkg_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("package '{pkg_name}' is not zero_storage_safe"),
        "Application runs with spill = none without wrapping this package in mem.limit.",
        "Wrap calls to this package inside mem.limit or switch spill mode.",
    )
}

/// Required pointer width.
pub fn required_pointer_width(source: &str, pkg_name: &str, req_bits: u8, bits: u8) -> Diagnostic {
    Diagnostic::error(
        crate::code::E049,
        source,
        1,
        format!("package '{pkg_name}' requires {req_bits}-bit pointers"),
        format!("Application build uses {bits}-bit pointers."),
        format!("Set pointer_bits = {req_bits} in cluster.toml or build flags."),
    )
}

/// Filesystem.
pub fn filesystem(source: &str, requested: &str, pkg_name: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        source,
        1,
        format!("invalid fs capability '{requested}' in '{pkg_name}'"),
        "Filesystem capability must be none, read, or write.",
        "Set capabilities.fs to none, read, or write.",
    )
}

/// Insufficient filesystem.
pub fn insufficient_filesystem(
    source: &str,
    pkg_name: &str,
    requested: &str,
    granted: &str,
) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        source,
        1,
        format!("package '{pkg_name}' requires fs='{requested}' but only '{granted}' granted"),
        "A dependency cannot exceed its attenuated capability grant.",
        "Grant the capability in [dependencies] or restrict the dependency.",
    )
}

/// Denied capability.
pub fn denied_capability(source: &str, pkg_name: &str, cap: &str) -> Diagnostic {
    Diagnostic::error(
        crate::code::E015,
        source,
        1,
        format!("package '{pkg_name}' uses undeclared capability '{cap}'"),
        "The importer attenuated or denied this capability.",
        format!("Enable {cap} = true in [dependencies] for '{pkg_name}'."),
    )
}

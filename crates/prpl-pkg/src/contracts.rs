//! Package `[memory]` contract validation (`E049`, `W002`) and capability
//! attenuation checks (`E015`, `S-PKG-26..29`).

use crate::manifest::{Capabilities, MemoryContract};
use prpl_diag::Diagnostic;
use std::collections::BTreeMap;

/// Valid memory backend identifiers supported by PRPL.
pub const VALID_BACKENDS: &[&str] = &["tree", "slab", "auto", "fixed_slab"];

/// Application-wide memory settings derived from `cluster.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMemoryConfig {
    /// Global memory backend (`"tree"`, `"slab"`, `"auto"`, `"fixed_slab"`).
    pub backend: String,
    /// Spill mode (`"disk"` or `"none"`).
    pub spill: String,
    /// Target pointer width (`32` or `64`).
    pub pointer_bits: u8,
    /// Per-package backend overrides from `[memory.packages]`.
    pub package_overrides: BTreeMap<String, String>,
    /// Packages whose calls are explicitly enclosed in `mem.limit` by the app.
    pub mem_limit_wrapped: Vec<String>,
}

impl Default for AppMemoryConfig {
    fn default() -> Self {
        Self {
            backend: "auto".to_owned(),
            spill: "disk".to_owned(),
            pointer_bits: 32,
            package_overrides: BTreeMap::new(),
            mem_limit_wrapped: Vec::new(),
        }
    }
}

/// Validate a package's own `[memory]` contract syntax (`E049`).
pub fn validate_memory_contract(
    contract: &MemoryContract,
    pkg_name: &str,
    file: &str,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if contract.supported.is_empty() {
        diags.push(e049(
            file,
            format!("package '{pkg_name}' has empty memory.supported"),
            "A package must list at least one supported memory backend.",
            "Set memory.supported to [\"tree\", \"slab\", \"auto\"].",
        ));
    }
    for b in &contract.supported {
        if !VALID_BACKENDS.contains(&b.as_str()) {
            diags.push(e049(
                file,
                format!("unknown memory backend '{b}' in '{pkg_name}'"),
                "Valid memory backends are tree, slab, auto, and fixed_slab.",
                "Use a valid backend name in memory.supported.",
            ));
        }
    }
    if let Some(pref) = &contract.preferred {
        if !VALID_BACKENDS.contains(&pref.as_str()) {
            diags.push(e049(
                file,
                format!("unknown preferred backend '{pref}' in '{pkg_name}'"),
                "Valid memory backends are tree, slab, auto, and fixed_slab.",
                "Set memory.preferred to a supported backend name.",
            ));
        } else if !contract.supported.iter().any(|s| s == pref) {
            diags.push(e049(
                file,
                format!("preferred backend '{pref}' is not in supported"),
                "The preferred backend must appear in memory.supported.",
                format!("Add \"{pref}\" to memory.supported."),
            ));
        }
    }
    if !matches!(
        contract.spill_policy.as_str(),
        "allow" | "forbid" | "pin_only"
    ) {
        diags.push(e049(
            file,
            format!("invalid spill_policy '{}'", contract.spill_policy),
            "Spill policy must be allow, forbid, or pin_only.",
            "Set memory.spill_policy to allow, forbid, or pin_only.",
        ));
    }
    if let Err(bad) = contract.pointer_bits.normalized() {
        diags.push(e049(
            file,
            format!("invalid pointer_bits '{bad}'"),
            "Pointer width must be 32, 64, or \"any\".",
            "Set memory.pointer_bits to 32, 64, or \"any\".",
        ));
    }
    if !matches!(
        contract.isolation.as_str(),
        "shared_owner_table" | "isolated_arena"
    ) {
        diags.push(e049(
            file,
            format!("invalid memory isolation '{}'", contract.isolation),
            "Isolation must be shared_owner_table or isolated_arena.",
            "Set memory.isolation to shared_owner_table or isolated_arena.",
        ));
    }
    diags
}

/// Resolve a package's `[memory]` contract against the app's `cluster.toml` (`E049`, `W002`).
pub fn check_memory_compatibility(
    pkg_name: &str,
    contract: &MemoryContract,
    app: &AppMemoryConfig,
    file: &str,
) -> Vec<Diagnostic> {
    let mut diags = validate_memory_contract(contract, pkg_name, file);
    let assigned = app.package_overrides.get(pkg_name).unwrap_or(&app.backend);

    if !contract.supported.iter().any(|b| b == assigned) {
        let list = contract.supported.join(", ");
        diags.push(e049(
            file,
            format!("backend '{assigned}' is not supported by '{pkg_name}'"),
            format!("Package '{pkg_name}' only supports: {list}."),
            format!("Assign a supported backend to '{pkg_name}' in cluster.toml."),
        ));
    } else if let Some(pref) = &contract.preferred
        && pref != assigned
    {
        diags.push(Diagnostic::warning(
            "W002",
            file,
            1,
            format!("package '{pkg_name}' prefers '{pref}' but uses '{assigned}'"),
            "Application cluster.toml overrides the package preferred memory backend.",
            format!("Set [memory.packages] {pkg_name} = \"{pref}\" or ignore if intended."),
        ));
    }

    if contract.spill_policy == "forbid" && app.spill == "disk" {
        diags.push(e049(
            file,
            format!("package '{pkg_name}' forbids disk spill"),
            "Package memory contract sets spill_policy = \"forbid\", which cannot be overridden by spill = \"disk\".",
            "Set memory.spill = \"none\" in cluster.toml or isolate this package in a non-spilling stage.",
        ));
    }

    if app.spill == "none"
        && !contract.zero_storage_safe
        && !app.mem_limit_wrapped.iter().any(|p| p == pkg_name)
    {
        diags.push(e049(
            file,
            format!("package '{pkg_name}' is not zero_storage_safe"),
            "Application runs with spill = none without wrapping this package in mem.limit.",
            "Wrap calls to this package inside mem.limit or switch spill mode.",
        ));
    }

    if let Ok(Some(req_bits)) = contract.pointer_bits.normalized()
        && req_bits != app.pointer_bits
    {
        diags.push(e049(
            file,
            format!("package '{pkg_name}' requires {req_bits}-bit pointers"),
            format!("Application build uses {}-bit pointers.", app.pointer_bits),
            format!("Set pointer_bits = {req_bits} in cluster.toml or build flags."),
        ));
    }

    diags
}

/// Validate capability attenuation: `requested` by dependency must be a subset
/// of `granted` by importer (`E015`, `S-PKG-26..29`).
pub fn check_capability_attenuation(
    pkg_name: &str,
    requested: &Capabilities,
    granted: &Capabilities,
    file: &str,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let req_fs = fs_rank(&requested.fs);
    let grant_fs = fs_rank(&granted.fs);
    if req_fs.is_none() {
        diags.push(e015(
            file,
            format!("invalid fs capability '{}' in '{pkg_name}'", requested.fs),
            "Filesystem capability must be none, read, or write.",
            "Set capabilities.fs to none, read, or write.",
        ));
    } else if let (Some(r), Some(g)) = (req_fs, grant_fs)
        && r > g
    {
        diags.push(e015(
            file,
            format!(
                "package '{pkg_name}' requires fs='{}' but only '{}' granted",
                requested.fs, granted.fs
            ),
            "A dependency cannot exceed its attenuated capability grant.",
            "Grant the capability in [dependencies] or restrict the dependency.",
        ));
    }

    let flags = [
        ("net", requested.net, granted.net),
        ("exec", requested.exec, granted.exec),
        ("env", requested.env, granted.env),
        ("ffi", requested.ffi, granted.ffi),
        ("gpu", requested.gpu, granted.gpu),
        ("stage", requested.stage, granted.stage),
    ];
    for (cap, req, grant) in flags {
        if req && !grant {
            diags.push(e015(
                file,
                format!("package '{pkg_name}' uses undeclared capability '{cap}'"),
                "The importer attenuated or denied this capability.",
                format!("Enable {cap} = true in [dependencies] for '{pkg_name}'."),
            ));
        }
    }
    diags
}

fn fs_rank(mode: &str) -> Option<u8> {
    match mode {
        "" | "none" => Some(0),
        "read" => Some(1),
        "write" => Some(2),
        _ => None,
    }
}

fn e049(
    file: &str,
    msg: impl Into<String>,
    why: impl Into<String>,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error("E049", file, 1, msg, why, fix)
}

fn e015(
    file: &str,
    msg: impl Into<String>,
    why: impl Into<String>,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error("E015", file, 1, msg, why, fix)
}

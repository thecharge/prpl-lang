//! Package `[memory]` contract validation (`E049`, `W002`) and capability
//! attenuation checks (`E015`, `S-PKG-26..29`).

use crate::manifest::{Capabilities, MemoryContract};
use prpl_diag::Diagnostic;

pub use prpl_config::cluster::AppMemoryConfig;
pub use prpl_constants::VALID_BACKENDS;

/// Validate a package's own `[memory]` contract syntax (`E049`).
pub fn validate_memory_contract(
    contract: &MemoryContract,
    pkg_name: &str,
    file: &str,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if contract.supported.is_empty() {
        diags.push(prpl_diag::contracts::empty_backends(file, pkg_name));
    }
    for b in &contract.supported {
        if !VALID_BACKENDS.contains(&b.as_str()) {
            diags.push(prpl_diag::contracts::unknown_backend(file, b, pkg_name));
        }
    }
    if let Some(pref) = &contract.preferred {
        if !VALID_BACKENDS.contains(&pref.as_str()) {
            diags.push(prpl_diag::contracts::unknown_preference(
                file, pref, pkg_name,
            ));
        } else if !contract.supported.iter().any(|s| s == pref) {
            diags.push(prpl_diag::contracts::unsupported_preference(file, pref));
        }
    }
    if !matches!(
        contract.spill_policy.as_str(),
        "allow" | "forbid" | "pin_only"
    ) {
        diags.push(prpl_diag::contracts::spill_policy(
            file,
            &contract.spill_policy,
        ));
    }
    if let Err(bad) = contract.pointer_bits.normalized() {
        diags.push(prpl_diag::contracts::pointer_width(file, &bad));
    }
    if !matches!(
        contract.isolation.as_str(),
        "shared_owner_table" | "isolated_arena"
    ) {
        diags.push(prpl_diag::contracts::isolation(file, &contract.isolation));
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
        diags.push(prpl_diag::contracts::unavailable_backend(
            file, assigned, pkg_name, &list,
        ));
    } else if let Some(pref) = &contract.preferred
        && pref != assigned
    {
        diags.push(prpl_diag::package_memory::memory_preference(
            file, 1, pkg_name, pref, assigned,
        ));
    }

    if contract.spill_policy == "forbid" && app.spill == "disk" {
        diags.push(prpl_diag::contracts::disk_spill(file, pkg_name));
    }

    if app.spill == "none"
        && !contract.zero_storage_safe
        && !app.mem_limit_wrapped.iter().any(|p| p == pkg_name)
    {
        diags.push(prpl_diag::contracts::zero_storage(file, pkg_name));
    }

    if let Ok(Some(req_bits)) = contract.pointer_bits.normalized()
        && req_bits != app.pointer_bits
    {
        diags.push(prpl_diag::contracts::required_pointer_width(
            file,
            pkg_name,
            req_bits,
            app.pointer_bits,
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
        diags.push(prpl_diag::contracts::filesystem(
            file,
            &requested.fs,
            pkg_name,
        ));
    } else if let (Some(r), Some(g)) = (req_fs, grant_fs)
        && r > g
    {
        diags.push(prpl_diag::contracts::insufficient_filesystem(
            file,
            pkg_name,
            &requested.fs,
            &granted.fs,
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
            diags.push(prpl_diag::contracts::denied_capability(file, pkg_name, cap));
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

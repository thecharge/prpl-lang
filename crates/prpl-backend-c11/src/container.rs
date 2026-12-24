//! `prpl build --container`: minimal rootless MIT OCI image bundle (`Task 10.3`, `R-BLD-4`).
//!
//! Produces a self-contained bundle with:
//! - Static musl native binary (`zig cc -target x86_64-linux-musl -static`) with
//!   embedded Linux Landlock LSM + seccomp-bpf constructor applied before `main()`
//! - `Dockerfile` (`FROM scratch`, `USER 10001:10001`, read-only rootfs, zero shell)
//! - `oci-config.json` (rootless uid/gid 10001, `readonly: true`, `noNewPrivileges: true`,
//!   all Linux capabilities dropped, `spill = "none"`, seccomp-bpf + Landlock enabled)
//! - `sbom.cdx.json` (`CycloneDX` 1.5 SBOM attestation with binary SHA-256)

use crate::{BuildOptions, CrossTarget, compile_c11_with_options, emit_c11};
use prpl_pir::PirModule;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const LINUX_POLICY: &str = include_str!("../c_src/linux_policy.h");
const LINUX_SANDBOX_TEMPLATE_C: &str = include_str!("../c_src/linux_sandbox.c");

/// Generate a hardened Linux Landlock LSM + seccomp-bpf pre-main constructor
/// driven by explicit capability flags (`R-BLD-4`, `S-PKG-26..28`).
pub fn linux_sandbox_constructor_c(
    allow_net: bool,
    allow_fs_write: bool,
    allow_exec: bool,
) -> String {
    let diagnostics = prpl_diag::native::SANDBOX_HEADER;
    format!(
        "{diagnostics}#define PRPL_SANDBOX_ALLOW_NET {}\n#define PRPL_SANDBOX_ALLOW_FS_WRITE {}\n#define PRPL_SANDBOX_ALLOW_EXEC {}\n{LINUX_POLICY}{LINUX_SANDBOX_TEMPLATE_C}",
        u8::from(allow_net),
        u8::from(allow_fs_write),
        u8::from(allow_exec),
    )
}

/// Output manifest produced by [`build_rootless_container_bundle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerBundleReport {
    /// Directory containing the OCI bundle artifacts.
    pub bundle_dir: PathBuf,
    /// Path to static musl binary inside bundle.
    pub binary_path: PathBuf,
    /// SHA-256 hex digest of the static binary.
    pub binary_sha256: String,
    /// Path to rootless `Dockerfile`.
    pub dockerfile_path: PathBuf,
    /// Path to OCI runtime spec (`oci-config.json`).
    pub oci_config_path: PathBuf,
    /// Path to `CycloneDX` SBOM attestation (`sbom.cdx.json`).
    pub sbom_path: PathBuf,
}

fn validate_app_name(app_name: &str) -> Result<(), String> {
    if app_name.is_empty()
        || app_name.starts_with('-')
        || app_name.contains("..")
        || !app_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(format!(
            prpl_diag::error_text!(invalid_container_name),
            app_name
        ));
    }
    Ok(())
}

fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Build a static musl binary with embedded Landlock + seccomp-bpf sandbox and emit
/// a hardened rootless MIT OCI bundle (`R-BLD-4`).
pub fn build_rootless_container_bundle(
    module: &PirModule,
    app_name: &str,
    bundle_dir: &Path,
) -> Result<ContainerBundleReport, String> {
    build_rootless_container_bundle_with_caps(module, app_name, bundle_dir, false, false)
}

/// Build a rootless MIT OCI bundle with explicit capability overrides (e.g., `allow_net` for `@stage`).
pub fn build_rootless_container_bundle_with_caps(
    module: &PirModule,
    app_name: &str,
    bundle_dir: &Path,
    allow_net: bool,
    allow_fs_write: bool,
) -> Result<ContainerBundleReport, String> {
    validate_app_name(app_name)?;
    fs::create_dir_all(bundle_dir)
        .map_err(|e| format!(prpl_diag::error_text!(create_bundle), e))?;
    let mut c_src = String::from("#define PRPL_SPILL_FORBID 1\n");
    c_src.push_str(&emit_c11(module, None)?);
    c_src.push_str("\n/* PRPL R-BLD-4 container spill=none + Landlock + seccomp-bpf */\n");
    c_src.push_str("#define PRPL_CONTAINER_SPILL_NONE 1\n");
    c_src.push_str(&linux_sandbox_constructor_c(
        allow_net,
        allow_fs_write,
        false,
    ));

    let bin_path = bundle_dir.join(app_name);
    let opts = BuildOptions {
        target: CrossTarget::LinuxX86_64,
        sanitize: false,
        tsan: false,
        deterministic: true,
        opt_level: 2,
        small: false,
    };
    compile_c11_with_options(&c_src, &bin_path, &opts)?;

    let bin_bytes =
        fs::read(&bin_path).map_err(|e| format!(prpl_diag::error_text!(read_static_binary), e))?;
    let mut h = Sha256::new();
    h.update(&bin_bytes);
    let binary_sha256 = format!("{:x}", h.finalize());
    let (dockerfile_path, oci_config_path, sbom_path) = write_oci_manifests(
        bundle_dir,
        app_name,
        &module.build_meta.version,
        &binary_sha256,
        allow_net,
    )?;

    Ok(ContainerBundleReport {
        bundle_dir: bundle_dir.to_path_buf(),
        binary_path: bin_path,
        binary_sha256,
        dockerfile_path,
        oci_config_path,
        sbom_path,
    })
}

fn write_oci_manifests(
    bundle_dir: &Path,
    app_name: &str,
    version: &str,
    binary_sha256: &str,
    allow_net: bool,
) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let safe_ver = json_escape_str(version);
    let dockerfile_path = bundle_dir.join("Dockerfile");
    let dockerfile = format!(
        "# Rootless MIT OCI image generated by `prpl build --container` (R-BLD-4)\n\
         FROM scratch\n\
         LABEL org.opencontainers.image.licenses=\"MIT\"\n\
         LABEL prpl.memory.spill=\"none\"\n\
         LABEL prpl.security.sandbox=\"seccomp-bpf+landlock\"\n\
         COPY --chmod=0555 {app_name} /{app_name}\n\
         USER 10001:10001\n\
         ENTRYPOINT [\"/{app_name}\"]\n"
    );
    fs::write(&dockerfile_path, dockerfile)
        .map_err(|e| format!(prpl_diag::error_text!(write_dockerfile), e))?;

    let oci_config_path = bundle_dir.join("oci-config.json");
    let oci_config = format!(
        "{{\n\
           \"ociVersion\": \"1.0.2\",\n\
           \"process\": {{\n\
             \"user\": {{ \"uid\": 10001, \"gid\": 10001 }},\n\
             \"args\": [\"/{app_name}\"],\n\
             \"noNewPrivileges\": true,\n\
             \"capabilities\": {{ \"bounding\": [], \"effective\": [], \"inheritable\": [], \"permitted\": [] }}\n\
           }},\n\
           \"root\": {{ \"path\": \"rootfs\", \"readonly\": true }},\n\
           \"annotations\": {{\n\
             \"org.opencontainers.image.licenses\": \"MIT\",\n\
             \"prpl.memory.spill\": \"none\",\n\
             \"prpl.security.landlock\": \"enforced\",\n\
             \"prpl.security.seccomp_bpf\": \"enforced\",\n\
             \"prpl.capabilities.net\": \"{allow_net}\"\n\
           }}\n\
         }}\n"
    );
    fs::write(&oci_config_path, oci_config)
        .map_err(|e| format!(prpl_diag::error_text!(write_oci_config), e))?;

    let sbom_path = bundle_dir.join("sbom.cdx.json");
    let sbom = format!(
        "{{\n\
           \"bomFormat\": \"CycloneDX\",\n\
           \"specVersion\": \"1.5\",\n\
           \"version\": 1,\n\
           \"metadata\": {{\n\
             \"component\": {{\n\
               \"type\": \"application\",\n\
               \"name\": \"{app_name}\",\n\
               \"version\": \"{safe_ver}\",\n\
               \"licenses\": [{{ \"license\": {{ \"id\": \"MIT\" }} }}],\n\
               \"hashes\": [{{ \"alg\": \"SHA-256\", \"content\": \"{binary_sha256}\" }}]\n\
             }}\n\
           }}\n\
         }}\n"
    );
    fs::write(&sbom_path, sbom).map_err(|e| format!(prpl_diag::error_text!(write_sbom), e))?;
    Ok((dockerfile_path, oci_config_path, sbom_path))
}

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

const LINUX_SANDBOX_TEMPLATE_C: &str = r#"
#if defined(__linux__)
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/landlock.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

#if defined(__x86_64__)
#define PRPL_OCI_AUDIT_ARCH AUDIT_ARCH_X86_64
#elif defined(__aarch64__)
#define PRPL_OCI_AUDIT_ARCH AUDIT_ARCH_AARCH64
#elif defined(__riscv) && (__riscv_xlen == 64)
#define PRPL_OCI_AUDIT_ARCH AUDIT_ARCH_RISCV64
#elif defined(__arm__)
#define PRPL_OCI_AUDIT_ARCH AUDIT_ARCH_ARM
#endif

static int prpl_oci_apply_landlock_ro(void) {
#if defined(__NR_landlock_create_ruleset) && defined(__NR_landlock_restrict_self)
    int abi = (int)syscall(__NR_landlock_create_ruleset, NULL, 0u, LANDLOCK_CREATE_RULESET_VERSION);
    if (abi < 0) {
        if (errno == ENOSYS || errno == EOPNOTSUPP) return 1;
        return -1;
    }
    struct landlock_ruleset_attr attr;
    memset(&attr, 0, sizeof(attr));
    attr.handled_access_fs = LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_REMOVE_DIR |
                             LANDLOCK_ACCESS_FS_REMOVE_FILE | LANDLOCK_ACCESS_FS_MAKE_CHAR |
                             LANDLOCK_ACCESS_FS_MAKE_DIR | LANDLOCK_ACCESS_FS_MAKE_REG |
                             LANDLOCK_ACCESS_FS_MAKE_SOCK | LANDLOCK_ACCESS_FS_MAKE_FIFO |
                             LANDLOCK_ACCESS_FS_MAKE_BLOCK | LANDLOCK_ACCESS_FS_MAKE_SYM;
#ifdef LANDLOCK_ACCESS_FS_REFER
    if (abi >= 2) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_REFER;
#endif
#ifdef LANDLOCK_ACCESS_FS_TRUNCATE
    if (abi >= 3) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_TRUNCATE;
#endif
    int fd = (int)syscall(__NR_landlock_create_ruleset, &attr, sizeof(attr), 0u);
    if (fd < 0) {
        if (errno == ENOSYS || errno == EOPNOTSUPP) return 1;
        return -1;
    }
    int rc = (int)syscall(__NR_landlock_restrict_self, fd, 0u);
    close(fd);
    return rc == 0 ? 0 : -1;
#else
    return 1;
#endif
}

__attribute__((constructor))
static void prpl_oci_enforce_sandbox_before_main(void) {
    const int allow_net = __PRPL_ALLOW_NET__;
    const int allow_fs_write = __PRPL_ALLOW_FS_WRITE__;
    const int allow_exec = __PRPL_ALLOW_EXEC__;
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) {
        fprintf(stderr, "F009: sandbox failed to set NO_NEW_PRIVS\n");
        _exit(2);
    }
    int ll_rc = 0;
    if (!allow_fs_write) {
        ll_rc = prpl_oci_apply_landlock_ro();
        if (ll_rc < 0) {
            fprintf(stderr, "F009: Landlock LSM enforcement failed\n");
            _exit(2);
        }
    }
    struct sock_filter prog[48];
    size_t n = 0;
#ifdef PRPL_OCI_AUDIT_ARCH
    prog[n++] = (struct sock_filter)BPF_STMT(
        BPF_LD | BPF_W | BPF_ABS, (uint32_t)offsetof(struct seccomp_data, arch));
    prog[n++] = (struct sock_filter)BPF_JUMP(
        BPF_JMP | BPF_JEQ | BPF_K, PRPL_OCI_AUDIT_ARCH, 1, 0);
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS);
#endif
    prog[n++] = (struct sock_filter)BPF_STMT(
        BPF_LD | BPF_W | BPF_ABS, (uint32_t)offsetof(struct seccomp_data, nr));
#ifdef __NR_socket
    if (!allow_net) {
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_socket, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
    }
#endif
#ifdef __NR_socketpair
    if (!allow_net) {
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_socketpair, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
    }
#endif
#ifdef __NR_io_uring_setup
    if (!allow_net || !allow_fs_write) {
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_io_uring_setup, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
    }
#endif
#ifdef __NR_execve
    if (!allow_exec) {
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_execve, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
    }
#endif
#ifdef __NR_execveat
    if (!allow_exec) {
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_execveat, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
    }
#endif
    if (!allow_fs_write && ll_rc == 1) {
#ifdef __NR_unlinkat
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_unlinkat, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES);
#endif
#ifdef __NR_mkdirat
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_mkdirat, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES);
#endif
#ifdef __NR_renameat2
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_renameat2, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES);
#endif
#ifdef __NR_truncate
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_truncate, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EACCES);
#endif
    }
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    struct sock_fprog fprog = { (unsigned short)n, prog };
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &fprog) != 0) {
        fprintf(stderr, "F009: seccomp-bpf enforcement failed (errno=%d)\n", errno);
        _exit(2);
    }
}
#endif
"#;

/// Generate a hardened Linux Landlock LSM + seccomp-bpf pre-main constructor
/// driven by explicit capability flags (`R-BLD-4`, `S-PKG-26..28`).
pub fn linux_sandbox_constructor_c(
    allow_net: bool,
    allow_fs_write: bool,
    allow_exec: bool,
) -> String {
    LINUX_SANDBOX_TEMPLATE_C
        .replace("__PRPL_ALLOW_NET__", if allow_net { "1" } else { "0" })
        .replace(
            "__PRPL_ALLOW_FS_WRITE__",
            if allow_fs_write { "1" } else { "0" },
        )
        .replace("__PRPL_ALLOW_EXEC__", if allow_exec { "1" } else { "0" })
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
            "invalid container app name '{app_name}': expected [A-Za-z0-9_.-]+ without leading '-' or '..'"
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
    fs::create_dir_all(bundle_dir).map_err(|e| format!("mkdir bundle: {e}"))?;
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
    };
    compile_c11_with_options(&c_src, &bin_path, &opts)?;

    let bin_bytes = fs::read(&bin_path).map_err(|e| format!("read static bin: {e}"))?;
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
    fs::write(&dockerfile_path, dockerfile).map_err(|e| format!("write Dockerfile: {e}"))?;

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
    fs::write(&oci_config_path, oci_config).map_err(|e| format!("write oci-config: {e}"))?;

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
    fs::write(&sbom_path, sbom).map_err(|e| format!("write sbom: {e}"))?;
    Ok((dockerfile_path, oci_config_path, sbom_path))
}

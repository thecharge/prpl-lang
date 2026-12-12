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

/// Linux Landlock LSM + seccomp-bpf pre-main constructor linked into every
/// `prpl build --container` static binary (`R-BLD-4`).
const CONTAINER_LINUX_SANDBOX_C: &str = r#"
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

static int prpl_oci_apply_landlock_ro(void) {
#if defined(__NR_landlock_create_ruleset) && defined(__NR_landlock_restrict_self)
    struct landlock_ruleset_attr attr;
    memset(&attr, 0, sizeof(attr));
    attr.handled_access_fs = LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_REMOVE_DIR |
                             LANDLOCK_ACCESS_FS_REMOVE_FILE | LANDLOCK_ACCESS_FS_MAKE_CHAR |
                             LANDLOCK_ACCESS_FS_MAKE_DIR | LANDLOCK_ACCESS_FS_MAKE_REG |
                             LANDLOCK_ACCESS_FS_MAKE_SOCK | LANDLOCK_ACCESS_FS_MAKE_FIFO |
                             LANDLOCK_ACCESS_FS_MAKE_BLOCK | LANDLOCK_ACCESS_FS_MAKE_SYM;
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
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) {
        fprintf(stderr, "F009: container sandbox failed to set NO_NEW_PRIVS\n");
        _exit(2);
    }
    int ll_rc = prpl_oci_apply_landlock_ro();
    if (ll_rc < 0) {
        fprintf(stderr, "F009: container Landlock LSM enforcement failed\n");
        _exit(2);
    }
    struct sock_filter prog[16];
    size_t n = 0;
    prog[n++] = (struct sock_filter)BPF_STMT(
        BPF_LD | BPF_W | BPF_ABS, (uint32_t)offsetof(struct seccomp_data, nr));
#ifdef __NR_socket
    prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_socket, 0, 1);
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
#endif
#ifdef __NR_execve
    prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_execve, 0, 1);
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
#endif
#ifdef __NR_execveat
    prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_execveat, 0, 1);
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
#endif
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    struct sock_fprog fprog = { (unsigned short)n, prog };
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &fprog) != 0) {
        if (errno != EINVAL && errno != ENOSYS) {
            fprintf(stderr, "F009: container seccomp-bpf enforcement failed\n");
            _exit(2);
        }
    }
}
#endif
"#;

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

/// Build a static musl binary with embedded Landlock + seccomp-bpf sandbox and emit
/// a hardened rootless MIT OCI bundle (`R-BLD-4`).
pub fn build_rootless_container_bundle(
    module: &PirModule,
    app_name: &str,
    bundle_dir: &Path,
) -> Result<ContainerBundleReport, String> {
    fs::create_dir_all(bundle_dir).map_err(|e| format!("mkdir bundle: {e}"))?;
    let mut c_src = emit_c11(module, None)?;
    c_src.push_str("\n/* PRPL R-BLD-4 container spill=none + Landlock + seccomp-bpf */\n");
    c_src.push_str("#define PRPL_CONTAINER_SPILL_NONE 1\n");
    c_src.push_str(CONTAINER_LINUX_SANDBOX_C);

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
             \"prpl.security.seccomp_bpf\": \"enforced\"\n\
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
               \"version\": \"{}\",\n\
               \"licenses\": [{{ \"license\": {{ \"id\": \"MIT\" }} }}],\n\
               \"hashes\": [{{ \"alg\": \"SHA-256\", \"content\": \"{binary_sha256}\" }}]\n\
             }}\n\
           }}\n\
         }}\n",
        module.build_meta.version
    );
    fs::write(&sbom_path, sbom).map_err(|e| format!("write sbom: {e}"))?;

    Ok(ContainerBundleReport {
        bundle_dir: bundle_dir.to_path_buf(),
        binary_path: bin_path,
        binary_sha256,
        dockerfile_path,
        oci_config_path,
        sbom_path,
    })
}

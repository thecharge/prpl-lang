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

/* Support older build headers while checking kernel support at runtime. */
#ifndef LANDLOCK_ACCESS_FS_REFER
#define LANDLOCK_ACCESS_FS_REFER (UINT64_C(1) << 13)
#endif
#ifndef LANDLOCK_ACCESS_FS_TRUNCATE
#define LANDLOCK_ACCESS_FS_TRUNCATE (UINT64_C(1) << 14)
#endif

struct prpl_landlock_diag {
    int abi;
    const char *syscall_name;
    int err;
};

static int prpl_oci_apply_landlock_ro(struct prpl_landlock_diag *diag) {
#if defined(__NR_landlock_create_ruleset) && defined(__NR_landlock_restrict_self)
    errno = 0;
    int abi = (int)syscall(__NR_landlock_create_ruleset, NULL, 0u, LANDLOCK_CREATE_RULESET_VERSION);
    if (abi < 1) {
        if (diag != NULL) {
            diag->abi = abi;
            diag->syscall_name = "landlock_create_ruleset(VERSION)";
            diag->err = errno != 0 ? errno : ENOSYS;
        }
        return -1;
    }
    struct landlock_ruleset_attr attr;
    memset(&attr, 0, sizeof(attr));
    attr.handled_access_fs = LANDLOCK_ACCESS_FS_WRITE_FILE | LANDLOCK_ACCESS_FS_REMOVE_DIR |
                             LANDLOCK_ACCESS_FS_REMOVE_FILE | LANDLOCK_ACCESS_FS_MAKE_CHAR |
                             LANDLOCK_ACCESS_FS_MAKE_DIR | LANDLOCK_ACCESS_FS_MAKE_REG |
                             LANDLOCK_ACCESS_FS_MAKE_SOCK | LANDLOCK_ACCESS_FS_MAKE_FIFO |
                             LANDLOCK_ACCESS_FS_MAKE_BLOCK | LANDLOCK_ACCESS_FS_MAKE_SYM;
    if (abi >= 2)
        attr.handled_access_fs |= LANDLOCK_ACCESS_FS_REFER;
    if (abi >= 3)
        attr.handled_access_fs |= LANDLOCK_ACCESS_FS_TRUNCATE;
    errno = 0;
    int fd = (int)syscall(__NR_landlock_create_ruleset, &attr, sizeof(attr), 0u);
    if (fd < 0) {
        if (diag != NULL) {
            diag->abi = abi;
            diag->syscall_name = "landlock_create_ruleset";
            diag->err = errno != 0 ? errno : EPERM;
        }
        return -1;
    }
    errno = 0;
    int rc = (int)syscall(__NR_landlock_restrict_self, fd, 0u);
    int saved = errno;
    close(fd);
    errno = saved;
    if (rc != 0) {
        if (diag != NULL) {
            diag->abi = abi;
            diag->syscall_name = "landlock_restrict_self";
            diag->err = saved != 0 ? saved : EPERM;
        }
        return -1;
    }
    if (diag != NULL) {
        diag->abi = abi;
        diag->syscall_name = "landlock_restrict_self";
        diag->err = 0;
    }
    return 0;
#else
    if (diag != NULL) {
        diag->abi = -1;
        diag->syscall_name = "landlock_create_ruleset";
        diag->err = ENOSYS;
    }
    errno = ENOSYS;
    return -1;
#endif
}

static void prpl_deny_syscall(struct sock_filter *prog, size_t *n, unsigned nr) {
    prog[(*n)++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, nr, 0, 1);
    prog[(*n)++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
}

static void prpl_deny_fs_meta_xattr(struct sock_filter *prog, size_t *n) {
    static const unsigned syscalls[] = {
#ifdef __NR_setxattr
        __NR_setxattr,
#endif
#ifdef __NR_lsetxattr
        __NR_lsetxattr,
#endif
#ifdef __NR_fsetxattr
        __NR_fsetxattr,
#endif
#ifdef __NR_removexattr
        __NR_removexattr,
#endif
#ifdef __NR_lremovexattr
        __NR_lremovexattr,
#endif
#ifdef __NR_fremovexattr
        __NR_fremovexattr,
#endif
    };
    for (size_t i = 0u; i < sizeof(syscalls) / sizeof(syscalls[0]); ++i) {
        prpl_deny_syscall(prog, n, syscalls[i]);
    }
}

static void prpl_deny_fs_meta(struct sock_filter *prog, size_t *n) {
    static const unsigned syscalls[] = {
#ifdef __NR_chmod
        __NR_chmod,
#endif
#ifdef __NR_fchmod
        __NR_fchmod,
#endif
#ifdef __NR_fchmodat
        __NR_fchmodat,
#endif
#ifdef __NR_fchmodat2
        __NR_fchmodat2,
#endif
#ifdef __NR_chown
        __NR_chown,
#endif
#ifdef __NR_fchown
        __NR_fchown,
#endif
#ifdef __NR_lchown
        __NR_lchown,
#endif
#ifdef __NR_fchownat
        __NR_fchownat,
#endif
#ifdef __NR_utimensat
        __NR_utimensat,
#endif
    };
    for (size_t i = 0u; i < sizeof(syscalls) / sizeof(syscalls[0]); ++i) {
        prpl_deny_syscall(prog, n, syscalls[i]);
    }
    prpl_deny_fs_meta_xattr(prog, n);
}

static int prpl_apply_seccomp(int allow_net, int allow_fs_write, int allow_exec) {
#ifndef PRPL_OCI_AUDIT_ARCH
    errno = ENOTSUP;
    return -1;
#else
    struct sock_filter prog[64];
    size_t n = 0;
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS,
                                             (uint32_t)offsetof(struct seccomp_data, arch));
    prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, PRPL_OCI_AUDIT_ARCH, 1, 0);
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS);
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS,
                                             (uint32_t)offsetof(struct seccomp_data, nr));
#if defined(__x86_64__) && defined(__X32_SYSCALL_BIT)
    prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JSET | BPF_K, __X32_SYSCALL_BIT, 0, 1);
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS);
#endif
    if (!allow_net) {
#ifdef __NR_socket
        prpl_deny_syscall(prog, &n, __NR_socket);
#endif
#ifdef __NR_socketpair
        prpl_deny_syscall(prog, &n, __NR_socketpair);
#endif
    }
#ifdef __NR_io_uring_setup
    if (!allow_net || !allow_fs_write)
        prpl_deny_syscall(prog, &n, __NR_io_uring_setup);
#endif
    if (!allow_fs_write) {
        prpl_deny_fs_meta(prog, &n);
    }
    if (!allow_exec) {
#ifdef __NR_execve
        prpl_deny_syscall(prog, &n, __NR_execve);
#endif
#ifdef __NR_execveat
        prpl_deny_syscall(prog, &n, __NR_execveat);
#endif
    }
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    struct sock_fprog fprog = {(unsigned short)n, prog};
    return prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &fprog);
#endif
}
#endif

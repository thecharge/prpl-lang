/* Task 8.8: Linux OS capability sandboxing (PR_SET_NO_NEW_PRIVS + seccomp-bpf
 * filter blocking unauthorized socket/execve even via extern fn, R-BLD-4).
 */
#include "prpl_rt.h"

#if defined(__linux__)
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <sys/prctl.h>
#include <sys/syscall.h>

int prpl_sandbox_apply_linux(prpl_sandbox_caps_t caps) {
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) {
        return -1;
    }
    struct sock_filter prog[16];
    size_t n = 0;
    /* Load syscall number */
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS,
                                             (uint32_t)offsetof(struct seccomp_data, nr));
#ifdef __NR_socket
    if (!caps.allow_net) {
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_socket, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
    }
#endif
#ifdef __NR_execve
    if (!caps.allow_exec) {
        prog[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_execve, 0, 1);
        prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM);
    }
#endif
    (void)caps.allow_fs_write;
    prog[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);

    struct sock_fprog fprog;
    fprog.len = (unsigned short)n;
    fprog.filter = prog;
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &fprog) != 0) {
        return -1;
    }
    return 0;
}
#else
int prpl_sandbox_apply_linux(prpl_sandbox_caps_t caps) {
    (void)caps;
    return 0;
}
#endif

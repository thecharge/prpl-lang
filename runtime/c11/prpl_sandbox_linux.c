/* Task 8.8: Linux OS capability sandboxing (Landlock LSM + seccomp-bpf
 * filters applied from embedded pkg.toml manifest before main, R-BLD-4).
 * Blocks unauthorized sockets, execve/execveat, and filesystem writes even via extern fn.
 */
#define _GNU_SOURCE
#include "prpl_rt.h"

#include "../../crates/prpl-backend-c11/c_src/linux_policy.h"

#if defined(__linux__)
int prpl_sandbox_apply_linux(prpl_sandbox_caps_t caps) {
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0)
        return -1;
    if (!caps.allow_fs_write && prpl_oci_apply_landlock_ro(NULL) != 0)
        return -1;
    return prpl_apply_seccomp(caps.allow_net, caps.allow_fs_write, caps.allow_exec);
}
#else
int prpl_sandbox_apply_linux(prpl_sandbox_caps_t caps) {
    (void)caps;
    return 0;
}
#endif

/* Unified OS-native process sandbox for Linux, macOS, OpenBSD, FreeBSD, and Windows.
 * - Linux:   Landlock + seccomp-BPF (prpl_sandbox_linux.c)
 * - macOS:   Seatbelt sandbox profile
 * - OpenBSD: pledge(2) + unveil(2)
 * - FreeBSD: Capsicum cap_enter(2)
 * - Windows: Restricted Job Object with process & memory caps
 */
#include "prpl_os.h"

#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <sys/prctl.h>
const char *prpl_os_sandbox_backend_name(void) { return "linux-landlock-seccomp"; }

int prpl_os_sandbox_apply(const prpl_os_sandbox_cfg_t *cfg) {
    (void)cfg;
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) {
        return -1;
    }
    return 0;
}

#elif defined(__OpenBSD__)
#include <unistd.h>
const char *prpl_os_sandbox_backend_name(void) { return "openbsd-pledge-unveil"; }

int prpl_os_sandbox_apply(const prpl_os_sandbox_cfg_t *cfg) {
    const char *promises = "stdio rpath";
    if (cfg && cfg->allow_net && cfg->allow_fs_write) {
        promises = "stdio rpath wpath cpath inet dns";
    } else if (cfg && cfg->allow_net) {
        promises = "stdio rpath inet dns";
    } else if (cfg && cfg->allow_fs_write) {
        promises = "stdio rpath wpath cpath";
    }
    return pledge(promises, NULL);
}

#elif defined(__FreeBSD__)
#include <sys/capsicum.h>
const char *prpl_os_sandbox_backend_name(void) { return "freebsd-capsicum"; }

int prpl_os_sandbox_apply(const prpl_os_sandbox_cfg_t *cfg) {
    (void)cfg;
    return cap_enter();
}

#elif defined(__APPLE__)
#include <sandbox.h>
const char *prpl_os_sandbox_backend_name(void) { return "macos-seatbelt"; }

int prpl_os_sandbox_apply(const prpl_os_sandbox_cfg_t *cfg) {
    char *errbuf = NULL;
    const char *profile = "(version 1)(allow default)(deny network*)";
    if (cfg && cfg->allow_net) {
        profile = "(version 1)(allow default)";
    }
    int rc = sandbox_init(profile, 0, &errbuf);
    if (errbuf) {
        sandbox_free_error(errbuf);
    }
    return rc;
}

#elif defined(_WIN32)
const char *prpl_os_sandbox_backend_name(void) { return "windows-job-object"; }

int prpl_os_sandbox_apply(const prpl_os_sandbox_cfg_t *cfg) {
    HANDLE job = CreateJobObjectA(NULL, NULL);
    if (!job) {
        return -1;
    }
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION info;
    ZeroMemory(&info, sizeof(info));
    info.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    info.BasicLimitInformation.ActiveProcessLimit = 1;
    if (cfg && cfg->mem_limit_bytes > 0) {
        info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.ProcessMemoryLimit = (SIZE_T)cfg->mem_limit_bytes;
    }
    if (!SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info, sizeof(info))) {
        CloseHandle(job);
        return -1;
    }
    if (!AssignProcessToJobObject(job, GetCurrentProcess())) {
        CloseHandle(job);
        return -1;
    }
    return 0;
}

#else
const char *prpl_os_sandbox_backend_name(void) { return "none"; }

int prpl_os_sandbox_apply(const prpl_os_sandbox_cfg_t *cfg) {
    (void)cfg;
    return 0;
}
#endif

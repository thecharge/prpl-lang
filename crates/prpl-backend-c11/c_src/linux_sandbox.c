#if defined(__linux__)
__attribute__((constructor)) static void prpl_oci_enforce_sandbox_before_main(void) {
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) {
        fprintf(stderr, PRPL_MSG_SANDBOX_PRIVILEGES);
        _exit(2);
    }
    if (!PRPL_SANDBOX_ALLOW_FS_WRITE && prpl_oci_apply_landlock_ro() != 0) {
        fprintf(stderr, PRPL_MSG_SANDBOX_LANDLOCK);
        _exit(2);
    }
    if (prpl_apply_seccomp(PRPL_SANDBOX_ALLOW_NET, PRPL_SANDBOX_ALLOW_FS_WRITE,
                           PRPL_SANDBOX_ALLOW_EXEC) != 0) {
        fprintf(stderr, PRPL_MSG_SANDBOX_SECCOMP, errno);
        _exit(2);
    }
}
#endif

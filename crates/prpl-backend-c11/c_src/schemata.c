static int64_t prpl_active_mutant_id(void) {
    const char *env = getenv(PRPL_ENV_MUTANT_ID);
    return env ? strtoll(env, NULL, 10) : 0;
}

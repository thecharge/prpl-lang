/* Deterministic step and allocated-byte telemetry for std/probe. */

static PRPL_TLS int64_t g_prpl_probe_steps = 0;

static prpl_val_t pv_std_probe(const char *method, int argc, const prpl_val_t *argv) {
    (void)argc;
    (void)argv;
    if (strcmp(method, "steps") == 0) {
        if (g_prpl_probe_steps < INT64_MAX)
            g_prpl_probe_steps += 1;
        return pv_int(g_prpl_probe_steps);
    }
    if (strcmp(method, "bytes") == 0)
        return pv_int(g_prpl_allocated_bytes);
    return pv_null();
}

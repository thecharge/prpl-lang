const char *prpl_emb_stdout_ptr(void) { return g_prpl_emb_out; }
uint32_t prpl_emb_stdout_len(void) { return g_prpl_emb_out_len; }
const char *prpl_emb_stderr_ptr(void) { return g_prpl_emb_err; }
uint32_t prpl_emb_stderr_len(void) { return g_prpl_emb_err_len; }

int32_t prpl_embedded_run(void) {
    prpl_fixed_slab_reset();
#ifdef PRPL_VAL_RUNTIME_DEFINED
    prpl_val_rt_reset_all();
#endif
    g_prpl_fault_hook = NULL;
    prpl_ring_head = 0u;
    g_prpl_emb_out_len = 0u;
    g_prpl_emb_out[0] = '\0';
    g_prpl_emb_err_len = 0u;
    g_prpl_emb_err[0] = '\0';
    g_prpl_emb_exit = 0;
    g_prpl_emb_exited = false;
    prpl_telemetry_emit(1u);
    int rc = prpl_freestanding_main();
    prpl_telemetry_emit(2u);
#ifdef PRPL_SPILL_FORBID
    prpl_fixed_slab_reset();
#endif
    return g_prpl_emb_exited ? g_prpl_emb_exit : (int32_t)rc;
}

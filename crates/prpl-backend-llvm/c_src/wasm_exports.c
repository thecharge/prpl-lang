const char *prpl_stdout_ptr(void) { return g_prpl_out_buf; }
uint32_t prpl_stdout_len(void) { return g_prpl_out_len; }
const char *prpl_stderr_ptr(void) { return g_prpl_err_buf; }
uint32_t prpl_stderr_len(void) { return g_prpl_err_len; }
int32_t prpl_exit_code(void) { return g_prpl_exit_code; }

int32_t prpl_main(void) {
    g_prpl_wasm_arena_pos = 0;
#ifdef PRPL_VAL_RUNTIME_DEFINED
    prpl_val_rt_reset_all();
#endif
    g_prpl_fault_hook = NULL;
    g_prpl_out_len = 0;
    g_prpl_out_buf[0] = '\0';
    g_prpl_err_len = 0;
    g_prpl_err_buf[0] = '\0';
    g_prpl_exit_code = 0;
    g_prpl_exited = false;
    int rc = prpl_freestanding_main();
    return g_prpl_exited ? g_prpl_exit_code : (int32_t)rc;
}

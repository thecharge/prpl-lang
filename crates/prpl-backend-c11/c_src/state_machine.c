typedef struct prpl_task_hdr_t {
    uint32_t state;
    uint64_t defer_mask;
    int32_t fault_code;
    uint8_t done;
    uint8_t yielded;
} prpl_task_hdr_t;

typedef bool (*prpl_step_fn_t)(void *frame, int64_t *yield_out);

static void prpl_trampoline_run(void *frame, prpl_step_fn_t step_fn) {
    int64_t ignored = 0;
    while (step_fn(frame, &ignored)) {
    }
}

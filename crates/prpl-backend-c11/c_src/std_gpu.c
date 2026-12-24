/* Host execution. Resolve before evaluating any mutable kernel arguments. */
enum pv_gpu_backend { PV_GPU_CPU, PV_GPU_AUTO, PV_GPU_CUDA, PV_GPU_VULKAN };
static enum pv_gpu_backend pv_gpu_select(prpl_val_t provider, int line) {
    if (provider.tag != PV_TEXT)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_INVALID_PROVIDER, line);
    const char *name = provider.as.s;
    if (!strcmp(name, "auto"))
        return PV_GPU_AUTO;
    if (!strcmp(name, "cpu"))
        return PV_GPU_CPU;
#ifdef PRPL_ENABLE_VULKAN
    if (!strcmp(name, "vulkan")) {
        if (!pv_vk_device().available)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_DRIVER, line);
        return PV_GPU_VULKAN;
    }
#endif
#ifdef PRPL_HAS_CUDA_LOADER
    if (!strcmp(name, "cuda")) {
        if (!pv_cuda_ready())
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_DRIVER, line);
        return PV_GPU_CUDA;
    }
#endif
    if (!strcmp(name, "cuda") || !strcmp(name, "hip") || !strcmp(name, "vulkan") ||
        !strcmp(name, "webgpu"))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_EXPLICIT_UNAVAILABLE, line);
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_INVALID_PROVIDER, line);
    return PV_GPU_CPU;
}

static prpl_val_t pv_gpu_receipt(enum pv_gpu_backend selected, prpl_val_t count) {
    bool automatic = selected == PV_GPU_AUTO;
    const char *name = selected == PV_GPU_CUDA ? "cuda" : "cpu";
    if (selected == PV_GPU_VULKAN)
        name = "vulkan";
    prpl_val_t row = pv_rec_new();
    pv_rec_set_mut(row.as.rec, "requested", pv_text(automatic ? "auto" : name));
    pv_rec_set_mut(row.as.rec, "provider", pv_text(name));
#if defined(PRPL_HAS_CUDA_LOADER) || defined(PRPL_ENABLE_VULKAN)
    const char *reason = PRPL_MSG_GPU_EXPLICIT_ONLY;
#else
    const char *reason = PRPL_MSG_GPU_NO_PROVIDER;
#endif
    pv_rec_set_mut(row.as.rec, "reason", pv_text(automatic ? reason : ""));
    pv_rec_set_mut(row.as.rec, "count", count);
    return row;
}

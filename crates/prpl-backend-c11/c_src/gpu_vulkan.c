/* Opt-in native dispatch. The caller links runtime/vulkan/prpl_vk.c and the
 * platform loader. Unknown firmware disables pipeline reuse across calls. */
#ifdef PRPL_ENABLE_VULKAN
#include "prpl_vk.h"

static void pv_vk_choose(void *context, const prpl_vk_device *id) {
    prpl_vk_device *selected = context;
    if (id->available && !selected->available)
        *selected = *id;
}

static prpl_vk_device pv_vk_device(void) {
    prpl_vk_device id = {0};
    if (!prpl_vk_devices(pv_vk_choose, &id))
        id.available = false;
    return id;
}

static bool pv_vk_pin(void *owner) {
    bool *pinned = owner;
    if (*pinned)
        return false;
    *pinned = true;
    return true;
}

static void pv_vk_unpin(void *owner) { *(bool *)owner = false; }

static bool pv_vk_execute(prpl_vk_kernel *kernel, prpl_vk_host host) {
    prpl_vk_session *owner = prpl_vk_open(&kernel->target.device, 16u * 1024 * 1024);
    if (!owner)
        return false;
    bool ok = prpl_vk_submit(owner, kernel, host) &&
              prpl_vk_wait(owner, false, UINT64_MAX) == PRPL_VK_DONE;
    return prpl_vk_close(owner) && ok;
}

static void pv_vk_run(prpl_vk_kernel kernel, float scale, prpl_val_t x, prpl_val_t *y, int64_t n,
                      prpl_val_t receipt, int line) {
    if (!pv_gpu_buffers(x, *y, n) || n > 1048576)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_BUFFERS, line);
    prpl_vk_device id = pv_vk_device();
    if (!id.available)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_DRIVER, line);
    kernel.target.device = id;
    if (n) {
        prpl_val_t copy = pv_clone(*y);
        prpl_arena_mark_t mark = prpl_arena_save();
        float *xs, *ys;
        bool pinned = false;
        pv_gpu_stage(&xs, &ys, (unsigned)n, x, *y, line);
        prpl_vk_host host = {&pinned, pv_vk_pin, pv_vk_unpin, xs, ys, (uint32_t)n, scale};
        if (!pv_vk_execute(&kernel, host) || pinned)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_TRANSFER, line);
        for (unsigned i = 0; i < (unsigned)n; ++i)
            copy.as.list->items[i] = pv_float(ys[i]);
        prpl_arena_rewind(mark);
        *y = copy;
    }
    pv_rec_set_mut(receipt.as.rec, "device", pv_text(prpl_rt_strdup(id.name)));
    pv_rec_set_mut(receipt.as.rec, "device_type", pv_int((int64_t)id.type));
    pv_rec_set_mut(receipt.as.rec, "driver", pv_int(id.version));
    pv_rec_set_mut(receipt.as.rec, "upload_bytes", pv_int(n * 8));
    pv_rec_set_mut(receipt.as.rec, "download_bytes", pv_int(n * 4));
}
#endif

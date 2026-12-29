#if defined(PRPL_ENABLE_VULKAN) || ((defined(PRPL_ENABLE_CUDA) || defined(PRPL_ENABLE_HIP)) &&     \
                                    defined(__linux__) && defined(__GLIBC__))
#include <float.h>
static float pv_gpu_float(prpl_val_t item, int line) {
    if (item.tag != PV_FLOAT || !isfinite(item.as.f) || fabs(item.as.f) > FLT_MAX)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_BUFFERS, line);
    return (float)item.as.f;
}

static bool pv_gpu_buffers(prpl_val_t x, prpl_val_t y, int64_t n) {
    return n >= 0 && n <= UINT32_MAX && (uint64_t)n <= SIZE_MAX / sizeof(float) &&
           x.tag == PV_LIST && y.tag == PV_LIST && x.as.list != y.as.list && x.as.list->len >= n &&
           y.as.list->len >= n;
}

static void pv_gpu_stage(float **xs, float **ys, unsigned count, prpl_val_t x, prpl_val_t y,
                         int line) {
    size_t bytes = (size_t)count * sizeof(float);
    (*xs) = prpl_rt_alloc_raw(bytes);
    (*ys) = prpl_rt_alloc_raw(bytes);
    for (unsigned i = 0; i < count; ++i) {
        (*xs)[i] = pv_gpu_float(pv_at(x.as.list, i), line);
        (*ys)[i] = pv_gpu_float(pv_at(y.as.list, i), line);
    }
}

static void pv_gpu_write_back(prpl_val_t copy, const float *ys, unsigned count) {
    prpl_vlist_t *list = copy.as.list;
    for (unsigned i = 0; i < count; ++i) {
        if (list->singles)
            list->singles[i] = ys[i];
        else if (!pv_write_unshared(list, (int64_t)i, pv_float((double)ys[i])))
            list->items[i] = pv_float((double)ys[i]);
    }
}

#endif

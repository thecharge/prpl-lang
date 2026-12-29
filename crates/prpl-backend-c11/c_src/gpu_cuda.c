/* Linux CUDA Driver API. This translation unit needs no toolkit headers or link dependency.
 * Uses async CUstream transfers, pinned cuMemHostAlloc staging, device ordinal selection,
 * and persistent (device, context, stream, module) reuse with clean atexit/failure teardown. */
#if defined(PRPL_ENABLE_CUDA) && defined(__linux__) && defined(__GLIBC__)
#define PRPL_HAS_CUDA_LOADER 1
#include <dlfcn.h>
#include <limits.h>
#include <stdlib.h>
#include <time.h>

typedef unsigned long long pv_cu_ptr;
typedef struct CUctx_st *pv_cu_context;
typedef struct CUmod_st *pv_cu_module;
typedef struct CUfunc_st *pv_cu_function;
typedef struct CUevent_st *pv_cu_event;
typedef struct CUstream_st *pv_cu_stream;

typedef struct {
    void *lib;
    int (*init)(unsigned);
    int (*version)(int *);
    int (*devices)(int *);
    int (*device)(int *, int);
    int (*capability)(int *, int *, int);
    int (*create)(pv_cu_context *, unsigned, int);
    int (*destroy)(pv_cu_context);
    int (*stream_create)(pv_cu_stream *, unsigned);
    int (*stream_destroy)(pv_cu_stream);
    int (*stream_sync)(pv_cu_stream);
    int (*load)(pv_cu_module *, const void *);
    int (*unload)(pv_cu_module);
    int (*entry)(pv_cu_function *, pv_cu_module, const char *);
    int (*alloc)(pv_cu_ptr *, size_t);
    int (*release)(pv_cu_ptr);
    int (*host_alloc)(void **, size_t, unsigned);
    int (*host_free)(void *);
    int (*upload_async)(pv_cu_ptr, const void *, size_t, pv_cu_stream);
    int (*download_async)(void *, pv_cu_ptr, size_t, pv_cu_stream);
    int (*launch)(pv_cu_function, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned,
                  unsigned, pv_cu_stream, void **, void **);
    int (*event)(pv_cu_event *, unsigned);
    int (*record)(pv_cu_event, pv_cu_stream);
    int (*elapsed)(float *, pv_cu_event, pv_cu_event);
    int (*drop_event)(pv_cu_event);
} pv_cuda_api;

static bool pv_cuda_symbols(pv_cuda_api *api) {
#define PRPL_CUDA_FIND(member, symbol)                                                             \
    do {                                                                                           \
        void *address = dlsym(api->lib, symbol);                                                   \
        if (!address)                                                                              \
            return false;                                                                          \
        memcpy(&api->member, &address, sizeof(address));                                           \
    } while (0)
    PRPL_CUDA_FIND(init, "cuInit");
    PRPL_CUDA_FIND(version, "cuDriverGetVersion");
    PRPL_CUDA_FIND(devices, "cuDeviceGetCount");
    PRPL_CUDA_FIND(device, "cuDeviceGet");
    PRPL_CUDA_FIND(capability, "cuDeviceComputeCapability");
    PRPL_CUDA_FIND(create, "cuCtxCreate_v2");
    PRPL_CUDA_FIND(destroy, "cuCtxDestroy_v2");
    PRPL_CUDA_FIND(stream_create, "cuStreamCreate");
    PRPL_CUDA_FIND(stream_destroy, "cuStreamDestroy_v2");
    PRPL_CUDA_FIND(stream_sync, "cuStreamSynchronize");
    PRPL_CUDA_FIND(load, "cuModuleLoadData");
    PRPL_CUDA_FIND(unload, "cuModuleUnload");
    PRPL_CUDA_FIND(entry, "cuModuleGetFunction");
    PRPL_CUDA_FIND(alloc, "cuMemAlloc_v2");
    PRPL_CUDA_FIND(release, "cuMemFree_v2");
    PRPL_CUDA_FIND(host_alloc, "cuMemHostAlloc");
    PRPL_CUDA_FIND(host_free, "cuMemFreeHost");
    PRPL_CUDA_FIND(upload_async, "cuMemcpyHtoDAsync_v2");
    PRPL_CUDA_FIND(download_async, "cuMemcpyDtoHAsync_v2");
    PRPL_CUDA_FIND(launch, "cuLaunchKernel");
    PRPL_CUDA_FIND(event, "cuEventCreate");
    PRPL_CUDA_FIND(record, "cuEventRecord");
    PRPL_CUDA_FIND(elapsed, "cuEventElapsedTime");
    PRPL_CUDA_FIND(drop_event, "cuEventDestroy_v2");
#undef PRPL_CUDA_FIND
    return true;
}

static const char pv_cuda_device_env[] = "PRPL_CUDA_DEVICE";

static bool pv_cuda_ordinal(int count, int *out) {
    const char *env = getenv(pv_cuda_device_env);
    if (!env || !*env) {
        *out = 0;
        return count > 0;
    }
    char *end = NULL;
    long val = strtol(env, &end, 10);
    if (end == env || *end != '\0' || val < 0 || val >= count || val > INT_MAX)
        return false;
    *out = (int)val;
    return true;
}

typedef struct {
    pv_cuda_api api;
    int driver, device, ordinal, major, minor;
    pv_cu_context context;
    pv_cu_stream stream;
    pv_cu_module module;
    pv_cu_function kernel;
    pv_cu_event begin, end;
    pv_cu_ptr x, y;
    void *hx, *hy;
    float elapsed;
} pv_cuda_job;

typedef struct {
    const char *ptx, *entry;
    unsigned width, n;
    unsigned fields[4];
    float a, *x, *y;
} pv_cuda_inputs;

static bool pv_cuda_open(pv_cuda_job *job) {
    pv_cuda_api *a = &job->api;
    a->lib = dlopen("libcuda.so.1", RTLD_NOW | RTLD_LOCAL);
    int count = 0;
    if (!a->lib || !pv_cuda_symbols(a) || a->init(0) || a->version(&job->driver) ||
        job->driver < 11000 || a->devices(&count) || !pv_cuda_ordinal(count, &job->ordinal) ||
        a->device(&job->device, job->ordinal))
        return false;
    return !a->capability(&job->major, &job->minor, job->device) &&
           (job->major > 5 || (job->major == 5 && job->minor >= 2));
}

static int pv_cuda_free_dispatch(pv_cuda_api *a, pv_cuda_job *job) {
    int rc = 0;
    if (job->end)
        rc |= a->drop_event(job->end);
    if (job->begin)
        rc |= a->drop_event(job->begin);
    if (job->y)
        rc |= a->release(job->y);
    if (job->x)
        rc |= a->release(job->x);
    if (job->hy)
        rc |= a->host_free(job->hy);
    if (job->hx)
        rc |= a->host_free(job->hx);
    job->end = NULL;
    job->begin = NULL;
    job->y = 0;
    job->x = 0;
    job->hy = NULL;
    job->hx = NULL;
    return rc;
}

static bool pv_cuda_close(pv_cuda_job *job) {
    pv_cuda_api *a = &job->api;
    int rc = pv_cuda_free_dispatch(a, job);
    if (job->module)
        rc |= a->unload(job->module);
    if (job->stream)
        rc |= a->stream_destroy(job->stream);
    if (job->context)
        rc |= a->destroy(job->context);
    if (a->lib)
        rc |= dlclose(a->lib);
    return !rc;
}

static bool pv_cuda_alloc_dispatch(pv_cuda_job *j, pv_cuda_inputs *p) {
    pv_cuda_api *a = &j->api;
    size_t bytes = (size_t)p->n * sizeof(float);
    if (a->host_alloc(&j->hx, bytes, 0) || a->host_alloc(&j->hy, bytes, 0))
        return false;
    memcpy(j->hx, p->x, bytes);
    memcpy(j->hy, p->y, bytes);
    return !a->alloc(&j->x, bytes) && !a->alloc(&j->y, bytes) &&
           !a->upload_async(j->x, j->hx, bytes, j->stream) &&
           !a->upload_async(j->y, j->hy, bytes, j->stream) && !a->event(&j->begin, 0) &&
           !a->event(&j->end, 0);
}

static bool pv_cuda_load(pv_cuda_job *j, pv_cuda_inputs *p) {
    pv_cuda_api *a = &j->api;
    return !a->create(&j->context, 0, j->device) && !a->stream_create(&j->stream, 0) &&
           !a->load(&j->module, p->ptx) && !a->entry(&j->kernel, j->module, p->entry) &&
           pv_cuda_alloc_dispatch(j, p);
}

static bool pv_cuda_execute(pv_cuda_job *j, pv_cuda_inputs *p) {
    pv_cuda_api *a = &j->api;
    size_t bytes = (size_t)p->n * sizeof(float);
    void *values[] = {&p->n, &p->a, &j->x, &j->y};
    void *params[4];
    for (unsigned i = 0; i < 4; ++i)
        params[i] = values[p->fields[i]];
    unsigned blocks = 1u + (p->n - 1u) / p->width;
    if (a->record(j->begin, j->stream) ||
        a->launch(j->kernel, blocks, 1, 1, p->width, 1, 1, 0, j->stream, params, NULL) ||
        a->record(j->end, j->stream) || a->download_async(j->hy, j->y, bytes, j->stream) ||
        a->stream_sync(j->stream) || a->elapsed(&j->elapsed, j->begin, j->end))
        return false;
    memcpy(p->y, j->hy, bytes);
    return true;
}

typedef struct {
    bool active;
    bool atexit_registered;
    pv_cuda_job job;
    const char *ptx;
} pv_cuda_cache;

static pv_cuda_cache pv_cuda_state = {0};

static void pv_cuda_shutdown(void) {
    if (!pv_cuda_state.active)
        return;
    (void)pv_cuda_close(&pv_cuda_state.job);
    bool reg = pv_cuda_state.atexit_registered;
    memset(&pv_cuda_state, 0, sizeof(pv_cuda_state));
    pv_cuda_state.atexit_registered = reg;
}

static bool pv_cuda_ready(void) {
    if (pv_cuda_state.active)
        return true;
    pv_cuda_job job = {0};
    bool available = pv_cuda_open(&job);
    return pv_cuda_close(&job) && available;
}

static bool pv_cuda_prepare_cache(const char *ptx, bool *reused) {
    *reused = false;
    int want_ord = 0;
    if (pv_cuda_state.active) {
        int count = 0;
        if (!pv_cuda_state.job.api.devices(&count) && pv_cuda_ordinal(count, &want_ord) &&
            want_ord == pv_cuda_state.job.ordinal) {
            if (pv_cuda_state.ptx == ptx && pv_cuda_state.job.module) {
                *reused = true;
                return true;
            }
            if (pv_cuda_state.job.module) {
                (void)pv_cuda_state.job.api.unload(pv_cuda_state.job.module);
                pv_cuda_state.job.module = NULL;
                pv_cuda_state.ptx = NULL;
            }
            if (!pv_cuda_state.job.api.load(&pv_cuda_state.job.module, ptx)) {
                pv_cuda_state.ptx = ptx;
                *reused = true;
                return true;
            }
        }
        pv_cuda_shutdown();
    }
    pv_cuda_job *j = &pv_cuda_state.job;
    memset(j, 0, sizeof(*j));
    if (!pv_cuda_open(j) || j->api.create(&j->context, 0, j->device) ||
        j->api.stream_create(&j->stream, 0) || j->api.load(&j->module, ptx)) {
        (void)pv_cuda_close(j);
        memset(j, 0, sizeof(*j));
        return false;
    }
    pv_cuda_state.active = true;
    pv_cuda_state.ptx = ptx;
    if (!pv_cuda_state.atexit_registered) {
        atexit(pv_cuda_shutdown);
        pv_cuda_state.atexit_registered = true;
    }
    return true;
}

static double pv_cuda_clock(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t))
        return -1;
    return (double)t.tv_sec * 1000.0 + (double)t.tv_nsec / 1000000.0;
}

static void pv_cuda_run(pv_cuda_inputs p, prpl_val_t x, prpl_val_t *y, int64_t n,
                        prpl_val_t receipt, int line) {
    if (!pv_gpu_buffers(x, *y, n))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_BUFFERS, line);
    p.n = (unsigned)n;
    double start = pv_cuda_clock();
    bool reused = false;
    int driver = 0, ordinal = 0, major = 0, minor = 0;
    float elapsed = 0.0f;
    if (n) {
        prpl_val_t copy = pv_clone(*y);
        prpl_arena_mark_t mark = prpl_arena_save();
        pv_gpu_stage(&p.x, &p.y, p.n, x, *y, line);
        bool done = pv_cuda_prepare_cache(p.ptx, &reused);
        if (done) {
            pv_cuda_job *j = &pv_cuda_state.job;
            done = !j->api.entry(&j->kernel, j->module, p.entry) && pv_cuda_alloc_dispatch(j, &p) &&
                   pv_cuda_execute(j, &p);
            done = !pv_cuda_free_dispatch(&j->api, j) && done;
            driver = j->driver;
            ordinal = j->ordinal;
            major = j->major;
            minor = j->minor;
            elapsed = j->elapsed;
        }
        if (!done) {
            pv_cuda_shutdown();
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_TRANSFER, line);
        }
        pv_gpu_write_back(copy, p.y, p.n);
        prpl_arena_rewind(mark);
        *y = copy;
    }
    pv_rec_set_mut(receipt.as.rec, "upload_bytes", pv_int(n * 8));
    pv_rec_set_mut(receipt.as.rec, "download_bytes", pv_int(n * 4));
    if (n) {
        pv_rec_set_mut(receipt.as.rec, "driver", pv_int(driver));
        pv_rec_set_mut(receipt.as.rec, "device", pv_int(ordinal));
        pv_rec_set_mut(receipt.as.rec, "compute_major", pv_int(major));
        pv_rec_set_mut(receipt.as.rec, "compute_minor", pv_int(minor));
        pv_rec_set_mut(receipt.as.rec, "reused", pv_bool(reused));
        pv_rec_set_mut(receipt.as.rec, "event_ms", pv_float(elapsed));
        pv_rec_set_mut(receipt.as.rec, "wall_ms", pv_float(pv_cuda_clock() - start));
    }
}
#endif

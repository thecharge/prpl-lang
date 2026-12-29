/* Linux AMD ROCm HIP dynamic loader. No ROCm headers or link-time dependency required.
 * Uses dlopen("libamdhip64.so"), async hipStream transfers, pinned hipHostMalloc staging,
 * wavefront size query, device ordinal selection, and persistent (device, stream, module) reuse. */
#if defined(PRPL_ENABLE_HIP) && defined(__linux__) && defined(__GLIBC__)
#define PRPL_HAS_HIP_LOADER 1
#include <dlfcn.h>
#include <limits.h>
#include <stdlib.h>
#include <time.h>

typedef void *pv_hip_ptr;
typedef struct ihipStream_t *pv_hip_stream;
typedef struct ihipModule_t *pv_hip_module;
typedef struct ihipModuleSymbol_t *pv_hip_function;
typedef struct ihipEvent_t *pv_hip_event;

#define PV_HIP_ATTR_WARP_SIZE 87

typedef struct {
    void *lib;
    int (*init)(unsigned);
    int (*version)(int *);
    int (*devices)(int *);
    int (*set_device)(int);
    int (*attr)(int *, int, int);
    int (*stream_create)(pv_hip_stream *);
    int (*stream_destroy)(pv_hip_stream);
    int (*stream_sync)(pv_hip_stream);
    int (*load)(pv_hip_module *, const void *);
    int (*unload)(pv_hip_module);
    int (*entry)(pv_hip_function *, pv_hip_module, const char *);
    int (*alloc)(pv_hip_ptr *, size_t);
    int (*release)(pv_hip_ptr);
    int (*host_alloc)(void **, size_t, unsigned);
    int (*host_free)(void *);
    int (*upload_async)(pv_hip_ptr, const void *, size_t, pv_hip_stream);
    int (*download_async)(void *, pv_hip_ptr, size_t, pv_hip_stream);
    int (*launch)(pv_hip_function, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned,
                  unsigned, pv_hip_stream, void **, void **);
    int (*event_create)(pv_hip_event *);
    int (*event_record)(pv_hip_event, pv_hip_stream);
    int (*event_elapsed)(float *, pv_hip_event, pv_hip_event);
    int (*event_destroy)(pv_hip_event);
} pv_hip_api;

static bool pv_hip_symbols(pv_hip_api *api) {
#define PRPL_HIP_FIND(member, symbol)                                                              \
    do {                                                                                           \
        void *address = dlsym(api->lib, symbol);                                                   \
        if (!address)                                                                              \
            return false;                                                                          \
        memcpy(&api->member, &address, sizeof(address));                                           \
    } while (0)
    PRPL_HIP_FIND(init, "hipInit");
    PRPL_HIP_FIND(version, "hipDriverGetVersion");
    PRPL_HIP_FIND(devices, "hipGetDeviceCount");
    PRPL_HIP_FIND(set_device, "hipSetDevice");
    PRPL_HIP_FIND(attr, "hipDeviceGetAttribute");
    PRPL_HIP_FIND(stream_create, "hipStreamCreate");
    PRPL_HIP_FIND(stream_destroy, "hipStreamDestroy");
    PRPL_HIP_FIND(stream_sync, "hipStreamSynchronize");
    PRPL_HIP_FIND(load, "hipModuleLoadData");
    PRPL_HIP_FIND(unload, "hipModuleUnload");
    PRPL_HIP_FIND(entry, "hipModuleGetFunction");
    PRPL_HIP_FIND(alloc, "hipMalloc");
    PRPL_HIP_FIND(release, "hipFree");
    PRPL_HIP_FIND(host_alloc, "hipHostMalloc");
    PRPL_HIP_FIND(host_free, "hipHostFree");
    PRPL_HIP_FIND(upload_async, "hipMemcpyHtoDAsync");
    PRPL_HIP_FIND(download_async, "hipMemcpyDtoHAsync");
    PRPL_HIP_FIND(launch, "hipModuleLaunchKernel");
    PRPL_HIP_FIND(event_create, "hipEventCreate");
    PRPL_HIP_FIND(event_record, "hipEventRecord");
    PRPL_HIP_FIND(event_elapsed, "hipEventElapsedTime");
    PRPL_HIP_FIND(event_destroy, "hipEventDestroy");
#undef PRPL_HIP_FIND
    return true;
}

static const char pv_hip_device_env[] = "PRPL_HIP_DEVICE";

static bool pv_hip_ordinal(int count, int *out) {
    const char *env = getenv(pv_hip_device_env);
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
    pv_hip_api api;
    int driver, device, wavefront;
    pv_hip_stream stream;
    pv_hip_module module;
    pv_hip_function kernel;
    pv_hip_event begin, end;
    pv_hip_ptr x, y;
    void *hx, *hy;
    float elapsed;
} pv_hip_job;

typedef struct {
    const char *image, *entry;
    unsigned width, n;
    unsigned fields[4];
    float a, *x, *y;
} pv_hip_inputs;

static bool pv_hip_open(pv_hip_job *job) {
    pv_hip_api *a = &job->api;
    a->lib = dlopen("libamdhip64.so", RTLD_NOW | RTLD_LOCAL);
    int count = 0;
    if (!a->lib || !pv_hip_symbols(a) || a->init(0) || a->version(&job->driver) ||
        job->driver < 50000000 || a->devices(&count) || !pv_hip_ordinal(count, &job->device) ||
        a->set_device(job->device) || a->attr(&job->wavefront, PV_HIP_ATTR_WARP_SIZE, job->device))
        return false;
    return job->wavefront == 32 || job->wavefront == 64;
}

static int pv_hip_free_dispatch(pv_hip_api *a, pv_hip_job *job) {
    int rc = 0;
    if (job->end)
        rc |= a->event_destroy(job->end);
    if (job->begin)
        rc |= a->event_destroy(job->begin);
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
    job->y = NULL;
    job->x = NULL;
    job->hy = NULL;
    job->hx = NULL;
    return rc;
}

static bool pv_hip_close(pv_hip_job *job) {
    pv_hip_api *a = &job->api;
    int rc = pv_hip_free_dispatch(a, job);
    if (job->module)
        rc |= a->unload(job->module);
    if (job->stream)
        rc |= a->stream_destroy(job->stream);
    if (a->lib)
        rc |= dlclose(a->lib);
    return !rc;
}

static bool pv_hip_alloc_dispatch(pv_hip_job *j, pv_hip_inputs *p) {
    pv_hip_api *a = &j->api;
    size_t bytes = (size_t)p->n * sizeof(float);
    if (a->host_alloc(&j->hx, bytes, 0) || a->host_alloc(&j->hy, bytes, 0))
        return false;
    memcpy(j->hx, p->x, bytes);
    memcpy(j->hy, p->y, bytes);
    return !a->alloc(&j->x, bytes) && !a->alloc(&j->y, bytes) &&
           !a->upload_async(j->x, j->hx, bytes, j->stream) &&
           !a->upload_async(j->y, j->hy, bytes, j->stream) && !a->event_create(&j->begin) &&
           !a->event_create(&j->end);
}

static bool pv_hip_execute(pv_hip_job *j, pv_hip_inputs *p) {
    pv_hip_api *a = &j->api;
    size_t bytes = (size_t)p->n * sizeof(float);
    void *values[] = {&p->n, &p->a, &j->x, &j->y};
    void *params[4];
    for (unsigned i = 0; i < 4; ++i)
        params[i] = values[p->fields[i]];
    unsigned blocks = 1u + (p->n - 1u) / p->width;
    if (a->event_record(j->begin, j->stream) ||
        a->launch(j->kernel, blocks, 1, 1, p->width, 1, 1, 0, j->stream, params, NULL) ||
        a->event_record(j->end, j->stream) || a->download_async(j->hy, j->y, bytes, j->stream) ||
        a->stream_sync(j->stream) || a->event_elapsed(&j->elapsed, j->begin, j->end))
        return false;
    memcpy(p->y, j->hy, bytes);
    return true;
}

typedef struct {
    bool active;
    bool atexit_registered;
    pv_hip_job job;
    const char *image;
} pv_hip_cache;

static pv_hip_cache pv_hip_state = {0};

static void pv_hip_shutdown(void) {
    if (!pv_hip_state.active)
        return;
    (void)pv_hip_close(&pv_hip_state.job);
    bool reg = pv_hip_state.atexit_registered;
    memset(&pv_hip_state, 0, sizeof(pv_hip_state));
    pv_hip_state.atexit_registered = reg;
}

static bool pv_hip_ready(void) {
    if (pv_hip_state.active)
        return true;
    pv_hip_job job = {0};
    bool available = pv_hip_open(&job);
    return pv_hip_close(&job) && available;
}

static bool pv_hip_prepare_cache(const char *image, bool *reused) {
    *reused = false;
    int want_ord = 0;
    if (pv_hip_state.active) {
        int count = 0;
        if (!pv_hip_state.job.api.devices(&count) && pv_hip_ordinal(count, &want_ord) &&
            want_ord == pv_hip_state.job.device) {
            if (pv_hip_state.image == image && pv_hip_state.job.module) {
                *reused = true;
                return true;
            }
            if (pv_hip_state.job.module) {
                (void)pv_hip_state.job.api.unload(pv_hip_state.job.module);
                pv_hip_state.job.module = NULL;
                pv_hip_state.image = NULL;
            }
            if (!pv_hip_state.job.api.load(&pv_hip_state.job.module, image)) {
                pv_hip_state.image = image;
                *reused = true;
                return true;
            }
        }
        pv_hip_shutdown();
    }
    pv_hip_job *j = &pv_hip_state.job;
    memset(j, 0, sizeof(*j));
    if (!pv_hip_open(j) || j->api.stream_create(&j->stream) || j->api.load(&j->module, image)) {
        (void)pv_hip_close(j);
        memset(j, 0, sizeof(*j));
        return false;
    }
    pv_hip_state.active = true;
    pv_hip_state.image = image;
    if (!pv_hip_state.atexit_registered) {
        atexit(pv_hip_shutdown);
        pv_hip_state.atexit_registered = true;
    }
    return true;
}

static double pv_hip_clock(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t))
        return -1;
    return (double)t.tv_sec * 1000.0 + (double)t.tv_nsec / 1000000.0;
}

static void pv_hip_run(pv_hip_inputs p, prpl_val_t x, prpl_val_t *y, int64_t n, prpl_val_t receipt,
                       int line) {
    if (!pv_gpu_buffers(x, *y, n))
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_BUFFERS, line);
    p.n = (unsigned)n;
    double start = pv_hip_clock();
    bool reused = false;
    int driver = 0, device = 0, wavefront = 0;
    float elapsed = 0.0f;
    if (n) {
        prpl_val_t copy = pv_clone(*y);
        prpl_arena_mark_t mark = prpl_arena_save();
        pv_gpu_stage(&p.x, &p.y, p.n, x, *y, line);
        bool done = pv_hip_prepare_cache(p.image, &reused);
        if (done) {
            pv_hip_job *j = &pv_hip_state.job;
            done = !j->api.entry(&j->kernel, j->module, p.entry) && pv_hip_alloc_dispatch(j, &p) &&
                   pv_hip_execute(j, &p);
            done = !pv_hip_free_dispatch(&j->api, j) && done;
            driver = j->driver;
            device = j->device;
            wavefront = j->wavefront;
            elapsed = j->elapsed;
        }
        if (!done) {
            pv_hip_shutdown();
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
        pv_rec_set_mut(receipt.as.rec, "device", pv_int(device));
        pv_rec_set_mut(receipt.as.rec, "wavefront_size", pv_int(wavefront));
        pv_rec_set_mut(receipt.as.rec, "reused", pv_bool(reused));
        pv_rec_set_mut(receipt.as.rec, "event_ms", pv_float(elapsed));
        pv_rec_set_mut(receipt.as.rec, "wall_ms", pv_float(pv_hip_clock() - start));
    }
}
#endif

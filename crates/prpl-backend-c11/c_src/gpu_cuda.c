/* Linux CUDA Driver API. This translation unit needs no toolkit headers or link dependency.
 * Acquire all module resources within one dispatch. Publish staged output only after cleanup. */
#if defined(PRPL_ENABLE_CUDA) && defined(__linux__) && defined(__GLIBC__)
#define PRPL_HAS_CUDA_LOADER 1
#include <dlfcn.h>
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
    int (*load)(pv_cu_module *, const void *);
    int (*unload)(pv_cu_module);
    int (*entry)(pv_cu_function *, pv_cu_module, const char *);
    int (*alloc)(pv_cu_ptr *, size_t);
    int (*release)(pv_cu_ptr);
    int (*upload)(pv_cu_ptr, const void *, size_t);
    int (*download)(void *, pv_cu_ptr, size_t);
    int (*launch)(pv_cu_function, unsigned, unsigned, unsigned, unsigned, unsigned, unsigned,
                  unsigned, pv_cu_stream, void **, void **);
    int (*sync)(void);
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
    PRPL_CUDA_FIND(load, "cuModuleLoadData");
    PRPL_CUDA_FIND(unload, "cuModuleUnload");
    PRPL_CUDA_FIND(entry, "cuModuleGetFunction");
    PRPL_CUDA_FIND(alloc, "cuMemAlloc_v2");
    PRPL_CUDA_FIND(release, "cuMemFree_v2");
    PRPL_CUDA_FIND(upload, "cuMemcpyHtoD_v2");
    PRPL_CUDA_FIND(download, "cuMemcpyDtoH_v2");
    PRPL_CUDA_FIND(launch, "cuLaunchKernel");
    PRPL_CUDA_FIND(sync, "cuCtxSynchronize");
    PRPL_CUDA_FIND(event, "cuEventCreate");
    PRPL_CUDA_FIND(record, "cuEventRecord");
    PRPL_CUDA_FIND(elapsed, "cuEventElapsedTime");
    PRPL_CUDA_FIND(drop_event, "cuEventDestroy_v2");
#undef PRPL_CUDA_FIND
    return true;
}

typedef struct {
    pv_cuda_api api;
    int driver, device, major, minor;
    pv_cu_context context;
    pv_cu_module module;
    pv_cu_function kernel;
    pv_cu_event begin, end;
    pv_cu_ptr x, y;
    float elapsed;
} pv_cuda_job;

static bool pv_cuda_open(pv_cuda_job *job) {
    pv_cuda_api *a = &job->api;
    a->lib = dlopen("libcuda.so.1", RTLD_NOW | RTLD_LOCAL);
    int count = 0;
    if (!a->lib || !pv_cuda_symbols(a) || a->init(0) || a->version(&job->driver) ||
        job->driver < 11000 || a->devices(&count) || count < 1 || a->device(&job->device, 0))
        return false;
    return !a->capability(&job->major, &job->minor, job->device) &&
           (job->major > 5 || (job->major == 5 && job->minor >= 2));
}

static bool pv_cuda_close(pv_cuda_job *job) {
    pv_cuda_api *a = &job->api;
    int rc = 0;
    if (job->end)
        rc |= a->drop_event(job->end);
    if (job->begin)
        rc |= a->drop_event(job->begin);
    if (job->y)
        rc |= a->release(job->y);
    if (job->x)
        rc |= a->release(job->x);
    if (job->module)
        rc |= a->unload(job->module);
    if (job->context)
        rc |= a->destroy(job->context);
    if (a->lib)
        rc |= dlclose(a->lib);
    return !rc;
}

static bool pv_cuda_ready(void) {
    pv_cuda_job job = {0};
    bool available = pv_cuda_open(&job);
    return pv_cuda_close(&job) && available;
}

typedef struct {
    const char *ptx, *entry;
    unsigned width, n;
    unsigned fields[4];
    float a, *x, *y;
} pv_cuda_inputs;

static bool pv_cuda_load(pv_cuda_job *j, pv_cuda_inputs *p) {
    pv_cuda_api *a = &j->api;
    size_t bytes = (size_t)p->n * sizeof(float);
    return !a->create(&j->context, 0, j->device) && !a->load(&j->module, p->ptx) &&
           !a->entry(&j->kernel, j->module, p->entry) && !a->alloc(&j->x, bytes) &&
           !a->alloc(&j->y, bytes) && !a->upload(j->x, p->x, bytes) &&
           !a->upload(j->y, p->y, bytes) && !a->event(&j->begin, 0) && !a->event(&j->end, 0);
}

static bool pv_cuda_execute(pv_cuda_job *j, pv_cuda_inputs *p) {
    pv_cuda_api *a = &j->api;
    void *values[] = {&p->n, &p->a, &j->x, &j->y};
    void *params[4];
    for (unsigned i = 0; i < 4; ++i)
        params[i] = values[p->fields[i]];
    unsigned blocks = 1u + (p->n - 1u) / p->width;
    if (a->record(j->begin, NULL) ||
        a->launch(j->kernel, blocks, 1, 1, p->width, 1, 1, 0, NULL, params, NULL))
        return false;
    int recorded = a->record(j->end, NULL);
    int synced = a->sync();
    if (recorded || synced || a->elapsed(&j->elapsed, j->begin, j->end))
        return false;
    return !a->download(p->y, j->y, (size_t)p->n * sizeof(float));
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
    pv_cuda_job job = {0};
    double start = pv_cuda_clock();
    if (n) {
        prpl_val_t copy = pv_clone(*y);
        prpl_arena_mark_t mark = prpl_arena_save();
        pv_gpu_stage(&p.x, &p.y, p.n, x, *y, line);
        bool done = pv_cuda_open(&job) && pv_cuda_load(&job, &p) && pv_cuda_execute(&job, &p);
        done = pv_cuda_close(&job) && done;
        if (!done)
            prpl_fault(PRPL_CODE_F002, PRPL_MSG_GPU_TRANSFER, line);
        for (unsigned i = 0; i < p.n; ++i)
            copy.as.list->items[i] = pv_float(p.y[i]);
        prpl_arena_rewind(mark);
        *y = copy;
    }
    pv_rec_set_mut(receipt.as.rec, "upload_bytes", pv_int(n * 8));
    pv_rec_set_mut(receipt.as.rec, "download_bytes", pv_int(n * 4));
    if (n) {
        pv_rec_set_mut(receipt.as.rec, "driver", pv_int(job.driver));
        pv_rec_set_mut(receipt.as.rec, "compute_major", pv_int(job.major));
        pv_rec_set_mut(receipt.as.rec, "compute_minor", pv_int(job.minor));
        pv_rec_set_mut(receipt.as.rec, "event_ms", pv_float(job.elapsed));
        pv_rec_set_mut(receipt.as.rec, "wall_ms", pv_float(pv_cuda_clock() - start));
    }
}
#endif

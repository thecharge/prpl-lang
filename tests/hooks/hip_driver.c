/* Credential-free AMD ROCm HIP ABI test double. No GPU or vendor library is used. */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int streams, modules, buffers, events, pinned, synced, active_device;
static char token, stream_token;
static const char *image;

static int fails(const char *action) {
    const char *phase = getenv("PRPL_TEST_HIP_FAILURE");
    return phase && !strcmp(action, phase);
}

static int device_count(void) {
    if (fails("empty"))
        return 0;
    const char *env = getenv("PRPL_TEST_HIP_DEVICE_COUNT");
    return (env && *env) ? atoi(env) : 1;
}

__attribute__((destructor)) static void audit(void) {
    assert(!streams && !modules && !buffers && !events && !pinned);
    fputs("hip driver resources released\n", stderr);
}

int hipInit(unsigned flags) {
    assert(flags == 0);
    return fails("initialize");
}
int hipDriverGetVersion(int *version) {
    *version = fails("version") ? 40500000 : 60241133;
    return 0;
}
int hipGetDeviceCount(int *count) {
    *count = device_count();
    return 0;
}
int hipSetDevice(int device) {
    assert(device >= 0 && device < device_count());
    active_device = device;
    return 0;
}
int hipDeviceGetAttribute(int *val, int attr, int device) {
    assert(attr == 87 && device == active_device);
    if (fails("wavefront")) {
        *val = 16;
        return 0;
    }
    const char *wf = getenv("PRPL_TEST_HIP_WAVEFRONT");
    *val = (wf && !strcmp(wf, "32")) ? 32 : 64;
    return 0;
}
int hipStreamCreate(void **stream) {
    if (fails("stream"))
        return 1;
    ++streams;
    *stream = &stream_token;
    return 0;
}
int hipStreamDestroy(void *stream) {
    assert(stream == &stream_token);
    --streams;
    return 0;
}
int hipStreamSynchronize(void *stream) {
    assert(stream == &stream_token);
    synced = 1;
    return fails("sync");
}
int hipModuleLoadData(void **module, const void *data) {
    assert(strstr(data, "__attribute__((global))"));
    if (fails("module"))
        return 1;
    image = data;
    ++modules;
    *module = &token;
    return 0;
}
int hipModuleUnload(void *module) {
    assert(module == &token);
    --modules;
    return 0;
}
int hipModuleGetFunction(void **function, void *module, const char *name) {
    assert(module == &token && modules);
    char decl[128];
    snprintf(decl, sizeof(decl), "void %s(", name);
    if (!strstr(image, decl) || fails("entry"))
        return 1;
    *function = &token;
    return 0;
}
int hipHostMalloc(void **ptr, size_t n, unsigned flags) {
    assert(!flags && n > 0);
    if (fails("host_alloc"))
        return 1;
    *ptr = malloc(n);
    assert(*ptr);
    ++pinned;
    return 0;
}
int hipHostFree(void *ptr) {
    free(ptr);
    --pinned;
    return 0;
}
int hipMalloc(void **ptr, size_t n) {
    if (buffers && fails("allocation"))
        return 1;
    *ptr = malloc(n);
    assert(*ptr && n > 0);
    ++buffers;
    return 0;
}
int hipFree(void *ptr) {
    free(ptr);
    --buffers;
    return 0;
}
int hipMemcpyHtoDAsync(void *dst, const void *src, size_t n, void *stream) {
    assert(buffers == 2 && stream == &stream_token);
    memcpy(dst, src, n);
    return fails("upload");
}
int hipMemcpyDtoHAsync(void *dst, void *src, size_t n, void *stream) {
    assert(stream == &stream_token);
    memcpy(dst, src, n);
    return fails("download");
}
int hipEventCreate(void **event) {
    if (events && fails("event"))
        return 1;
    *event = &token;
    ++events;
    return 0;
}
int hipEventDestroy(void *event) {
    assert(event == &token);
    --events;
    return 0;
}
int hipEventRecord(void *event, void *stream) {
    assert(event == &token && stream == &stream_token);
    return fails("record");
}
int hipEventElapsedTime(float *ms, void *a, void *b) {
    assert(a == &token && b == &token && synced);
    *ms = 0.25f;
    return fails("elapsed");
}
int hipModuleLaunchKernel(void *fn, unsigned blocks, unsigned gy, unsigned gz, unsigned width,
                          unsigned by, unsigned bz, unsigned shared, void *stream, void **args,
                          void **extra) {
    assert(fn == &token && gy == 1 && gz == 1 && width == 64 && by == 1 && bz == 1);
    assert(!shared && stream == &stream_token && !extra && events == 2 && buffers == 2);
    unsigned n = *(unsigned *)args[0];
    assert(n && blocks == (n + 63) / 64);
    int saxpy = strstr(image, "float a") != NULL;
    float *x = *(float **)args[1 + saxpy];
    float *y = *(float **)args[2 + saxpy];
    for (unsigned i = 0; i < n; ++i)
        y[i] = saxpy ? *(float *)args[1] * x[i] + y[i] : y[i] * x[i];
    synced = 0;
    return fails("launch");
}

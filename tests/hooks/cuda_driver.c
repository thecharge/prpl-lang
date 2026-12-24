/* Credential-free CUDA ABI test double. No device or vendor library is used. */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef unsigned long long address;
static int contexts, modules, buffers, events, synced;
static char token;
static const char *image;
static int fails(const char *action) {
    const char *phase = getenv("PRPL_TEST_DRIVER_FAILURE");
    return phase && !strcmp(action, phase);
}

__attribute__((destructor)) static void audit(void) {
    assert(!contexts && !modules && !buffers && !events);
    fputs("driver resources released\n", stderr);
}

int cuInit(unsigned f) {
    assert(f == 0);
    return fails("initialize");
}
int cuDriverGetVersion(int *v) {
    *v = fails("version") ? 10020 : 12060;
    return 0;
}
int cuDeviceGetCount(int *n) {
    *n = fails("empty") ? 0 : 1;
    return 0;
}
int cuDeviceGet(int *device, int index) {
    assert(!index);
    *device = 3;
    return 0;
}
int cuDeviceComputeCapability(int *major, int *minor, int device) {
    assert(device == 3);
    *major = fails("compute") ? 5 : 8;
    *minor = 0;
    return 0;
}
int cuCtxCreate_v2(void **ctx, unsigned flags, int device) {
    assert(!flags && device == 3 && !contexts);
    ++contexts;
    *ctx = &token;
    return 0;
}
int cuCtxDestroy_v2(void *ctx) {
    assert(ctx == &token && !modules && !buffers && !events);
    --contexts;
    return 0;
}
int cuModuleLoadData(void **module, const void *data) {
    assert(contexts && strstr(data, ".version 7.0\n.target sm_52"));
    if (fails("module"))
        return 1;
    image = data;
    ++modules;
    *module = &token;
    return 0;
}
int cuModuleUnload(void *module) {
    assert(module == &token);
    --modules;
    return 0;
}
int cuModuleGetFunction(void **function, void *module, const char *name) {
    assert(module == &token && modules);
    char decl[100];
    snprintf(decl, sizeof(decl), ".visible .entry %s(", name);
    if (!strstr(image, decl) || fails("entry"))
        return 1;
    *function = &token;
    return 0;
}
int cuMemAlloc_v2(address *p, size_t n) {
    if (buffers && fails("allocation"))
        return 1;
    *p = (address)(uintptr_t)malloc(n);
    assert(*p && n > 0);
    ++buffers;
    return 0;
}
int cuMemFree_v2(address p) {
    free((void *)(uintptr_t)p);
    --buffers;
    return 0;
}
int cuMemcpyHtoD_v2(address p, const void *src, size_t n) {
    assert(buffers == 2);
    memcpy((void *)(uintptr_t)p, src, n);
    return fails("upload");
}
int cuMemcpyDtoH_v2(void *dst, address p, size_t n) {
    assert(synced);
    memcpy(dst, (void *)(uintptr_t)p, n);
    return fails("download");
}
int cuEventCreate(void **event, unsigned flags) {
    assert(!flags);
    if (events && fails("event"))
        return 1;
    *event = &token;
    ++events;
    return 0;
}
int cuEventDestroy_v2(void *event) {
    assert(event == &token);
    --events;
    return 0;
}
int cuEventRecord(void *event, void *stream) {
    assert(event == &token && !stream);
    return fails("record");
}
int cuEventElapsedTime(float *ms, void *a, void *b) {
    assert(a == &token && b == &token && synced);
    *ms = 0.125f;
    return fails("elapsed");
}
int cuCtxSynchronize(void) {
    synced = 1;
    return fails("sync");
}
int cuLaunchKernel(void *fn, unsigned blocks, unsigned gy, unsigned gz, unsigned width, unsigned by,
                   unsigned bz, unsigned shared, void *stream, void **args, void **extra) {
    assert(fn == &token && gy == 1 && gz == 1 && width == 64 && by == 1 && bz == 1);
    assert(!shared && !stream && !extra && events == 2 && buffers == 2);
    unsigned n = *(unsigned *)args[0];
    assert(n && blocks == (n + 63) / 64);
    int saxpy = strstr(image, ".param .f32 a") != NULL;
    float *x = (float *)(uintptr_t) * (address *)args[1 + saxpy];
    float *y = (float *)(uintptr_t) * (address *)args[2 + saxpy];
    for (unsigned i = 0; i < n; ++i)
        y[i] = saxpy ? *(float *)args[1] * x[i] + y[i] : y[i] * x[i];
    synced = 0;
    return fails("launch");
}

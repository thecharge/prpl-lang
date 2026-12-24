/* Keep the driver resident while retrying. Its resource counters survive each dispatch. */
#define main prpl_program
#include "cuda.c"
#undef main
#include <assert.h>

static bool attempt(const char *entry, float *out) {
    float x[] = {1, 2, 3};
    float y[] = {10, 20, 30};
    pv_cuda_inputs p = {.ptx = ".version 7.0\n.target sm_52\n.visible .entry scale(.param .f32 a)",
                        .entry = entry,
                        .width = 64,
                        .n = 3,
                        .fields = {0, 1, 2, 3},
                        .a = 2,
                        .x = x,
                        .y = y};
    pv_cuda_job job = {0};
    bool ok = pv_cuda_open(&job) && pv_cuda_load(&job, &p) && pv_cuda_execute(&job, &p);
    if (!pv_cuda_close(&job) || !ok)
        return false;
    memcpy(out, y, sizeof(y));
    return true;
}

int main(void) {
    float output[] = {-1, -2, -3};
    const float expected[] = {12, 24, 36};
    const float untouched[] = {-1, -2, -3};
    void *lib = dlopen("libcuda.so.1", RTLD_NOW | RTLD_LOCAL);
    assert(lib);
    assert(!attempt("not_scale", output));
    assert(!memcmp(output, untouched, sizeof(output)));
    const char *failures[] = {"allocation", "launch", "download"};
    for (unsigned i = 0; i < 3; ++i) {
        memcpy(output, untouched, sizeof(output));
        assert(!setenv("PRPL_TEST_DRIVER_FAILURE", failures[i], 1));
        assert(!attempt("scale", output));
        assert(!memcmp(output, untouched, sizeof(output)));
        assert(!unsetenv("PRPL_TEST_DRIVER_FAILURE"));
        assert(attempt("scale", output));
        assert(!memcmp(output, expected, sizeof(output)));
    }
    assert(!dlclose(lib));
    puts("retry passed");
    return 0;
}

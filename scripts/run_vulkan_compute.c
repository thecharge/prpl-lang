/* Execute validated PRPL SPIR-V on a compute device. Inputs match the VM fixtures. */
#include "prpl_vk.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    uint32_t count;
    float a;
} PushParams;

static uint32_t *read_shader(const char *path, size_t *size) {
    FILE *file = fopen(path, "rb");
    if (!file)
        return NULL;
    long bytes = fseek(file, 0, SEEK_END) == 0 ? ftell(file) : -1;
    uint32_t *code = NULL;
    if (bytes > 0 && bytes % 4 == 0 && fseek(file, 0, SEEK_SET) == 0) {
        *size = (size_t)bytes;
        code = malloc(*size);
        if (code && fread(code, 1, *size, file) != *size) {
            free(code);
            code = NULL;
        }
    }
    fclose(file);
    return code;
}

static int read_params(int argc, char **argv, PushParams *params, int *saxpy_mode) {
    if (argc < 4) {
        fprintf(stderr, "Usage: %s <shader.spv> <entry_name> <count> [saxpy_f32 <a>]\n", argv[0]);
        return 2;
    }
    char *end;
    unsigned long requested = strtoul(argv[3], &end, 10);
    if (*end || requested == 0 || requested > 4096)
        return 2;
    params->count = (uint32_t)requested;
    *saxpy_mode = (argc == 6 && strcmp(argv[4], "saxpy_f32") == 0);
    if (argc != 4 && !*saxpy_mode)
        return 2;
    params->a = *saxpy_mode ? strtof(argv[5], &end) : 0.0f;
    if (*saxpy_mode && (end == argv[5] || *end))
        return 2;
    return 0;
}

static void show_id(const uint8_t *uuid) {
    for (size_t i = 0; i < VK_UUID_SIZE; ++i)
        printf("%02x", (unsigned)uuid[i]);
}

static void describe(void *context, const prpl_vk_device *id) {
    (void)context;
    printf("name=%s type=%d arch=%08x:%08x driver=%u available=%u i64=%u device_uuid=", id->name,
           (int)id->type, id->vendor, id->architecture, id->version, (unsigned)id->available,
           (unsigned)id->int64);
    show_id(id->device);
    printf(" driver_uuid=");
    show_id(id->driver);
    putchar('\n');
}

static void select_device(void *context, const prpl_vk_device *id) {
    prpl_vk_device *chosen = context;
    if (!chosen->available && id->available)
        *chosen = *id;
}

static bool retain(void *context) {
    bool *pinned = context;
    if (*pinned)
        return false;
    return *pinned = true;
}

static void release(void *context) { *(bool *)context = false; }

static int execute(prpl_vk_kernel *kernel, PushParams pc) {
    bool pinned = false;
    float x[4096], y[4096];
    int64_t a[4096], b[4096];
    bool saxpy = kernel->kind == PRPL_VK_F32_SAXPY;
    for (uint32_t i = 0; i < pc.count; ++i) {
        x[i] = (float)(i + 1);
        y[i] = 1;
        a[i] = (int64_t)i + 1;
    }
    prpl_vk_host h = {
        &pinned,  retain, release, saxpy ? (void *)x : (void *)a, saxpy ? (void *)y : (void *)b,
        pc.count, pc.a};
    if (!prpl_vk_devices(select_device, &kernel->target.device))
        return 1;
    prpl_vk_session *owner = prpl_vk_open(&kernel->target.device, 1024 * 1024);
    if (!owner)
        return 1;
    fprintf(stderr, "Vulkan device: %s\n", kernel->target.device.name);
    bool ok = prpl_vk_submit(owner, kernel, h) && pinned &&
              prpl_vk_wait(owner, false, UINT64_MAX) == PRPL_VK_DONE;
    if (!prpl_vk_close(owner) || !ok || pinned)
        return 1;
    for (uint32_t i = 0; i < pc.count; ++i) {
        if (saxpy)
            printf("%.1f\n", (double)y[i]);
        else
            printf("%lld\n", (long long)b[i]);
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "--devices"))
        return !prpl_vk_devices(describe, NULL);
    PushParams pc;
    int saxpy;
    if (read_params(argc, argv, &pc, &saxpy))
        return 2;
    prpl_vk_kernel kernel = {.entry = argv[2],
                             .kind = saxpy ? PRPL_VK_F32_SAXPY : PRPL_VK_I64_AFFINE,
                             .target.compiler = "one-shot"};
    uint32_t *words = read_shader(argv[1], &kernel.bytes);
    if (!words)
        return 2;
    kernel.words = words;
    int result = execute(&kernel, pc);
    free(words);
    return result;
}

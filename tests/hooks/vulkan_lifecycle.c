/* Real Lavapipe commands. Only the explicitly selected failures bypass the driver. */
#include "prpl_vk.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int buffers, allocations, fences;
static bool fail_second, reject_queue, timeout;

#define REAL(name) extern __typeof__(name) __real_##name
REAL(vkCreateBuffer);
REAL(vkDestroyBuffer);
REAL(vkAllocateMemory);
REAL(vkFreeMemory);
REAL(vkCreateFence);
REAL(vkDestroyFence);
REAL(vkQueueSubmit);
REAL(vkWaitForFences);

VkResult __wrap_vkCreateBuffer(VkDevice d, const VkBufferCreateInfo *info,
                               const VkAllocationCallbacks *a, VkBuffer *b) {
    VkResult r = __real_vkCreateBuffer(d, info, a, b);
    buffers += r == VK_SUCCESS;
    return r;
}

void __wrap_vkDestroyBuffer(VkDevice d, VkBuffer b, const VkAllocationCallbacks *a) {
    if (b)
        --buffers;
    __real_vkDestroyBuffer(d, b, a);
}

VkResult __wrap_vkAllocateMemory(VkDevice d, const VkMemoryAllocateInfo *info,
                                 const VkAllocationCallbacks *a, VkDeviceMemory *m) {
    if (fail_second && allocations == 1) {
        memset(m, 0x55, sizeof(*m));
        return VK_ERROR_OUT_OF_DEVICE_MEMORY;
    }
    VkResult r = __real_vkAllocateMemory(d, info, a, m);
    allocations += r == VK_SUCCESS;
    return r;
}

void __wrap_vkFreeMemory(VkDevice d, VkDeviceMemory m, const VkAllocationCallbacks *a) {
    if (m)
        --allocations;
    __real_vkFreeMemory(d, m, a);
}

VkResult __wrap_vkCreateFence(VkDevice d, const VkFenceCreateInfo *info,
                              const VkAllocationCallbacks *a, VkFence *f) {
    VkResult r = __real_vkCreateFence(d, info, a, f);
    fences += r == VK_SUCCESS;
    return r;
}

void __wrap_vkDestroyFence(VkDevice d, VkFence f, const VkAllocationCallbacks *a) {
    if (f)
        --fences;
    __real_vkDestroyFence(d, f, a);
}

VkResult __wrap_vkQueueSubmit(VkQueue q, uint32_t n, const VkSubmitInfo *info, VkFence f) {
    if (reject_queue)
        return VK_ERROR_OUT_OF_HOST_MEMORY;
    return __real_vkQueueSubmit(q, n, info, f);
}

VkResult __wrap_vkWaitForFences(VkDevice d, uint32_t n, const VkFence *f, VkBool32 all,
                                uint64_t ns) {
    if (timeout) {
        timeout = false;
        return VK_TIMEOUT;
    }
    return __real_vkWaitForFences(d, n, f, all, ns);
}

enum { N = 65 };
typedef struct {
    float x[N], y[N + 1];
    unsigned pins, drops;
    bool refuse;
} owner;

static bool retain(void *context) {
    owner *o = context;
    if (o->refuse)
        return false;
    assert(o->pins == o->drops);
    ++o->pins;
    return true;
}

static void release(void *context) {
    owner *o = context;
    assert(o->pins == o->drops + 1);
    ++o->drops;
}

static prpl_vk_host inputs(owner *o) {
    for (unsigned i = 0; i < N; ++i) {
        o->x[i] = (float)i + 1;
        o->y[i] = 1;
    }
    o->y[N] = -711;
    return (prpl_vk_host){o, retain, release, o->x, o->y, N, 2};
}

static void idle(prpl_vk_session *s, const owner *o) {
    prpl_vk_usage m = prpl_vk_meter(s);
    assert(!m.bytes && !m.buffers && !m.fences && !m.pins);
    assert(!buffers && !allocations && !fences && o->pins == o->drops);
}

static void output(const owner *o, bool valid) {
    for (unsigned i = 0; i < N; ++i) {
        assert(o->x[i] == (float)i + 1);
        assert(o->y[i] == (valid ? (float)(2 * i + 3) : 1));
    }
    assert(o->y[N] == -711);
}

static void run(prpl_vk_session *s, prpl_vk_kernel k, owner *o) {
    prpl_vk_host h = inputs(o);
    assert(prpl_vk_submit(s, &k, h));
    assert(!prpl_vk_submit(s, &k, h));
    assert(prpl_vk_wait(s, false, UINT64_MAX) == PRPL_VK_DONE);
    assert(prpl_vk_wait(s, false, 0) == PRPL_VK_ERROR);
    idle(s, o);
    output(o, true);
}

static void cancel(prpl_vk_session *s, prpl_vk_kernel k, owner *o) {
    assert(prpl_vk_submit(s, &k, inputs(o)));
    timeout = true;
    assert(prpl_vk_wait(s, true, 0) == PRPL_VK_PENDING);
    output(o, false);
    assert(buffers == 2 && allocations == 2 && fences == 1 && o->pins == o->drops + 1);
    prpl_vk_usage m = prpl_vk_meter(s);
    assert(m.buffers == 2 && m.bytes >= 8 * N && m.fences == 1 && m.pins == 1);
    assert(prpl_vk_wait(s, false, UINT64_MAX) == PRPL_VK_CANCELLED);
    idle(s, o);
    output(o, false);
    assert(!prpl_vk_last_count(s, &k.target));
}

static void failures(prpl_vk_session *s, prpl_vk_kernel k, owner *o) {
    prpl_vk_host h = inputs(o);
    h.y = o->x + 1;
    assert(!prpl_vk_submit(s, &k, h));
    h.y = o->y;
    o->refuse = true;
    assert(!prpl_vk_submit(s, &k, h));
    o->refuse = false;
    assert(!o->pins);
    fail_second = true;
    assert(!prpl_vk_submit(s, &k, h));
    fail_second = false;
    idle(s, o);
    reject_queue = true;
    assert(!prpl_vk_submit(s, &k, h));
    reject_queue = false;
    idle(s, o);
    output(o, false);
    run(s, k, o);
    cancel(s, k, o);
    run(s, k, o);
}

static void identities(prpl_vk_session *s, prpl_vk_kernel k, owner *o) {
    assert(prpl_vk_last_count(s, &k.target) == N);
    uint64_t builds = prpl_vk_meter(s).builds;
    assert(builds == 1 && prpl_vk_meter(s).hits == 3);
    k.target.compiler[0] = 'B';
    run(s, k, o);
    assert(prpl_vk_meter(s).builds == ++builds);
    for (int i = 0; i < 5; ++i) {
        prpl_vk_kernel changed = k;
        switch (i) {
        case 0:
            changed.target.device.version ^= 1;
            break;
        case 1:
            changed.target.device.driver[0] ^= 1;
            break;
        case 2:
            changed.target.device.architecture ^= 1;
            break;
        case 3:
            changed.target.device.device[0] ^= 1;
            break;
        default:
            changed.target.firmware[0] = '2';
        }
        assert(!prpl_vk_last_count(s, &changed.target));
        assert(!prpl_vk_last_count(s, &k.target));
        if (i < 4) {
            assert(!prpl_vk_open(&changed.target.device, 65536));
            assert(!prpl_vk_submit(s, &changed, inputs(o)));
            idle(s, o);
        } else
            k = changed;
        run(s, k, o);
        assert(prpl_vk_meter(s).builds == ++builds);
        assert(prpl_vk_last_count(s, &k.target) == N);
    }
    k.target.firmware[0] = 0;
    run(s, k, o);
    run(s, k, o);
    assert(prpl_vk_meter(s).builds == builds + 2 && !prpl_vk_last_count(s, &k.target));
}

static void choose(void *context, const prpl_vk_device *id) {
    assert(id->type == VK_PHYSICAL_DEVICE_TYPE_CPU && id->available);
    *(prpl_vk_device *)context = *id;
}

static void limits(prpl_vk_session *s, prpl_vk_kernel k, owner *o) {
    uint64_t budget = prpl_vk_meter(s).peak;
    assert(budget >= 8 * N);
    prpl_vk_session *small = prpl_vk_open(&k.target.device, budget - 1);
    assert(small);
    assert(!prpl_vk_submit(small, &k, inputs(o)));
    idle(small, o);
    assert(prpl_vk_meter(small).peak < budget);
    prpl_vk_host h = inputs(o);
    h.count = 1;
    assert(prpl_vk_submit(small, &k, h));
    owner other = {0};
    assert(prpl_vk_submit(s, &k, inputs(&other)));
    assert(buffers == 4 && allocations == 4 && fences == 2);
    assert(prpl_vk_wait(small, false, UINT64_MAX) == PRPL_VK_DONE);
    assert(o->y[0] == 3 && o->y[1] == 1);
    assert(prpl_vk_close(small));
    timeout = true;
    assert(!prpl_vk_close(s));
    assert(other.pins == other.drops + 1 && buffers == 2 && allocations == 2 && fences == 1);
    assert(prpl_vk_close(s));
    assert(other.pins == other.drops && !buffers && !allocations && !fences);
    output(&other, false);
}

int main(void) {
    prpl_vk_kernel k = {.entry = "saxpy",
                        .kind = PRPL_VK_F32_SAXPY,
                        .target = {.compiler = "A", .firmware = "1-fixture"}};
    assert(prpl_vk_devices(choose, &k.target.device));
    FILE *f = fopen("/spv/saxpy.spv", "rb");
    assert(f && !fseek(f, 0, SEEK_END));
    long length = ftell(f);
    assert(length > 0);
    rewind(f);
    k.bytes = (size_t)length;
    uint32_t *words = malloc(k.bytes);
    assert(words && fread(words, 1, k.bytes, f) == k.bytes);
    fclose(f);
    k.words = words;
    owner o = {0};
    prpl_vk_session *s = prpl_vk_open(&k.target.device, 65536);
    assert(s);
    failures(s, k, &o);
    identities(s, k, &o);
    limits(s, k, &o);
    assert(o.pins == o.drops);
    printf("Vulkan lifecycle passed with %u balanced leases on the first owner\n", o.pins);
    free(words);
}

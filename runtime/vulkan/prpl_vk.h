/* Vulkan 1.1 compute adapter for validated PRPL SPIR-V. Single foreground
 * owner per session. Do not reenter from callbacks. A session owns one
 * compute queue, one cached pipeline and at most one submitted frame. */
#ifndef PRPL_VK_H
#define PRPL_VK_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <vulkan/vulkan.h>

typedef struct {
    uint8_t device[VK_UUID_SIZE], driver[VK_UUID_SIZE];
    uint32_t version, vendor, architecture;
    VkPhysicalDeviceType type;
    char name[VK_MAX_PHYSICAL_DEVICE_NAME_SIZE];
    bool available, int64;
} prpl_vk_device;

typedef struct {
    prpl_vk_device device;
    /* Use full build identifiers. An empty firmware identity disables reuse. */
    char compiler[128], firmware[128];
} prpl_vk_target;

typedef enum { PRPL_VK_I64_AFFINE, PRPL_VK_F32_SAXPY, PRPL_VK_F32_BINARY } prpl_vk_kind;

typedef struct {
    const uint32_t *words;
    size_t bytes;
    const char *entry;
    prpl_vk_kind kind;
    prpl_vk_target target;
} prpl_vk_kernel;

/* Pin both ranges until release. A successful retain prevents moves, writes
 * and deallocation. The adapter alone may publish y after a successful wait.
 * Copies use coherent storage buffers, no direct DMA from the caller. */
typedef struct {
    void *owner;
    bool (*retain)(void *);
    void (*release)(void *);
    const void *x;
    void *y;
    uint32_t count;
    float scale;
} prpl_vk_host;

typedef struct {
    uint64_t bytes, peak, builds, hits, buffers, fences, pins;
} prpl_vk_usage;

typedef struct prpl_vk_session prpl_vk_session;
typedef enum { PRPL_VK_ERROR, PRPL_VK_DONE, PRPL_VK_PENDING, PRPL_VK_CANCELLED } prpl_vk_status;

/* Return false on loader failure. A successful empty enumeration is allowed.
 * Availability means a compute queue and the required API version were found.
 * Opening a device checks actual creation and the requested storage budget. */
bool prpl_vk_devices(void (*visit)(void *, const prpl_vk_device *), void *context);
bool prpl_vk_compatible(const prpl_vk_target *saved, const prpl_vk_target *actual);
prpl_vk_session *prpl_vk_open(const prpl_vk_device *requested, uint64_t storage_budget);
prpl_vk_usage prpl_vk_meter(const prpl_vk_session *session);
/* Return the most recent successful dispatch size for this exact target.
 * A changed identity invalidates the record. No application data is retained. */
uint32_t prpl_vk_last_count(prpl_vk_session *session, const prpl_vk_target *current);
bool prpl_vk_submit(prpl_vk_session *session, const prpl_vk_kernel *kernel, prpl_vk_host host);
/* Cancellation suppresses publication and drains submitted work. On PENDING
 * the session still owns the pin. Retry wait or close before reusing data. */
prpl_vk_status prpl_vk_wait(prpl_vk_session *session, bool cancel, uint64_t timeout_ns);
/* False keeps the session and pin alive for a later drain attempt. */
bool prpl_vk_close(prpl_vk_session *session);
#endif

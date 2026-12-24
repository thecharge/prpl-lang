/* One in-flight job per owner. All paths return through job or session cleanup. */
#include "prpl_vk.h"
#include <stdlib.h>
#include <string.h>

#define VK_TRY(call)                                                                               \
    do {                                                                                           \
        if ((call) != VK_SUCCESS)                                                                  \
            return false;                                                                          \
    } while (0)

/* Failed creation may leave the output handle undefined. */
#define VK_CREATE(handle, call)                                                                    \
    do {                                                                                           \
        if ((call) != VK_SUCCESS) {                                                                \
            (handle) = VK_NULL_HANDLE;                                                             \
            return false;                                                                          \
        }                                                                                          \
    } while (0)

typedef struct {
    uint32_t count;
    float a;
} PushParams;

typedef struct {
    VkBuffer bufs[2];
    VkDeviceMemory mems[2];
    VkDescriptorPool dpool;
    VkCommandPool cmdpool;
    VkFence fence;
    VkDeviceSize bytes;
    prpl_vk_host host;
    bool pinned, submitted, cancel;
} job;

typedef struct {
    VkPipeline pipe;
    prpl_vk_target key;
    char entry[256];
    prpl_vk_kind kind;
    uint32_t *words;
    size_t bytes;
} program;

struct prpl_vk_session {
    VkInstance inst;
    VkPhysicalDevice phys;
    prpl_vk_device device;
    VkDevice dev;
    VkQueue queue;
    uint32_t family;
    VkDescriptorSetLayout dsl;
    VkPipelineLayout layout;
    uint64_t budget;
    prpl_vk_usage usage;
    uint32_t last_count;
    program cached;
    job active;
    bool lost;
};

static uint32_t find_mem_type(VkPhysicalDevice phys, uint32_t type_bits,
                              VkMemoryPropertyFlags props) {
    VkPhysicalDeviceMemoryProperties mp;
    vkGetPhysicalDeviceMemoryProperties(phys, &mp);
    for (uint32_t i = 0; i < mp.memoryTypeCount; ++i) {
        if ((type_bits & (1u << i)) && (mp.memoryTypes[i].propertyFlags & props) == props) {
            return i;
        }
    }
    return UINT32_MAX;
}

static uint32_t find_compute_queue(VkPhysicalDevice phys) {
    uint32_t qf_cnt = 0;
    vkGetPhysicalDeviceQueueFamilyProperties(phys, &qf_cnt, NULL);
    VkQueueFamilyProperties *qfs = (VkQueueFamilyProperties *)calloc(qf_cnt, sizeof(*qfs));
    if (!qfs)
        return UINT32_MAX;
    vkGetPhysicalDeviceQueueFamilyProperties(phys, &qf_cnt, qfs);
    uint32_t compute_qf = UINT32_MAX;
    for (uint32_t i = 0; i < qf_cnt; ++i) {
        if (qfs[i].queueFlags & VK_QUEUE_COMPUTE_BIT) {
            compute_qf = i;
            break;
        }
    }
    free(qfs);
    return compute_qf;
}

static bool instance(VkInstance *inst) {
    VkApplicationInfo app = {
        .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
        .pApplicationName = "prpl-compute",
        .apiVersion = VK_API_VERSION_1_1,
    };
    VkInstanceCreateInfo ici = {
        .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
        .pApplicationInfo = &app,
    };
    VK_CREATE(*inst, vkCreateInstance(&ici, NULL, inst));
    return true;
}

static prpl_vk_device describe(VkPhysicalDevice phys) {
    VkPhysicalDeviceProperties props;
    VkPhysicalDeviceFeatures features;
    vkGetPhysicalDeviceProperties(phys, &props);
    vkGetPhysicalDeviceFeatures(phys, &features);
    prpl_vk_device id = {.version = props.driverVersion,
                         .vendor = props.vendorID,
                         .architecture = props.deviceID,
                         .type = props.deviceType,
                         .int64 = features.shaderInt64 == VK_TRUE};
    memcpy(id.name, props.deviceName, sizeof(id.name));
    if (props.apiVersion >= VK_API_VERSION_1_1) {
        VkPhysicalDeviceIDProperties uuid = {.sType =
                                                 VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ID_PROPERTIES};
        VkPhysicalDeviceProperties2 info = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                                            .pNext = &uuid};
        vkGetPhysicalDeviceProperties2(phys, &info);
        memcpy(id.device, uuid.deviceUUID, VK_UUID_SIZE);
        memcpy(id.driver, uuid.driverUUID, VK_UUID_SIZE);
        id.available = find_compute_queue(phys) != UINT32_MAX;
    }
    return id;
}

static bool same_device(const prpl_vk_device *a, const prpl_vk_device *b) {
    return a->available && b->available && a->type == b->type && a->vendor == b->vendor &&
           a->architecture == b->architecture && a->version == b->version && a->int64 == b->int64 &&
           !memcmp(a->device, b->device, VK_UUID_SIZE) &&
           !memcmp(a->driver, b->driver, VK_UUID_SIZE);
}

static bool valid_target(const prpl_vk_target *t) {
    return t && t->compiler[0] && memchr(t->compiler, 0, sizeof(t->compiler)) &&
           memchr(t->firmware, 0, sizeof(t->firmware));
}

bool prpl_vk_compatible(const prpl_vk_target *saved, const prpl_vk_target *actual) {
    return valid_target(saved) && valid_target(actual) && saved->firmware[0] &&
           same_device(&saved->device, &actual->device) &&
           !strcmp(saved->compiler, actual->compiler) && !strcmp(saved->firmware, actual->firmware);
}

typedef void (*visitor)(void *, const prpl_vk_device *);

static bool enumerate(VkInstance inst, visitor visit, void *ctx, prpl_vk_session *s) {
    uint32_t count = 0;
    VK_TRY(vkEnumeratePhysicalDevices(inst, &count, NULL));
    if (!count)
        return true;
    VkPhysicalDevice *devices = calloc(count, sizeof(*devices));
    if (!devices)
        return false;
    bool ok = vkEnumeratePhysicalDevices(inst, &count, devices) == VK_SUCCESS;
    for (uint32_t i = 0; ok && i < count; ++i) {
        prpl_vk_device id = describe(devices[i]);
        if (visit)
            visit(ctx, &id);
        if (s && same_device(&s->device, &id)) {
            if (s->phys)
                ok = false;
            s->phys = devices[i];
        }
    }
    free(devices);
    return ok;
}

bool prpl_vk_devices(visitor visit, void *context) {
    VkInstance inst;
    if (!visit || !instance(&inst))
        return false;
    bool ok = enumerate(inst, visit, context, NULL);
    vkDestroyInstance(inst, NULL);
    return ok;
}

static bool open_device(prpl_vk_session *s) {
    uint32_t compute_qf = s->family = find_compute_queue(s->phys);
    if (compute_qf == UINT32_MAX)
        return false;
    float prio = 1.0f;
    VkDeviceQueueCreateInfo qci = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
        .queueFamilyIndex = compute_qf,
        .queueCount = 1,
        .pQueuePriorities = &prio,
    };
    VkPhysicalDeviceFeatures feats;
    memset(&feats, 0, sizeof(feats));
    if (s->device.int64)
        feats.shaderInt64 = VK_TRUE;
    VkDeviceCreateInfo dci = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
        .queueCreateInfoCount = 1,
        .pQueueCreateInfos = &qci,
        .pEnabledFeatures = &feats,
    };
    VK_CREATE(s->dev, vkCreateDevice(s->phys, &dci, NULL, &s->dev));
    vkGetDeviceQueue(s->dev, compute_qf, 0, &s->queue);
    VkDevice dev = s->dev;
    VkDescriptorSetLayoutBinding bindings[2] = {
        {0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, NULL},
        {1, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, NULL},
    };
    VkDescriptorSetLayoutCreateInfo dslci = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
        .bindingCount = 2,
        .pBindings = bindings,
    };
    VK_CREATE(s->dsl, vkCreateDescriptorSetLayout(dev, &dslci, NULL, &s->dsl));

    VkPushConstantRange pcr = {
        .stageFlags = VK_SHADER_STAGE_COMPUTE_BIT,
        .offset = 0,
        .size = sizeof(PushParams),
    };
    VkPipelineLayoutCreateInfo plci = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
        .setLayoutCount = 1,
        .pSetLayouts = &s->dsl,
        .pushConstantRangeCount = 1,
        .pPushConstantRanges = &pcr,
    };
    VK_CREATE(s->layout, vkCreatePipelineLayout(dev, &plci, NULL, &s->layout));
    return true;
}

prpl_vk_session *prpl_vk_open(const prpl_vk_device *requested, uint64_t storage_budget) {
    if (!requested || !requested->available || !storage_budget)
        return NULL;
    prpl_vk_session *s = calloc(1, sizeof(*s));
    if (!s)
        return NULL;
    s->device = *requested;
    s->budget = storage_budget;
    if (!instance(&s->inst) || !enumerate(s->inst, NULL, NULL, s) || !s->phys || !open_device(s)) {
        prpl_vk_close(s);
        return NULL;
    }
    return s;
}

prpl_vk_usage prpl_vk_meter(const prpl_vk_session *s) { return s->usage; }

static void drop_program(prpl_vk_session *s) {
    vkDestroyPipeline(s->dev, s->cached.pipe, NULL);
    free(s->cached.words);
    s->cached = (program){0};
}

static bool pipeline(prpl_vk_session *s, const prpl_vk_kernel *kernel, VkPipeline *out) {
    VkDevice dev = s->dev;
    const char *entry = kernel->entry;
    VkShaderModuleCreateInfo smci = {
        .sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
        .codeSize = kernel->bytes,
        .pCode = kernel->words,
    };
    VkShaderModule shader = VK_NULL_HANDLE;
    VK_TRY(vkCreateShaderModule(dev, &smci, NULL, &shader));

    VkComputePipelineCreateInfo cpci = {
        .sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
        .stage =
            {
                .sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                .stage = VK_SHADER_STAGE_COMPUTE_BIT,
                .module = shader,
                .pName = entry,
            },
        .layout = s->layout,
    };
    VkResult status = vkCreateComputePipelines(dev, VK_NULL_HANDLE, 1, &cpci, NULL, out);
    vkDestroyShaderModule(dev, shader, NULL);
    return status == VK_SUCCESS;
}

static bool select_program(prpl_vk_session *s, const prpl_vk_kernel *k) {
    program *p = &s->cached;
    if (p->pipe && p->kind == k->kind && p->bytes == k->bytes &&
        prpl_vk_compatible(&p->key, &k->target) && !strcmp(p->entry, k->entry) &&
        !memcmp(p->words, k->words, k->bytes)) {
        ++s->usage.hits;
        return true;
    }
    drop_program(s);
    p->words = malloc(k->bytes);
    if (!p->words || !pipeline(s, k, &p->pipe)) {
        drop_program(s);
        return false;
    }
    memcpy(p->words, k->words, k->bytes);
    memcpy(p->entry, k->entry, strlen(k->entry) + 1);
    p->key = k->target;
    p->bytes = k->bytes;
    p->kind = k->kind;
    ++s->usage.builds;
    return true;
}

static void release_job(prpl_vk_session *s) {
    job *j = &s->active;
    if (j->fence) {
        vkDestroyFence(s->dev, j->fence, NULL);
        --s->usage.fences;
    }
    vkDestroyCommandPool(s->dev, j->cmdpool, NULL);
    vkDestroyDescriptorPool(s->dev, j->dpool, NULL);
    for (unsigned i = 0; i < 2; ++i) {
        if (j->bufs[i]) {
            vkDestroyBuffer(s->dev, j->bufs[i], NULL);
            --s->usage.buffers;
        }
        vkFreeMemory(s->dev, j->mems[i], NULL);
    }
    s->usage.bytes = 0;
    if (j->pinned) {
        j->host.release(j->host.owner);
        --s->usage.pins;
    }
    *j = (job){0};
}

static bool storage(prpl_vk_session *s) {
    VkDevice dev = s->dev;
    VkPhysicalDevice phys = s->phys;
    job *j = &s->active;
    VkDeviceSize buf_bytes = j->bytes;
    for (int i = 0; i < 2; ++i) {
        VkBufferCreateInfo bci = {
            .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            .size = buf_bytes,
            .usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT,
            .sharingMode = VK_SHARING_MODE_EXCLUSIVE,
        };
        VK_CREATE(j->bufs[i], vkCreateBuffer(dev, &bci, NULL, &j->bufs[i]));
        ++s->usage.buffers;
        VkMemoryRequirements mr;
        vkGetBufferMemoryRequirements(dev, j->bufs[i], &mr);
        uint32_t mt = find_mem_type(phys, mr.memoryTypeBits,
                                    VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                        VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        if (mt == UINT32_MAX || mr.size > s->budget - s->usage.bytes)
            return false;
        VkMemoryAllocateInfo mai = {
            .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            .allocationSize = mr.size,
            .memoryTypeIndex = mt,
        };
        VK_CREATE(j->mems[i], vkAllocateMemory(dev, &mai, NULL, &j->mems[i]));
        s->usage.bytes += mr.size;
        if (s->usage.bytes > s->usage.peak)
            s->usage.peak = s->usage.bytes;
        VK_TRY(vkBindBufferMemory(dev, j->bufs[i], j->mems[i], 0));
    }
    return true;
}

static bool copy_data(prpl_vk_session *s, unsigned index, bool download) {
    job *j = &s->active;
    void *mapped;
    VK_TRY(vkMapMemory(s->dev, j->mems[index], 0, j->bytes, 0, &mapped));
    if (download)
        memcpy(j->host.y, mapped, (size_t)j->bytes);
    else
        memcpy(mapped, index == 0 ? j->host.x : j->host.y, (size_t)j->bytes);
    vkUnmapMemory(s->dev, j->mems[index]);
    return true;
}

static bool bindings(prpl_vk_session *s, VkDescriptorSet *set) {
    job *j = &s->active;
    VkDevice dev = s->dev;
    VkBuffer *bufs = j->bufs;
    VkDeviceSize buf_bytes = j->bytes;
    VkDescriptorPoolSize dps = {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 2};
    VkDescriptorPoolCreateInfo dpci = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
        .maxSets = 1,
        .poolSizeCount = 1,
        .pPoolSizes = &dps,
    };
    VK_CREATE(j->dpool, vkCreateDescriptorPool(dev, &dpci, NULL, &j->dpool));
    VkDescriptorSetAllocateInfo dsai = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
        .descriptorPool = j->dpool,
        .descriptorSetCount = 1,
        .pSetLayouts = &s->dsl,
    };
    VkDescriptorSet dset = VK_NULL_HANDLE;
    VK_TRY(vkAllocateDescriptorSets(dev, &dsai, &dset));

    VkDescriptorBufferInfo dbi[2] = {{bufs[0], 0, buf_bytes}, {bufs[1], 0, buf_bytes}};
    VkWriteDescriptorSet wds[2] = {
        {.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
         .dstSet = dset,
         .dstBinding = 0,
         .descriptorCount = 1,
         .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
         .pBufferInfo = &dbi[0]},
        {.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
         .dstSet = dset,
         .dstBinding = 1,
         .descriptorCount = 1,
         .descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
         .pBufferInfo = &dbi[1]},
    };
    vkUpdateDescriptorSets(dev, 2, wds, 0, NULL);
    *set = dset;
    return true;
}

static bool dispatch(prpl_vk_session *s, VkDescriptorSet dset) {
    job *j = &s->active;
    VkDevice dev = s->dev;
    VkPipelineLayout pipe_layout = s->layout;
    VkPipeline pipe = s->cached.pipe;
    uint32_t compute_qf = s->family, count = j->host.count, local_size = 64;
    PushParams pc = {count, j->host.scale};
    VkCommandPoolCreateInfo cmdpci = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        .queueFamilyIndex = compute_qf,
    };
    VK_CREATE(j->cmdpool, vkCreateCommandPool(dev, &cmdpci, NULL, &j->cmdpool));
    VkCommandBufferAllocateInfo cbai = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
        .commandPool = j->cmdpool,
        .level = VK_COMMAND_BUFFER_LEVEL_PRIMARY,
        .commandBufferCount = 1,
    };
    VkCommandBuffer cmd = VK_NULL_HANDLE;
    VK_TRY(vkAllocateCommandBuffers(dev, &cbai, &cmd));

    uint32_t groups_x = (count + local_size - 1) / local_size;

    VkCommandBufferBeginInfo cbbi = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    VK_TRY(vkBeginCommandBuffer(cmd, &cbbi));
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipe);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipe_layout, 0, 1, &dset, 0, NULL);
    vkCmdPushConstants(cmd, pipe_layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof(pc), &pc);
    vkCmdDispatch(cmd, groups_x, 1, 1);

    /* Explicit compute-write -> host-read memory barrier (Vulkan synchronization guarantee). */
    VkMemoryBarrier barrier = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER,
        .srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT,
        .dstAccessMask = VK_ACCESS_HOST_READ_BIT,
    };
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0,
                         1, &barrier, 0, NULL, 0, NULL);
    VK_TRY(vkEndCommandBuffer(cmd));

    VkSubmitInfo si = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
        .commandBufferCount = 1,
        .pCommandBuffers = &cmd,
    };
    VkFenceCreateInfo info = {.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    VK_CREATE(j->fence, vkCreateFence(dev, &info, NULL, &j->fence));
    ++s->usage.fences;
    VK_TRY(vkQueueSubmit(s->queue, 1, &si, j->fence));
    j->submitted = true;
    return true;
}

static bool valid_kernel(const prpl_vk_session *s, const prpl_vk_kernel *k) {
    if (!k || !k->words || k->bytes < 20 || k->bytes > 16u * 1024 * 1024 || k->bytes % 4 ||
        !k->entry || !*k->entry || strlen(k->entry) >= sizeof(s->cached.entry))
        return false;
    if (!valid_target(&k->target) || !same_device(&s->device, &k->target.device))
        return false;
    return k->kind == PRPL_VK_F32_SAXPY || k->kind == PRPL_VK_F32_BINARY ||
           (k->kind == PRPL_VK_I64_AFFINE && s->device.int64);
}

static bool valid_host(prpl_vk_host h, size_t width) {
    if (!h.retain || !h.release || !h.x || !h.y || !h.count || h.count > 1048576)
        return false;
    uintptr_t x = (uintptr_t)h.x, y = (uintptr_t)h.y;
    size_t bytes = h.count * width;
    return bytes <= UINTPTR_MAX - x && bytes <= UINTPTR_MAX - y &&
           (x + bytes <= y || y + bytes <= x);
}

uint32_t prpl_vk_last_count(prpl_vk_session *s, const prpl_vk_target *current) {
    if (!s || s->active.submitted)
        return 0;
    if (!prpl_vk_compatible(&s->cached.key, current)) {
        s->last_count = 0;
        drop_program(s);
    }
    return s->last_count;
}

bool prpl_vk_submit(prpl_vk_session *s, const prpl_vk_kernel *k, prpl_vk_host h) {
    if (!s || s->lost || s->active.submitted)
        return false;
    s->last_count = 0;
    if (!valid_kernel(s, k)) {
        drop_program(s);
        return false;
    }
    size_t width = k->kind == PRPL_VK_I64_AFFINE ? sizeof(int64_t) : sizeof(float);
    if (!valid_host(h, width) || !h.retain(h.owner))
        return false;
    s->active = (job){.host = h, .pinned = true, .bytes = h.count * width};
    ++s->usage.pins;
    VkDescriptorSet set;
    if (storage(s) && copy_data(s, 0, false) &&
        (k->kind == PRPL_VK_I64_AFFINE || copy_data(s, 1, false)) && select_program(s, k) &&
        bindings(s, &set) && dispatch(s, set))
        return true;
    release_job(s);
    return false;
}

prpl_vk_status prpl_vk_wait(prpl_vk_session *s, bool cancel, uint64_t timeout_ns) {
    if (!s || !s->active.submitted)
        return PRPL_VK_ERROR;
    job *j = &s->active;
    if (cancel)
        j->cancel = true;
    VkResult r = vkWaitForFences(s->dev, 1, &j->fence, VK_TRUE, timeout_ns);
    if (r == VK_TIMEOUT)
        return PRPL_VK_PENDING;
    prpl_vk_status status = PRPL_VK_ERROR;
    if (r == VK_SUCCESS) {
        if (j->cancel)
            status = PRPL_VK_CANCELLED;
        else if (copy_data(s, 1, true))
            status = PRPL_VK_DONE;
    } else {
        j->cancel = true;
        if (r != VK_ERROR_DEVICE_LOST)
            return PRPL_VK_PENDING;
        s->lost = true;
    }
    if (status == PRPL_VK_DONE)
        s->last_count = j->host.count;
    release_job(s);
    return status;
}

bool prpl_vk_close(prpl_vk_session *s) {
    if (!s)
        return true;
    if (s->dev) {
        if (s->active.submitted && prpl_vk_wait(s, true, UINT64_MAX) == PRPL_VK_PENDING)
            return false;
        drop_program(s);
        vkDestroyPipelineLayout(s->dev, s->layout, NULL);
        vkDestroyDescriptorSetLayout(s->dev, s->dsl, NULL);
        vkDestroyDevice(s->dev, NULL);
    }
    if (s->inst)
        vkDestroyInstance(s->inst, NULL);
    free(s);
    return true;
}

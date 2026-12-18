/* Real Vulkan 1.1+ Compute Shader Runner for Mesa Lavapipe (`Task 11.5`, `Task 15.8`, `S-L3-5`).
 * Loads a SPIR-V `.spv` compute shader emitted by `prpl-backend-gpu` (`rspirv`),
 * binds host-visible StorageBuffers (binding 0 & binding 1) and PushConstants ({ n: u32, a: f32 }),
 * dispatches on Mesa Lavapipe (`llvmpipe`) with a proper compute->host `vkCmdPipelineBarrier`,
 * and prints exact results to stdout.
 *
 * Modes:
 *   <shader.spv> <entry> <count>                     -> i64 affine (in[i] = i+1)
 *   <shader.spv> <entry> <count> saxpy_f32 <a>       -> f32 saxpy  (x[i] = i+1, y[i] = 1.0)
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan.h>

#define VK_CHECK(call)                                                                             \
    do {                                                                                           \
        VkResult _r = (call);                                                                      \
        if (_r != VK_SUCCESS) {                                                                    \
            fprintf(stderr, "Vulkan error %d at %s:%d\n", (int)_r, __FILE__, __LINE__);            \
            return 1;                                                                              \
        }                                                                                          \
    } while (0)

typedef struct {
    uint32_t count;
    float a;
} PushParams;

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

static int first_device(VkInstance inst, VkPhysicalDevice *phys) {
    uint32_t pdev_cnt = 0;
    VK_CHECK(vkEnumeratePhysicalDevices(inst, &pdev_cnt, NULL));
    if (pdev_cnt == 0) {
        fprintf(stderr, "No Vulkan physical devices\n");
        return 1;
    }
    VkPhysicalDevice *pdevs = (VkPhysicalDevice *)calloc(pdev_cnt, sizeof(VkPhysicalDevice));
    if (!pdevs)
        return 1;
    VkResult status = vkEnumeratePhysicalDevices(inst, &pdev_cnt, pdevs);
    if (status == VK_SUCCESS && pdev_cnt)
        *phys = pdevs[0];
    free(pdevs);
    return status == VK_SUCCESS && pdev_cnt ? 0 : 1;
}

static int write_inputs(VkDevice dev, VkDeviceMemory mems[2], VkDeviceSize buf_bytes,
                        uint32_t count, int saxpy_mode) {
    if (saxpy_mode) {
        float *x_ptr = NULL;
        float *y_ptr = NULL;
        VK_CHECK(vkMapMemory(dev, mems[0], 0, buf_bytes, 0, (void **)&x_ptr));
        VK_CHECK(vkMapMemory(dev, mems[1], 0, buf_bytes, 0, (void **)&y_ptr));
        for (uint32_t i = 0; i < count; ++i) {
            x_ptr[i] = (float)(i + 1);
            y_ptr[i] = 1.0f;
        }
        vkUnmapMemory(dev, mems[0]);
        vkUnmapMemory(dev, mems[1]);
    } else {
        int64_t *in_ptr = NULL;
        VK_CHECK(vkMapMemory(dev, mems[0], 0, buf_bytes, 0, (void **)&in_ptr));
        for (uint32_t i = 0; i < count; ++i)
            in_ptr[i] = (int64_t)(i + 1);
        vkUnmapMemory(dev, mems[0]);
    }

    return 0;
}

static int print_results(VkDevice dev, VkDeviceMemory output, VkDeviceSize bytes, uint32_t count,
                         int saxpy_mode) {
    void *values = NULL;
    VK_CHECK(vkMapMemory(dev, output, 0, bytes, 0, &values));
    for (uint32_t i = 0; i < count; ++i) {
        if (saxpy_mode)
            printf("%.1f\n", (double)((float *)values)[i]);
        else
            printf("%lld\n", (long long)((int64_t *)values)[i]);
    }
    vkUnmapMemory(dev, output);
    return 0;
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

int main(int argc, char **argv) {
    PushParams pc;
    int saxpy_mode;
    if (read_params(argc, argv, &pc, &saxpy_mode))
        return 2;
    uint32_t count = pc.count;
    const char *spv_path = argv[1];
    const char *entry = argv[2];
    uint32_t local_size = 64;

    size_t spv_sz;
    uint32_t *spv_code = read_shader(spv_path, &spv_sz);
    if (!spv_code)
        return 2;

    VkApplicationInfo app = {
        .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
        .pApplicationName = "prpl-lavapipe-verify",
        .apiVersion = VK_API_VERSION_1_1,
    };
    VkInstanceCreateInfo ici = {
        .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
        .pApplicationInfo = &app,
    };
    VkInstance inst = VK_NULL_HANDLE;
    VK_CHECK(vkCreateInstance(&ici, NULL, &inst));

    VkPhysicalDevice phys;
    if (first_device(inst, &phys) != 0)
        return 1;
    VkPhysicalDeviceProperties props;
    vkGetPhysicalDeviceProperties(phys, &props);
    fprintf(stderr, "Vulkan device: %s\n", props.deviceName);

    uint32_t compute_qf = find_compute_queue(phys);
    if (compute_qf == UINT32_MAX)
        return 1;

    float prio = 1.0f;
    VkDeviceQueueCreateInfo qci = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
        .queueFamilyIndex = compute_qf,
        .queueCount = 1,
        .pQueuePriorities = &prio,
    };
    VkPhysicalDeviceFeatures feats;
    memset(&feats, 0, sizeof(feats));
    if (!saxpy_mode)
        feats.shaderInt64 = VK_TRUE;
    VkDeviceCreateInfo dci = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,
        .queueCreateInfoCount = 1,
        .pQueueCreateInfos = &qci,
        .pEnabledFeatures = &feats,
    };
    VkDevice dev = VK_NULL_HANDLE;
    VK_CHECK(vkCreateDevice(phys, &dci, NULL, &dev));
    VkQueue queue = VK_NULL_HANDLE;
    vkGetDeviceQueue(dev, compute_qf, 0, &queue);

    size_t elem_sz = saxpy_mode ? sizeof(float) : sizeof(int64_t);
    VkDeviceSize buf_bytes = (VkDeviceSize)count * elem_sz;
    VkBuffer bufs[2] = {VK_NULL_HANDLE, VK_NULL_HANDLE};
    VkDeviceMemory mems[2] = {VK_NULL_HANDLE, VK_NULL_HANDLE};
    for (int i = 0; i < 2; ++i) {
        VkBufferCreateInfo bci = {
            .sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
            .size = buf_bytes,
            .usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT,
            .sharingMode = VK_SHARING_MODE_EXCLUSIVE,
        };
        VK_CHECK(vkCreateBuffer(dev, &bci, NULL, &bufs[i]));
        VkMemoryRequirements mr;
        vkGetBufferMemoryRequirements(dev, bufs[i], &mr);
        uint32_t mt = find_mem_type(phys, mr.memoryTypeBits,
                                    VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                        VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        if (mt == UINT32_MAX)
            return 1;
        VkMemoryAllocateInfo mai = {
            .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            .allocationSize = mr.size,
            .memoryTypeIndex = mt,
        };
        VK_CHECK(vkAllocateMemory(dev, &mai, NULL, &mems[i]));
        VK_CHECK(vkBindBufferMemory(dev, bufs[i], mems[i], 0));
    }

    if (write_inputs(dev, mems, buf_bytes, count, saxpy_mode))
        return 1;

    VkDescriptorSetLayoutBinding bindings[2] = {
        {0, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, NULL},
        {1, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, NULL},
    };
    VkDescriptorSetLayoutCreateInfo dslci = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
        .bindingCount = 2,
        .pBindings = bindings,
    };
    VkDescriptorSetLayout dsl = VK_NULL_HANDLE;
    VK_CHECK(vkCreateDescriptorSetLayout(dev, &dslci, NULL, &dsl));

    VkPushConstantRange pcr = {
        .stageFlags = VK_SHADER_STAGE_COMPUTE_BIT,
        .offset = 0,
        .size = sizeof(PushParams),
    };
    VkPipelineLayoutCreateInfo plci = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
        .setLayoutCount = 1,
        .pSetLayouts = &dsl,
        .pushConstantRangeCount = 1,
        .pPushConstantRanges = &pcr,
    };
    VkPipelineLayout pipe_layout = VK_NULL_HANDLE;
    VK_CHECK(vkCreatePipelineLayout(dev, &plci, NULL, &pipe_layout));

    VkShaderModuleCreateInfo smci = {
        .sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
        .codeSize = (size_t)spv_sz,
        .pCode = (const uint32_t *)spv_code,
    };
    VkShaderModule shader = VK_NULL_HANDLE;
    VK_CHECK(vkCreateShaderModule(dev, &smci, NULL, &shader));
    free(spv_code);

    VkComputePipelineCreateInfo cpci = {
        .sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
        .stage =
            {
                .sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
                .stage = VK_SHADER_STAGE_COMPUTE_BIT,
                .module = shader,
                .pName = entry,
            },
        .layout = pipe_layout,
    };
    VkPipeline pipe = VK_NULL_HANDLE;
    VK_CHECK(vkCreateComputePipelines(dev, VK_NULL_HANDLE, 1, &cpci, NULL, &pipe));

    VkDescriptorPoolSize dps = {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 2};
    VkDescriptorPoolCreateInfo dpci = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
        .maxSets = 1,
        .poolSizeCount = 1,
        .pPoolSizes = &dps,
    };
    VkDescriptorPool dpool = VK_NULL_HANDLE;
    VK_CHECK(vkCreateDescriptorPool(dev, &dpci, NULL, &dpool));
    VkDescriptorSetAllocateInfo dsai = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
        .descriptorPool = dpool,
        .descriptorSetCount = 1,
        .pSetLayouts = &dsl,
    };
    VkDescriptorSet dset = VK_NULL_HANDLE;
    VK_CHECK(vkAllocateDescriptorSets(dev, &dsai, &dset));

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

    VkCommandPoolCreateInfo cmdpci = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        .queueFamilyIndex = compute_qf,
    };
    VkCommandPool cmdpool = VK_NULL_HANDLE;
    VK_CHECK(vkCreateCommandPool(dev, &cmdpci, NULL, &cmdpool));
    VkCommandBufferAllocateInfo cbai = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
        .commandPool = cmdpool,
        .level = VK_COMMAND_BUFFER_LEVEL_PRIMARY,
        .commandBufferCount = 1,
    };
    VkCommandBuffer cmd = VK_NULL_HANDLE;
    VK_CHECK(vkAllocateCommandBuffers(dev, &cbai, &cmd));

    uint32_t groups_x = (count + local_size - 1) / local_size;

    VkCommandBufferBeginInfo cbbi = {.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    VK_CHECK(vkBeginCommandBuffer(cmd, &cbbi));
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
    VK_CHECK(vkEndCommandBuffer(cmd));

    VkSubmitInfo si = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO,
        .commandBufferCount = 1,
        .pCommandBuffers = &cmd,
    };
    VK_CHECK(vkQueueSubmit(queue, 1, &si, VK_NULL_HANDLE));
    VK_CHECK(vkQueueWaitIdle(queue));

    int result = print_results(dev, mems[1], buf_bytes, count, saxpy_mode);

    vkDestroyCommandPool(dev, cmdpool, NULL);
    vkDestroyDescriptorPool(dev, dpool, NULL);
    vkDestroyPipeline(dev, pipe, NULL);
    vkDestroyShaderModule(dev, shader, NULL);
    vkDestroyPipelineLayout(dev, pipe_layout, NULL);
    vkDestroyDescriptorSetLayout(dev, dsl, NULL);
    for (int i = 0; i < 2; ++i) {
        vkDestroyBuffer(dev, bufs[i], NULL);
        vkFreeMemory(dev, mems[i], NULL);
    }
    vkDestroyDevice(dev, NULL);
    vkDestroyInstance(inst, NULL);
    return result;
}

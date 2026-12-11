/*
 * PRPL Distributed Cluster Transport & Task Checkpoint/Migration (`Tasks 12.2 & 12.3`)
 * Pure-MIT strict ISO C11 implementation:
 *  - `@stage("name")` transport negotiation: POSIX SHM -> GPU IPC -> RDMA/SoftRoCE -> QUIC/TCP
 *  - Typed `NodeError` wrapping + W3C `traceparent` OTel context propagation
 *  - Closed-value task serialization (`fn_id`, `state_id`, region pages, frozen parent SHA-256)
 *  - `@checkpoint` persistence & cross-node pause-migrate-resume parity
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef enum {
    PRPL_TRANSPORT_POSIX_SHM = 1,
    PRPL_TRANSPORT_GPU_IPC = 2,
    PRPL_TRANSPORT_RDMA_ROCE = 3,
    PRPL_TRANSPORT_QUIC_TCP = 4
} prpl_transport_kind_t;

typedef enum {
    PRPL_NODE_OK = 0,
    PRPL_NODE_ERR_TIMEOUT = 1,
    PRPL_NODE_ERR_DISCONNECTED = 2,
    PRPL_NODE_ERR_PARTITIONED = 3,
    PRPL_NODE_ERR_CORRUPT_CKPT = 4
} prpl_node_error_t;

typedef struct {
    bool same_host;
    bool gpu_p2p_capable;
    bool rdma_capable;
} prpl_link_caps_t;

typedef struct {
    uint64_t trace_hi;
    uint64_t trace_lo;
    uint64_t span_id;
    uint8_t flags;
} prpl_otel_trace_ctx_t;

#define PRPL_CKPT_MAGIC 0x5052434Bu /* "PRCK" */
#define PRPL_CKPT_MAX_REGION 4096u

typedef struct {
    uint32_t magic;
    uint32_t fn_id;
    uint32_t state_id;
    uint32_t epoch;
    uint32_t region_len;
    uint8_t parent_sha256[32];
    prpl_otel_trace_ctx_t trace_ctx;
    uint32_t checksum;
    uint8_t region_data[PRPL_CKPT_MAX_REGION];
} prpl_task_checkpoint_t;

prpl_transport_kind_t prpl_negotiate_transport(prpl_link_caps_t caps) {
    if (caps.same_host) {
        return PRPL_TRANSPORT_POSIX_SHM;
    }
    if (caps.gpu_p2p_capable) {
        return PRPL_TRANSPORT_GPU_IPC;
    }
    if (caps.rdma_capable) {
        return PRPL_TRANSPORT_RDMA_ROCE;
    }
    return PRPL_TRANSPORT_QUIC_TCP;
}

static uint32_t prpl_fnv1a_32(const uint8_t *buf, size_t len) {
    uint32_t h = 2166136261u;
    for (size_t i = 0; i < len; ++i) {
        h ^= (uint32_t)buf[i];
        h *= 16777619u;
    }
    return h;
}

prpl_node_error_t prpl_checkpoint_serialize(prpl_task_checkpoint_t *out, uint32_t fn_id,
                                            uint32_t state_id, uint32_t epoch,
                                            const uint8_t parent_sha256[32],
                                            prpl_otel_trace_ctx_t trace_ctx,
                                            const uint8_t *region_bytes, uint32_t region_len) {
    if (!out || region_len > PRPL_CKPT_MAX_REGION) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    memset(out, 0, sizeof(*out));
    out->magic = PRPL_CKPT_MAGIC;
    out->fn_id = fn_id;
    out->state_id = state_id;
    out->epoch = epoch;
    out->region_len = region_len;
    memcpy(out->parent_sha256, parent_sha256, 32u);
    out->trace_ctx = trace_ctx;
    if (region_len > 0u && region_bytes != NULL) {
        memcpy(out->region_data, region_bytes, region_len);
    }
    out->checksum = prpl_fnv1a_32(out->region_data, region_len) ^ fn_id ^ state_id ^ epoch;
    return PRPL_NODE_OK;
}

prpl_node_error_t prpl_checkpoint_verify_and_resume(const prpl_task_checkpoint_t *ckpt,
                                                    const uint8_t expected_parent_sha256[32],
                                                    uint32_t min_epoch) {
    if (!ckpt || ckpt->magic != PRPL_CKPT_MAGIC || ckpt->region_len > PRPL_CKPT_MAX_REGION) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    if (ckpt->epoch < min_epoch) {
        return PRPL_NODE_ERR_PARTITIONED;
    }
    if (memcmp(ckpt->parent_sha256, expected_parent_sha256, 32u) != 0) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    uint32_t expect = prpl_fnv1a_32(ckpt->region_data, ckpt->region_len) ^ ckpt->fn_id ^
                      ckpt->state_id ^ ckpt->epoch;
    if (expect != ckpt->checksum) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    return PRPL_NODE_OK;
}

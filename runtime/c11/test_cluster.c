#undef NDEBUG
#include "prpl_cluster.c"
#include <assert.h>
#include <stdio.h>

int main(void) {
    /* 1. Verify transport negotiation hierarchy (S-L3-7, S-L3-8) */
    assert(prpl_negotiate_transport((prpl_link_caps_t){true, true, true}) ==
           PRPL_TRANSPORT_POSIX_SHM);
    assert(prpl_negotiate_transport((prpl_link_caps_t){false, true, true}) ==
           PRPL_TRANSPORT_GPU_IPC);
    assert(prpl_negotiate_transport((prpl_link_caps_t){false, false, true}) ==
           PRPL_TRANSPORT_RDMA_ROCE);
    assert(prpl_negotiate_transport((prpl_link_caps_t){false, false, false}) ==
           PRPL_TRANSPORT_QUIC_TCP);

    /* 2. Pause -> serialize -> migrate -> resume with traceparent propagation & epoch fencing */
    uint8_t parent_hash[32];
    for (size_t i = 0; i < 32u; ++i)
        parent_hash[i] = (uint8_t)(i + 1u);

    int64_t task_acc = 100;
    prpl_otel_trace_ctx_t trace = {0x1122334455667788ull, 0x99aabbccddeeff00ull, 42ull, 1u};
    prpl_task_checkpoint_t ckpt;
    assert(prpl_checkpoint_serialize(&ckpt, 7u, 2u, 3u, parent_hash, trace,
                                     (const uint8_t *)&task_acc,
                                     (uint32_t)sizeof(task_acc)) == PRPL_NODE_OK);

    /* Stale split-brain epoch is rejected with PRPL_NODE_ERR_PARTITIONED */
    assert(prpl_checkpoint_verify_and_resume(&ckpt, parent_hash, 4u) == PRPL_NODE_ERR_PARTITIONED);

    /* Valid migration onto peer node restores exact state and OTel trace context */
    assert(prpl_checkpoint_verify_and_resume(&ckpt, parent_hash, 3u) == PRPL_NODE_OK);
    int64_t restored = 0;
    memcpy(&restored, ckpt.region_data, sizeof(restored));
    assert(restored == 100);
    assert(ckpt.trace_ctx.span_id == 42ull);

    /* Corrupted byte fails integrity checksum */
    ckpt.region_data[0] ^= 0xFFu;
    assert(prpl_checkpoint_verify_and_resume(&ckpt, parent_hash, 3u) == PRPL_NODE_ERR_CORRUPT_CKPT);

    puts("CLUSTER_C11_OK");
    return 0;
}

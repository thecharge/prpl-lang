#undef NDEBUG
#include "prpl_cluster.c"
#include "test_workspace.h"
#include <assert.h>
#include <pthread.h>

typedef struct {
    int listen_fd;
    uint32_t min_epoch;
} tcp_server_arg_t;

static void *tcp_stage_server_thread(void *arg) {
    tcp_server_arg_t *sa = (tcp_server_arg_t *)arg;
    int cfd = accept(sa->listen_fd, NULL, NULL);
    assert(cfd >= 0);
    prpl_stage_frame_t req;
    assert(prpl_read_all(cfd, (uint8_t *)&req, sizeof(req)) == PRPL_NODE_OK);
    assert(prpl_stage_frame_verify(&req, sa->min_epoch) == PRPL_NODE_OK);
    assert(strcmp(req.stage_name, "transform") == 0);

    int64_t x = 0;
    memcpy(&x, req.payload, sizeof(x));
    int64_t doubled = x * 2;
    prpl_stage_frame_t resp;
    assert(prpl_stage_frame_pack(&resp, "transform_ack", PRPL_TRANSPORT_QUIC_TCP, req.epoch,
                                 req.trace_ctx, (const uint8_t *)&doubled,
                                 (uint32_t)sizeof(doubled)) == PRPL_NODE_OK);
    assert(prpl_write_all(cfd, (const uint8_t *)&resp, sizeof(resp)));
    close(cfd);
    return NULL;
}

typedef struct {
    int udp_fd;
    bool drop_packet;
} udp_server_arg_t;

static void *quic_dgram_server_thread(void *arg) {
    udp_server_arg_t *ua = (udp_server_arg_t *)arg;
    prpl_stage_frame_t req;
    struct sockaddr_in cli;
    socklen_t clen = sizeof(cli);
    ssize_t got = recvfrom(ua->udp_fd, &req, sizeof(req), 0, (struct sockaddr *)&cli, &clen);
    assert(got >= (ssize_t)offsetof(prpl_stage_frame_t, payload));
    if (ua->drop_packet) {
        return NULL;
    }
    assert(prpl_stage_frame_verify(&req, 1u) == PRPL_NODE_OK);
    int64_t val = 0;
    memcpy(&val, req.payload, sizeof(val));
    int64_t res = val + 7;
    prpl_stage_frame_t resp;
    assert(prpl_stage_frame_pack(&resp, req.stage_name, PRPL_TRANSPORT_QUIC_TCP, req.epoch,
                                 req.trace_ctx, (const uint8_t *)&res,
                                 (uint32_t)sizeof(res)) == PRPL_NODE_OK);
    size_t wire_len = offsetof(prpl_stage_frame_t, payload) + resp.payload_len;
    assert(sendto(ua->udp_fd, &resp, wire_len, 0, (const struct sockaddr *)&cli, clen) ==
           (ssize_t)wire_len);
    return NULL;
}

int main(void) {
    prpl_test_workspace workspace = prpl_test_enter();
    /* 1. Verify transport negotiation hierarchy (S-L3-7, S-L3-8) + SoftRoCE probe */
    assert(prpl_negotiate_transport((prpl_link_caps_t){true, true, true}) ==
           PRPL_TRANSPORT_POSIX_SHM);
    assert(prpl_negotiate_transport((prpl_link_caps_t){false, true, true}) ==
           PRPL_TRANSPORT_GPU_IPC);
    assert(prpl_negotiate_transport((prpl_link_caps_t){false, false, true}) ==
           PRPL_TRANSPORT_RDMA_ROCE);
    assert(prpl_negotiate_transport((prpl_link_caps_t){false, false, false}) ==
           PRPL_TRANSPORT_QUIC_TCP);
    (void)prpl_detect_softroce_device();

    /* 2. Verify W3C `traceparent` formatting & round-trip parsing */
    prpl_otel_trace_ctx_t trace = {0x1122334455667788ull, 0x99aabbccddeeff00ull, 42ull, 1u};
    char tp[64];
    assert(prpl_format_traceparent(trace, tp, sizeof(tp)));
    assert(strcmp(tp, "00-112233445566778899aabbccddeeff00-000000000000002a-01") == 0);
    prpl_otel_trace_ctx_t parsed_trace = {0, 0, 0, 0};
    assert(prpl_parse_traceparent(tp, &parsed_trace));
    assert(parsed_trace.trace_hi == trace.trace_hi && parsed_trace.trace_lo == trace.trace_lo &&
           parsed_trace.span_id == trace.span_id && parsed_trace.flags == trace.flags);

    /* 3. Real POSIX SHM (`shm_open`/`mmap`) zero-copy stage exchange */
    char shm_name[64];
    snprintf(shm_name, sizeof(shm_name), "/prpl_stage_shm_%d", (int)getpid());
    int64_t shm_in = 12345;
    prpl_stage_frame_t shm_tx, shm_rx;
    assert(prpl_stage_frame_pack(&shm_tx, "local_stage", PRPL_TRANSPORT_POSIX_SHM, 2u, trace,
                                 (const uint8_t *)&shm_in,
                                 (uint32_t)sizeof(shm_in)) == PRPL_NODE_OK);
    assert(prpl_shm_publish_frame(shm_name, &shm_tx) == PRPL_NODE_OK);
    assert(prpl_shm_consume_frame(shm_name, &shm_rx, 2u) == PRPL_NODE_OK);
    int64_t shm_out = 0;
    memcpy(&shm_out, shm_rx.payload, sizeof(shm_out));
    assert(shm_out == 12345);
    assert(shm_rx.trace_ctx.span_id == 42ull);

    /* 4. Real TCP loopback (`127.0.0.1`) stage RPC + traceparent propagation */
    int lfd = socket(AF_INET, SOCK_STREAM, 0);
    assert(lfd >= 0);
    struct sockaddr_in laddr;
    memset(&laddr, 0, sizeof(laddr));
    laddr.sin_family = AF_INET;
    laddr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    laddr.sin_port = 0;
    assert(bind(lfd, (struct sockaddr *)&laddr, sizeof(laddr)) == 0);
    assert(listen(lfd, 2) == 0);
    socklen_t llen = sizeof(laddr);
    assert(getsockname(lfd, (struct sockaddr *)&laddr, &llen) == 0);
    uint16_t tcp_port = ntohs(laddr.sin_port);

    pthread_t srv_t;
    tcp_server_arg_t sarg = {lfd, 3u};
    assert(pthread_create(&srv_t, NULL, tcp_stage_server_thread, &sarg) == 0);

    int64_t rpc_in = 21;
    prpl_stage_frame_t tcp_req, tcp_resp;
    assert(prpl_stage_frame_pack(&tcp_req, "transform", PRPL_TRANSPORT_QUIC_TCP, 3u, trace,
                                 (const uint8_t *)&rpc_in,
                                 (uint32_t)sizeof(rpc_in)) == PRPL_NODE_OK);
    assert(prpl_tcp_stage_rpc(tcp_port, 1000u, &tcp_req, &tcp_resp, 3u) == PRPL_NODE_OK);
    pthread_join(srv_t, NULL);
    close(lfd);

    int64_t rpc_out = 0;
    memcpy(&rpc_out, tcp_resp.payload, sizeof(rpc_out));
    assert(rpc_out == 42);
    assert(tcp_resp.trace_ctx.trace_hi == trace.trace_hi);

    /* Closed port returns PRPL_NODE_ERR_DISCONNECTED */
    assert(prpl_tcp_stage_rpc(tcp_port, 200u, &tcp_req, &tcp_resp, 3u) ==
           PRPL_NODE_ERR_DISCONNECTED);

    /* 5. Real UDP/QUIC-framed loopback (`127.0.0.1`) stage RPC + real timeout */
    int ufd = socket(AF_INET, SOCK_DGRAM, 0);
    assert(ufd >= 0);
    struct sockaddr_in uaddr;
    memset(&uaddr, 0, sizeof(uaddr));
    uaddr.sin_family = AF_INET;
    uaddr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    uaddr.sin_port = 0;
    assert(bind(ufd, (struct sockaddr *)&uaddr, sizeof(uaddr)) == 0);
    socklen_t ulen = sizeof(uaddr);
    assert(getsockname(ufd, (struct sockaddr *)&uaddr, &ulen) == 0);
    uint16_t udp_port = ntohs(uaddr.sin_port);

    pthread_t u_ok_t;
    udp_server_arg_t uarg_ok = {ufd, false};
    assert(pthread_create(&u_ok_t, NULL, quic_dgram_server_thread, &uarg_ok) == 0);
    prpl_stage_frame_t q_req, q_resp;
    int64_t q_in = 35;
    assert(prpl_stage_frame_pack(&q_req, "quic_stage", PRPL_TRANSPORT_QUIC_TCP, 4u, trace,
                                 (const uint8_t *)&q_in, (uint32_t)sizeof(q_in)) == PRPL_NODE_OK);
    assert(prpl_quic_dgram_stage_rpc(udp_port, 1000u, &q_req, &q_resp, 4u) == PRPL_NODE_OK);
    pthread_join(u_ok_t, NULL);
    int64_t q_out = 0;
    memcpy(&q_out, q_resp.payload, sizeof(q_out));
    assert(q_out == 42);

    /* Dropped packet triggers real socket SO_RCVTIMEO -> PRPL_NODE_ERR_TIMEOUT */
    pthread_t u_drop_t;
    udp_server_arg_t uarg_drop = {ufd, true};
    assert(pthread_create(&u_drop_t, NULL, quic_dgram_server_thread, &uarg_drop) == 0);
    assert(prpl_quic_dgram_stage_rpc(udp_port, 80u, &q_req, &q_resp, 4u) == PRPL_NODE_ERR_TIMEOUT);
    pthread_join(u_drop_t, NULL);
    close(ufd);

    /* 6. Pause -> serialize -> atomic disk write -> migrate -> resume with epoch fencing */
    uint8_t parent_hash[32];
    for (size_t i = 0; i < 32u; ++i) {
        parent_hash[i] = (uint8_t)(i + 1u);
    }
    int64_t task_acc = 100;
    prpl_task_checkpoint_t ckpt, loaded;
    assert(prpl_checkpoint_serialize(&ckpt, 7u, 2u, 3u, parent_hash, trace,
                                     (const uint8_t *)&task_acc,
                                     (uint32_t)sizeof(task_acc)) == PRPL_NODE_OK);
    assert(prpl_checkpoint_verify_and_resume(&ckpt, parent_hash, 4u) == PRPL_NODE_ERR_PARTITIONED);

    char ckpt_path[128];
    snprintf(ckpt_path, sizeof(ckpt_path), "prpl_ckpt_test_%d.bin", (int)getpid());
    assert(prpl_checkpoint_write_file(ckpt_path, &ckpt) == PRPL_NODE_OK);
    assert(prpl_checkpoint_read_file(ckpt_path, &loaded, parent_hash, 3u) == PRPL_NODE_OK);
    unlink(ckpt_path);

    int64_t restored = 0;
    memcpy(&restored, loaded.region_data, sizeof(restored));
    assert(restored == 100);
    assert(loaded.trace_ctx.span_id == 42ull);

    /* Corrupted byte fails integrity checksum */
    loaded.region_data[0] ^= 0xFFu;
    assert(prpl_checkpoint_verify_and_resume(&loaded, parent_hash, 3u) ==
           PRPL_NODE_ERR_CORRUPT_CKPT);

    puts("CLUSTER_C11_OK");
    prpl_test_leave(workspace);
    return 0;
}

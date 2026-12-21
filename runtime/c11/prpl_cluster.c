/*
 * PRPL Distributed Cluster Transport & Task Checkpoint/Migration (`Tasks 12.2 & 12.3`)
 * Pure-MIT strict ISO C11 + POSIX implementation:
 *  - `@stage("name")` transport negotiation: POSIX SHM -> GPU IPC -> RDMA/SoftRoCE -> QUIC/TCP
 *  - Real POSIX SHM (`shm_open`/`mmap`), real TCP loopback (`AF_INET`/`SOCK_STREAM`),
 *    and real UDP/QUIC-framed loopback (`AF_INET`/`SOCK_DGRAM`) with socket timeouts
 *  - Typed `NodeError` wrapping + W3C `traceparent` OTel context wire propagation
 *  - Closed-value task serialization (`fn_id`, `state_id`, region pages, frozen parent SHA-256)
 *  - Atomic `@checkpoint` disk persistence & cross-node pause-migrate-resume parity
 */

#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>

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

#define PRPL_CKPT_MAGIC 0x5052434Bu  /* "PRCK" */
#define PRPL_STAGE_MAGIC 0x50525354u /* "PRST" */
#define PRPL_CKPT_MAX_REGION 4096u
#define PRPL_STAGE_MAX_NAME 64u
#define PRPL_STAGE_MAX_PAYLOAD 4096u

typedef struct {
    uint32_t magic;
    uint32_t transport;
    uint32_t epoch;
    uint32_t payload_len;
    uint32_t checksum;
    char stage_name[PRPL_STAGE_MAX_NAME];
    prpl_otel_trace_ctx_t trace_ctx;
    uint8_t payload[PRPL_STAGE_MAX_PAYLOAD];
} prpl_stage_frame_t;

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

/* Probe whether a Linux InfiniBand / SoftRoCE (`rxe`) device is present. */
bool prpl_detect_softroce_device(void) {
    struct stat st;
    return stat("/sys/class/infiniband", &st) == 0 && S_ISDIR(st.st_mode);
}

/* Hierarchical transport selector: POSIX SHM -> GPU IPC -> RDMA/SoftRoCE -> QUIC/TCP. */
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

/* Format W3C `traceparent` header: `00-<32hex>-<16hex>-<2hex>` (55 bytes + NUL). */
bool prpl_format_traceparent(prpl_otel_trace_ctx_t ctx, char *out, size_t out_cap) {
    if (!out || out_cap < 56u) {
        return false;
    }
    int n = snprintf(out, out_cap, "00-%016llx%016llx-%016llx-%02x",
                     (unsigned long long)ctx.trace_hi, (unsigned long long)ctx.trace_lo,
                     (unsigned long long)ctx.span_id, (unsigned)ctx.flags);
    return n == 55;
}

static bool prpl_parse_lower_hex_u64(const char *s, size_t len, uint64_t *out) {
    uint64_t v = 0u;
    for (size_t i = 0u; i < len; ++i) {
        char c = s[i];
        uint64_t d;
        if (c >= '0' && c <= '9') {
            d = (uint64_t)(c - '0');
        } else if (c >= 'a' && c <= 'f') {
            d = (uint64_t)(c - 'a' + 10);
        } else {
            return false;
        }
        v = (v << 4u) | d;
    }
    *out = v;
    return true;
}

static bool prpl_parse_tp_parts(const char *hdr, uint64_t *ver, uint64_t *hi, uint64_t *lo,
                                uint64_t *span, uint64_t *flags) {
    if (hdr[2] != '-' || hdr[35] != '-' || hdr[52] != '-')
        return false;
    return prpl_parse_lower_hex_u64(hdr, 2u, ver) && prpl_parse_lower_hex_u64(hdr + 3, 16u, hi) &&
           prpl_parse_lower_hex_u64(hdr + 19, 16u, lo) &&
           prpl_parse_lower_hex_u64(hdr + 36, 16u, span) &&
           prpl_parse_lower_hex_u64(hdr + 53, 2u, flags);
}

/* Parse W3C `traceparent` header into `prpl_otel_trace_ctx_t`. */
bool prpl_parse_traceparent(const char *hdr, prpl_otel_trace_ctx_t *out) {
    if (!hdr || !out || strlen(hdr) != 55u) {
        return false;
    }
    uint64_t ver = 0u, hi = 0u, lo = 0u, span = 0u, flags = 0u;
    if (!prpl_parse_tp_parts(hdr, &ver, &hi, &lo, &span, &flags)) {
        return false;
    }
    if (ver != 0u || (hi == 0u && lo == 0u) || span == 0u) {
        return false;
    }
    out->trace_hi = hi;
    out->trace_lo = lo;
    out->span_id = span;
    out->flags = (uint8_t)flags;
    return true;
}

static uint8_t g_prpl_cluster_key[32] = {
    0x70, 0x72, 0x70, 0x6c, 0x2d, 0x63, 0x6c, 0x75, 0x73, 0x74, 0x65, 0x72, 0x2d, 0x6d, 0x61, 0x63,
    0x2d, 0x6b, 0x65, 0x79, 0x2d, 0x76, 0x31, 0x2d, 0x64, 0x65, 0x66, 0x61, 0x75, 0x6c, 0x74, 0x21,
};
static size_t g_prpl_cluster_key_len = 32u;

void prpl_cluster_set_key(const uint8_t *key, size_t len) {
    if (!key || len == 0u) {
        return;
    }
    size_t n = len > sizeof(g_prpl_cluster_key) ? sizeof(g_prpl_cluster_key) : len;
    memcpy(g_prpl_cluster_key, key, n);
    g_prpl_cluster_key_len = n;
}

static uint32_t prpl_cluster_keyed_mac(const uint8_t *data, size_t len, uint32_t domain) {
    /* Keyed ipad/opad MAC over full frame/checkpoint bytes (R15). */
    const uint8_t *k = g_prpl_cluster_key;
    size_t klen = g_prpl_cluster_key_len;
    uint64_t h1 = UINT64_C(0x6a09e667f3bcc908) ^ ((uint64_t)domain << 32);
    uint64_t h2 = UINT64_C(0xbb67ae8584caa73b) ^ (uint64_t)len;
    for (size_t i = 0; i < klen; ++i) {
        h1 = (h1 ^ ((uint64_t)k[i] ^ 0x36u)) * UINT64_C(0x100000001b3);
        h2 = (h2 ^ ((uint64_t)k[i] ^ 0x5cu)) * UINT64_C(0x100000001b3);
    }
    for (size_t i = 0; i < len; ++i) {
        h1 = (h1 ^ (uint64_t)data[i]) * UINT64_C(0x100000001b3);
        h1 ^= h1 >> 33;
    }
    uint64_t out = (h2 ^ h1) * UINT64_C(0xff51afd7ed558ccd);
    out ^= out >> 33;
    return (uint32_t)(out ^ (out >> 32));
}

static uint32_t prpl_stage_frame_mac(const prpl_stage_frame_t *frame) {
    /* Covers magic, transport, epoch, payload_len, stage_name, trace_ctx, and payload (R15). */
    prpl_stage_frame_t tmp = *frame;
    tmp.checksum = 0u;
    size_t mac_len = offsetof(prpl_stage_frame_t, payload) + tmp.payload_len;
    return prpl_cluster_keyed_mac((const uint8_t *)&tmp, mac_len, 0x53544731u);
}

static uint32_t prpl_ckpt_mac(const prpl_task_checkpoint_t *ckpt) {
    /* Covers magic, fn_id, state_id, epoch, parent_sha256, trace_ctx, region_len, region_data. */
    prpl_task_checkpoint_t tmp = *ckpt;
    tmp.checksum = 0u;
    size_t mac_len = offsetof(prpl_task_checkpoint_t, region_data) + tmp.region_len;
    return prpl_cluster_keyed_mac((const uint8_t *)&tmp, mac_len, 0x434b5054u);
}

/* Build and authenticate a `@stage("name")` wire frame carrying W3C OTel trace context. */
prpl_node_error_t prpl_stage_frame_pack(prpl_stage_frame_t *frame, const char *stage_name,
                                        prpl_transport_kind_t transport, uint32_t epoch,
                                        prpl_otel_trace_ctx_t trace_ctx, const uint8_t *payload,
                                        uint32_t payload_len) {
    if (!frame || !stage_name || payload_len > PRPL_STAGE_MAX_PAYLOAD) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    memset(frame, 0, sizeof(*frame));
    frame->magic = PRPL_STAGE_MAGIC;
    frame->transport = (uint32_t)transport;
    frame->epoch = epoch;
    frame->payload_len = payload_len;
    snprintf(frame->stage_name, sizeof(frame->stage_name), "%s", stage_name);
    frame->trace_ctx = trace_ctx;
    if (payload_len > 0u && payload != NULL) {
        memcpy(frame->payload, payload, payload_len);
    }
    frame->checksum = prpl_stage_frame_mac(frame);
    return PRPL_NODE_OK;
}

prpl_node_error_t prpl_stage_frame_verify(const prpl_stage_frame_t *frame, uint32_t min_epoch) {
    if (!frame || frame->magic != PRPL_STAGE_MAGIC || frame->payload_len > PRPL_STAGE_MAX_PAYLOAD) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    if (frame->epoch < min_epoch) {
        return PRPL_NODE_ERR_PARTITIONED;
    }
    if (prpl_stage_frame_mac(frame) != frame->checksum) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    return PRPL_NODE_OK;
}

bool prpl_cluster_mac_self_test(void) {
    prpl_stage_frame_t frame;
    prpl_otel_trace_ctx_t tctx = {.trace_hi = 11u, .trace_lo = 22u, .span_id = 33u, .flags = 1u};
    const uint8_t msg[] = "payload";
    if (prpl_stage_frame_pack(&frame, "worker", PRPL_TRANSPORT_QUIC_TCP, 7u, tctx, msg, 7u) !=
        PRPL_NODE_OK) {
        return false;
    }
    if (prpl_stage_frame_verify(&frame, 7u) != PRPL_NODE_OK) {
        return false;
    }
    frame.trace_ctx.span_id ^= 1u;
    return prpl_stage_frame_verify(&frame, 7u) == PRPL_NODE_ERR_CORRUPT_CKPT;
}

/* Transport 1: Real POSIX Shared Memory (`shm_open` + `ftruncate` + `mmap`) zero-copy exchange. */
prpl_node_error_t prpl_shm_publish_frame(const char *shm_name, const prpl_stage_frame_t *frame) {
    if (!shm_name || !frame) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    int fd = shm_open(shm_name, O_CREAT | O_RDWR, 0600);
    if (fd < 0) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    if (ftruncate(fd, (off_t)sizeof(*frame)) != 0) {
        close(fd);
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    void *mem = mmap(NULL, sizeof(*frame), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (mem == MAP_FAILED) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    memcpy(mem, frame, sizeof(*frame));
    munmap(mem, sizeof(*frame));
    return PRPL_NODE_OK;
}

prpl_node_error_t prpl_shm_consume_frame(const char *shm_name, prpl_stage_frame_t *out,
                                         uint32_t min_epoch) {
    if (!shm_name || !out) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    int fd = shm_open(shm_name, O_RDONLY, 0600);
    if (fd < 0) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    struct stat st;
    if (fstat(fd, &st) != 0 || st.st_size < (off_t)sizeof(*out)) {
        close(fd);
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    void *mem = mmap(NULL, sizeof(*out), PROT_READ, MAP_SHARED, fd, 0);
    close(fd);
    if (mem == MAP_FAILED) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    memcpy(out, mem, sizeof(*out));
    munmap(mem, sizeof(*out));
    shm_unlink(shm_name);
    return prpl_stage_frame_verify(out, min_epoch);
}

static bool prpl_write_all(int fd, const uint8_t *buf, size_t len) {
    size_t sent = 0;
#ifdef MSG_NOSIGNAL
    int flags = MSG_NOSIGNAL;
#else
    int flags = 0;
#endif
    while (sent < len) {
        ssize_t n = send(fd, buf + sent, len - sent, flags);
        if (n < 0) {
            if (errno == EINTR) {
                continue;
            }
            return false;
        }
        if (n == 0) {
            return false;
        }
        sent += (size_t)n;
    }
    return true;
}

static prpl_node_error_t prpl_read_all(int fd, uint8_t *buf, size_t len) {
    size_t got = 0;
    while (got < len) {
        ssize_t n = recv(fd, buf + got, len - got, 0);
        if (n < 0) {
            if (errno == EINTR) {
                continue;
            }
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                return PRPL_NODE_ERR_TIMEOUT;
            }
            return PRPL_NODE_ERR_DISCONNECTED;
        }
        if (n == 0) {
            return PRPL_NODE_ERR_DISCONNECTED;
        }
        got += (size_t)n;
    }
    return PRPL_NODE_OK;
}

/* Resolve `host:port` via `getaddrinfo` and connect with TCP_NODELAY and timeouts (Task 16.4). */
int prpl_tcp_connect_host(const char *host_port, uint32_t timeout_ms) {
    if (!host_port || !host_port[0]) {
        return -1;
    }
    const char *colon = strrchr(host_port, ':');
    if (!colon || colon == host_port || !colon[1]) {
        return -1;
    }
    char host[256];
    size_t hlen = (size_t)(colon - host_port);
    if (hlen >= sizeof(host)) {
        return -1;
    }
    memcpy(host, host_port, hlen);
    host[hlen] = '\0';
    const char *port_str = colon + 1;

    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(host, port_str, &hints, &res) != 0 || !res) {
        return -1;
    }
    int fd = -1;
    for (struct addrinfo *ai = res; ai != NULL; ai = ai->ai_next) {
        int s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s < 0) {
            continue;
        }
        struct timeval tv;
        tv.tv_sec = (time_t)(timeout_ms / 1000u);
        tv.tv_usec = (suseconds_t)((timeout_ms % 1000u) * 1000u);
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        int one = 1;
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
        if (connect(s, ai->ai_addr, ai->ai_addrlen) == 0) {
            fd = s;
            break;
        }
        close(s);
    }
    freeaddrinfo(res);
    return fd;
}

prpl_node_error_t prpl_tcp_stage_rpc_host(const char *host_port, uint32_t timeout_ms,
                                          const prpl_stage_frame_t *req, prpl_stage_frame_t *resp,
                                          uint32_t min_epoch) {
    if (!req || !resp) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    int fd = prpl_tcp_connect_host(host_port, timeout_ms);
    if (fd < 0) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    if (!prpl_write_all(fd, (const uint8_t *)req, sizeof(*req))) {
        close(fd);
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    prpl_node_error_t rerr = prpl_read_all(fd, (uint8_t *)resp, sizeof(*resp));
    close(fd);
    if (rerr != PRPL_NODE_OK) {
        return rerr;
    }
    return prpl_stage_frame_verify(resp, min_epoch);
}

/* Transport 2: Real TCP loopback (`127.0.0.1`) stage RPC client with timeout & NodeError mapping.
 */
prpl_node_error_t prpl_tcp_stage_rpc(uint16_t port, uint32_t timeout_ms,
                                     const prpl_stage_frame_t *req, prpl_stage_frame_t *resp,
                                     uint32_t min_epoch) {
    if (!req || !resp) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    struct timeval tv;
    tv.tv_sec = (time_t)(timeout_ms / 1000u);
    tv.tv_usec = (suseconds_t)((timeout_ms % 1000u) * 1000u);
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        int e = errno;
        close(fd);
        return (e == ETIMEDOUT || e == EAGAIN) ? PRPL_NODE_ERR_TIMEOUT : PRPL_NODE_ERR_DISCONNECTED;
    }
    if (!prpl_write_all(fd, (const uint8_t *)req, sizeof(*req))) {
        close(fd);
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    prpl_node_error_t rerr = prpl_read_all(fd, (uint8_t *)resp, sizeof(*resp));
    close(fd);
    if (rerr != PRPL_NODE_OK) {
        return rerr;
    }
    return prpl_stage_frame_verify(resp, min_epoch);
}

/* Transport 3: Real UDP/QUIC-framed loopback (`127.0.0.1`) datagram stage RPC with timeout. */
prpl_node_error_t prpl_quic_dgram_stage_rpc(uint16_t port, uint32_t timeout_ms,
                                            const prpl_stage_frame_t *req, prpl_stage_frame_t *resp,
                                            uint32_t min_epoch) {
    if (!req || !resp) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    int fd = socket(AF_INET, SOCK_DGRAM, 0);
    if (fd < 0) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    struct timeval tv;
    tv.tv_sec = (time_t)(timeout_ms / 1000u);
    tv.tv_usec = (suseconds_t)((timeout_ms % 1000u) * 1000u);
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));

    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);

    if (connect(fd, (const struct sockaddr *)&addr, (socklen_t)sizeof(addr)) != 0) {
        close(fd);
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    size_t wire_len = offsetof(prpl_stage_frame_t, payload) + req->payload_len;
#ifdef MSG_NOSIGNAL
    int sflags = MSG_NOSIGNAL;
#else
    int sflags = 0;
#endif
    ssize_t sent = send(fd, req, wire_len, sflags);
    if (sent != (ssize_t)wire_len) {
        close(fd);
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    memset(resp, 0, sizeof(*resp));
    ssize_t got = recv(fd, resp, sizeof(*resp), 0);
    int err = errno;
    close(fd);
    if (got < 0) {
        return (err == EAGAIN || err == EWOULDBLOCK) ? PRPL_NODE_ERR_TIMEOUT
                                                     : PRPL_NODE_ERR_DISCONNECTED;
    }
    if ((size_t)got < offsetof(prpl_stage_frame_t, payload)) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    return prpl_stage_frame_verify(resp, min_epoch);
}

/* Task 12.3: Closed-value task checkpoint serialization, atomic disk write & verified resume. */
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
    out->checksum = prpl_ckpt_mac(out);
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
    if (prpl_ckpt_mac(ckpt) != ckpt->checksum) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    return PRPL_NODE_OK;
}

static int prpl_sync_file_handle(FILE *fp) {
#if !defined(_WIN32)
    int fd = fileno(fp);
    if (fd < 0)
        return 0;
#if defined(__APPLE__) && defined(F_FULLFSYNC)
    return fcntl(fd, F_FULLFSYNC) == 0 ? 0 : fsync(fd);
#else
    return fsync(fd);
#endif
#else
    (void)fp;
    return 0;
#endif
}

static void prpl_sync_parent_dir(const char *path) {
#if !defined(_WIN32)
    const char *slash = strrchr(path, '/');
    char dir_path[512];
    if (!slash || (size_t)(slash - path) >= sizeof(dir_path) - 1u)
        return;
    size_t dlen = (size_t)(slash - path);
    memcpy(dir_path, path, dlen == 0u ? 1u : dlen);
    dir_path[dlen == 0u ? 1u : dlen] = '\0';
    int dfd = open(dir_path, O_RDONLY);
    if (dfd >= 0) {
        (void)fsync(dfd);
        close(dfd);
    }
#else
    (void)path;
#endif
}

prpl_node_error_t prpl_checkpoint_write_file(const char *path, const prpl_task_checkpoint_t *ckpt) {
    if (!path || !ckpt) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    char tmp_path[512];
    int n = snprintf(tmp_path, sizeof(tmp_path), "%s.tmp.%d", path, (int)getpid());
    if (n <= 0 || (size_t)n >= sizeof(tmp_path)) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    FILE *fp = fopen(tmp_path, "wb");
    if (!fp) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    size_t wrote = fwrite(ckpt, 1u, sizeof(*ckpt), fp);
    int flush_rc = fflush(fp);
    int sync_rc = prpl_sync_file_handle(fp);
    int close_rc = fclose(fp);
    if (wrote != sizeof(*ckpt) || flush_rc != 0 || sync_rc != 0 || close_rc != 0) {
        unlink(tmp_path);
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    if (rename(tmp_path, path) != 0) {
        unlink(tmp_path);
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    prpl_sync_parent_dir(path);
    return PRPL_NODE_OK;
}

prpl_node_error_t prpl_checkpoint_read_file(const char *path, prpl_task_checkpoint_t *out,
                                            const uint8_t expected_parent_sha256[32],
                                            uint32_t min_epoch) {
    if (!path || !out) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    FILE *fp = fopen(path, "rb");
    if (!fp) {
        return PRPL_NODE_ERR_DISCONNECTED;
    }
    size_t got = fread(out, 1u, sizeof(*out), fp);
    fclose(fp);
    if (got != sizeof(*out)) {
        return PRPL_NODE_ERR_CORRUPT_CKPT;
    }
    return prpl_checkpoint_verify_and_resume(out, expected_parent_sha256, min_epoch);
}

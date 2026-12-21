/* Task 8.9: Hardware-speed OpenTelemetry runtime (`mode = off` -> 0 ns,
 * compile-time interned 32-bit span IDs, lock-free SPSC ring with atomic
 * drop counter, RDTSC/CNTVCT_EL0 timer, and zero-alloc binary OTLP batcher).
 */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"

#include <fcntl.h>
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

void prpl_otel_init(prpl_otel_ring_t *ring, prpl_otel_mode_t mode) {
    if (!ring) {
        return;
    }
    memset(ring, 0, sizeof(*ring));
    ring->mode = mode;
    atomic_init(&ring->head, 0u);
    atomic_init(&ring->tail, 0u);
    atomic_init(&ring->dropped_spans, 0u);
}

uint32_t prpl_otel_intern_span(prpl_otel_ring_t *ring, const char *name) {
    if (!ring || !name) {
        return 0u;
    }
    for (uint32_t i = 0; i < ring->span_name_count; ++i) {
        if (ring->span_names[i] && strcmp(ring->span_names[i], name) == 0) {
            return i + 1u;
        }
    }
    if (ring->span_name_count >= PRPL_OTEL_MAX_INTERNED) {
        return 0u;
    }
    uint32_t id = ring->span_name_count++;
    ring->span_names[id] = name;
    return id + 1u;
}

const char *prpl_otel_span_name(const prpl_otel_ring_t *ring, uint32_t span_id) {
    if (!ring || span_id == 0u || span_id > ring->span_name_count) {
        return "";
    }
    return ring->span_names[span_id - 1u] ? ring->span_names[span_id - 1u] : "";
}

uint64_t prpl_otel_now_ticks(void) {
#if defined(__x86_64__) && (defined(__clang__) || defined(__GNUC__)) && !defined(CBMC)
    uint32_t lo = 0, hi = 0;
    __asm__ __volatile__("rdtsc" : "=a"(lo), "=d"(hi));
    return ((uint64_t)hi << 32u) | (uint64_t)lo;
#elif defined(__aarch64__) && (defined(__clang__) || defined(__GNUC__)) && !defined(CBMC)
    uint64_t v = 0;
    __asm__ __volatile__("mrs %0, cntvct_el0" : "=r"(v));
    return v;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ((uint64_t)ts.tv_sec * UINT64_C(1000000000)) + (uint64_t)ts.tv_nsec;
#endif
}

size_t prpl_otel_flush_batch(prpl_otel_ring_t *ring, prpl_otel_span_rec_t *out, size_t max_out) {
    if (!ring || !out || max_out == 0u) {
        return 0u;
    }
    uint32_t t = atomic_load_explicit(&ring->tail, memory_order_relaxed);
    uint32_t h = atomic_load_explicit(&ring->head, memory_order_acquire);
    size_t count = 0;
    while (t != h && count < max_out) {
        out[count++] = ring->slots[t & (PRPL_OTEL_RING_CAP - 1u)];
        t++;
    }
    atomic_store_explicit(&ring->tail, t, memory_order_release);
    return count;
}

static void put_le32(uint8_t *dst, uint32_t v) {
    dst[0] = (uint8_t)(v & 0xFFu);
    dst[1] = (uint8_t)((v >> 8u) & 0xFFu);
    dst[2] = (uint8_t)((v >> 16u) & 0xFFu);
    dst[3] = (uint8_t)((v >> 24u) & 0xFFu);
}

static void put_le64(uint8_t *dst, uint64_t v) {
    put_le32(dst, (uint32_t)(v & 0xFFFFFFFFu));
    put_le32(dst + 4u, (uint32_t)(v >> 32u));
}

/* Zero-allocation compact binary OTLP batch frame:
 * 8-byte header ("OTLP" + u32 record_count) + 20 bytes per span record
 * (u32 span_id + u64 start_ticks + u64 end_ticks).
 */
size_t prpl_otel_encode_otlp_batch(const prpl_otel_span_rec_t *recs, size_t count, uint8_t *out_buf,
                                   size_t out_cap) {
    if (!out_buf || out_cap < 8u) {
        return 0u;
    }
    size_t max_recs = (out_cap - 8u) / 20u;
    size_t n = (!recs || count == 0u) ? 0u : (count < max_recs ? count : max_recs);
    out_buf[0] = 'O';
    out_buf[1] = 'T';
    out_buf[2] = 'L';
    out_buf[3] = 'P';
    put_le32(out_buf + 4u, (uint32_t)n);
    for (size_t i = 0; i < n; ++i) {
        uint8_t *p = out_buf + 8u + (i * 20u);
        put_le32(p, recs[i].span_id);
        put_le64(p + 4u, recs[i].start_ticks);
        put_le64(p + 12u, recs[i].end_ticks);
    }
    return 8u + (n * 20u);
}

size_t prpl_otel_flush_file(prpl_otel_ring_t *ring, const char *path) {
    if (!ring || !path || ring->mode == PRPL_OTEL_OFF) {
        return 0u;
    }
    prpl_otel_span_rec_t batch[PRPL_OTEL_RING_CAP];
    uint8_t frame[8u + (PRPL_OTEL_RING_CAP * 20u)];
    size_t n = prpl_otel_flush_batch(ring, batch, PRPL_OTEL_RING_CAP);
    if (n == 0u) {
        return 0u;
    }
    size_t bytes = prpl_otel_encode_otlp_batch(batch, n, frame, sizeof(frame));
    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0600);
    if (fd < 0) {
        return 0u;
    }
    ssize_t written = write(fd, frame, bytes);
    close(fd);
    return (written == (ssize_t)bytes) ? n : 0u;
}

static size_t prpl_otel_json_escape(const char *src, char *dst, size_t cap) {
    if (!dst || cap == 0u)
        return 0u;
    size_t j = 0u;
    if (!src) {
        dst[0] = '\0';
        return 0u;
    }
    for (size_t i = 0u; src[i] != '\0' && j + 7u < cap; ++i) {
        unsigned char c = (unsigned char)src[i];
        if (c == '"' || c == '\\') {
            dst[j++] = '\\';
            dst[j++] = (char)c;
        } else if (c == '\n') {
            dst[j++] = '\\';
            dst[j++] = 'n';
        } else if (c == '\r') {
            dst[j++] = '\\';
            dst[j++] = 'r';
        } else if (c == '\t') {
            dst[j++] = '\\';
            dst[j++] = 't';
        } else if (c < 0x20u) {
            int w = snprintf(dst + j, cap - j, "\\u%04x", (unsigned)c);
            if (w > 0)
                j += (size_t)w;
        } else {
            dst[j++] = (char)c;
        }
    }
    dst[j] = '\0';
    return j;
}

size_t prpl_otel_encode_otlp_json_line(const prpl_otel_rich_span_t *sp, char *out, size_t out_cap) {
    if (!sp || !out || out_cap < 128u) {
        return 0u;
    }
    uint64_t dur_ns =
        (sp->end_mono_ns >= sp->start_mono_ns) ? (sp->end_mono_ns - sp->start_mono_ns) : 0u;
    char name_esc[192], node_esc[128], tr_esc[64];
    prpl_otel_json_escape(sp->name ? sp->name : "span", name_esc, sizeof(name_esc));
    prpl_otel_json_escape(sp->node_id ? sp->node_id : "local", node_esc, sizeof(node_esc));
    prpl_otel_json_escape(sp->transport ? sp->transport : "local", tr_esc, sizeof(tr_esc));
    int n = snprintf(out, out_cap,
                     "{\"trace_id\":\"%016" PRIx64 "%016" PRIx64 "\",\"span_id\":\"%016" PRIx64
                     "\",\"parent_span_id\":\"%016" PRIx64 "\",\"name\":\"%s\",\"node_id\":\"%s\","
                     "\"transport\":\"%s\",\"start_time_unix_nano\":%" PRIu64
                     ",\"end_time_unix_nano\":%" PRIu64 ",\"duration_ns\":%" PRIu64
                     ",\"attributes\":{\"bytes_in\":%" PRId64 ",\"matches\":%" PRId64
                     ",\"rss_bytes\":%" PRId64 ",\"rss_peak_bytes\":%" PRId64
                     ",\"arena_resets\":%" PRIu64 "}}\n",
                     sp->trace_hi, sp->trace_lo, sp->span_id, sp->parent_span_id, name_esc,
                     node_esc, tr_esc, sp->start_unix_ns, sp->end_unix_ns, dur_ns, sp->bytes_in,
                     sp->matches, sp->rss_bytes, sp->rss_peak_bytes, sp->arena_resets);
    if (n <= 0 || (size_t)n >= out_cap) {
        return 0u;
    }
    return (size_t)n;
}

bool prpl_otel_flush_otlp_json_file(const prpl_otel_rich_span_t *spans, size_t count,
                                    const char *path, bool append) {
    if (!spans || count == 0u || !path) {
        return false;
    }
    int flags = O_WRONLY | O_CREAT | (append ? O_APPEND : O_TRUNC);
    int fd = open(path, flags, 0600);
    if (fd < 0) {
        return false;
    }
    char line[1024];
    bool ok = true;
    for (size_t i = 0; i < count; ++i) {
        size_t len = prpl_otel_encode_otlp_json_line(&spans[i], line, sizeof(line));
        if (len > 0u) {
            ssize_t w = write(fd, line, len);
            if (w != (ssize_t)len) {
                ok = false;
                break;
            }
        }
    }
    close(fd);
    return ok;
}

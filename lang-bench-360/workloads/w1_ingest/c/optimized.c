#define _GNU_SOURCE
#include <fcntl.h>
#include <immintrin.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

static inline uint64_t mix64(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}

static inline const char *find_nl_avx2(const char *p, const char *end) {
#ifdef __AVX2__
    const __m256i nl = _mm256_set1_epi8('\n');
    while (p + 32 <= end) {
        __m256i chunk = _mm256_loadu_si256((const __m256i *)p);
        uint32_t mask = (uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(chunk, nl));
        if (mask) return p + __builtin_ctz(mask);
        p += 32;
    }
#endif
    while (p < end) {
        if (*p == '\n') return p;
        p++;
    }
    return end;
}

static inline int64_t parse_u64_fast(const char **pp) {
    const char *p = *pp;
    int64_t v = 0;
    while ((unsigned)(*p - '0') < 10u) {
        v = v * 10 + (*p - '0');
        p++;
    }
    *pp = p;
    return v;
}

typedef struct {
    const char *base;
    size_t start;
    size_t end;
    int64_t total;
    int64_t matched;
    int64_t sum_lat;
    int64_t max_lat;
    int64_t sum_bytes;
    uint64_t hash;
} WorkerArgs;

static void *worker_fn(void *arg) {
    WorkerArgs *w = (WorkerArgs *)arg;
    const char *p = w->base + w->start;
    const char *end = w->base + w->end;
    int64_t total = 0, matched = 0, sum_lat = 0, max_lat = 0, sum_bytes = 0;
    uint64_t hash = 0;

    while (p < end) {
        const char *nl = find_nl_avx2(p, end);
        if (p < nl && *p == '{') {
            total++;
            // Fast positional scan for schema: {"ts":...,"svc":"...","lvl":"...","lat":...,"bytes":...
            const char *q = p + 6; // after {"ts":
            int64_t ts = parse_u64_fast(&q);
            // ,"svc":"
            q += 8;
            char svc0 = *q;
            int svc_ok = (svc0 == 'c' && memcmp(q, "checkout\"", 9) == 0) ||
                         (svc0 == 'b' && memcmp(q, "billing\"", 8) == 0);
            if (svc_ok) {
                q += (svc0 == 'c') ? 9 : 8;
                // ,"lvl":"
                q += 8;
                char lvl0 = *q;
                int lvl_ok = (lvl0 == 'e' && memcmp(q, "error\"", 6) == 0) ||
                             (lvl0 == 'w' && memcmp(q, "warn\"", 5) == 0);
                if (lvl_ok) {
                    q += (lvl0 == 'e') ? 6 : 5;
                    // ,"lat":
                    q += 7;
                    int64_t lat = parse_u64_fast(&q);
                    if (lat >= 250) {
                        // ,"bytes":
                        q += 9;
                        int64_t bytes = parse_u64_fast(&q);
                        matched++;
                        sum_lat += lat;
                        if (lat > max_lat) max_lat = lat;
                        sum_bytes += bytes;
                        hash ^= mix64((uint64_t)ts ^ ((uint64_t)lat << 17) ^ ((uint64_t)bytes << 33));
                    }
                }
            }
        }
        p = (nl < end) ? (nl + 1) : end;
    }

    w->total = total;
    w->matched = matched;
    w->sum_lat = sum_lat;
    w->max_lat = max_lat;
    w->sum_bytes = sum_bytes;
    w->hash = hash;
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 2) return 1;
    int fd = open(argv[1], O_RDONLY);
    if (fd < 0) { perror("open"); return 1; }
    struct stat st;
    if (fstat(fd, &st) < 0) { perror("fstat"); close(fd); return 1; }
    size_t sz = (size_t)st.st_size;
    const char *data = mmap(NULL, sz, PROT_READ, MAP_PRIVATE, fd, 0);
    if (data == MAP_FAILED) { perror("mmap"); close(fd); return 1; }
    madvise((void *)data, sz, MADV_SEQUENTIAL);

    int nthreads = 8;
    if (sz < 1024 * 1024) nthreads = 1;
    pthread_t threads[16];
    WorkerArgs args[16];

    size_t cur = 0;
    size_t chunk = sz / (size_t)nthreads;
    for (int i = 0; i < nthreads; i++) {
        size_t s = cur;
        size_t e = (i == nthreads - 1) ? sz : (s + chunk);
        if (e < sz) {
            while (e < sz && data[e] != '\n') e++;
            if (e < sz) e++;
        }
        args[i].base = data;
        args[i].start = s;
        args[i].end = e;
        cur = e;
        pthread_create(&threads[i], NULL, worker_fn, &args[i]);
    }

    int64_t total = 0, matched = 0, sum_lat = 0, max_lat = 0, sum_bytes = 0;
    uint64_t hash = 0x14650fb0739d0383ULL;
    for (int i = 0; i < nthreads; i++) {
        pthread_join(threads[i], NULL);
        total += args[i].total;
        matched += args[i].matched;
        sum_lat += args[i].sum_lat;
        if (args[i].max_lat > max_lat) max_lat = args[i].max_lat;
        sum_bytes += args[i].sum_bytes;
        hash ^= args[i].hash;
    }

    munmap((void *)data, sz);
    close(fd);
    printf("W1 total=%lld matched=%lld sum_lat=%lld max_lat=%lld sum_bytes=%lld hash=%016llx\n",
           (long long)total, (long long)matched, (long long)sum_lat,
           (long long)max_lat, (long long)sum_bytes, (unsigned long long)hash);
    return 0;
}

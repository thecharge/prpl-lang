#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    int64_t n = (argc > 1) ? atoll(argv[1]) : 1000000;
    uint32_t *restrict a = (uint32_t *)malloc((size_t)n * sizeof(uint32_t));
    uint32_t *restrict b = (uint32_t *)malloc((size_t)n * sizeof(uint32_t));
    if (!a || !b) return 1;

    uint32_t c0[2048] = {0}, c1[2048] = {0}, c2[1024] = {0};
    uint64_t rng = 0x123456789ABCDEF0ULL;
    for (int64_t i = 0; i < n; i++) {
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        uint32_t v = (uint32_t)(rng >> 32);
        a[i] = v;
        c0[v & 2047u]++;
        c1[(v >> 11) & 2047u]++;
        c2[v >> 22]++;
    }

    uint32_t s0 = 0, s1 = 0, s2 = 0;
    for (int k = 0; k < 2048; k++) {
        uint32_t t0 = c0[k]; c0[k] = s0; s0 += t0;
        uint32_t t1 = c1[k]; c1[k] = s1; s1 += t1;
    }
    for (int k = 0; k < 1024; k++) {
        uint32_t t2 = c2[k]; c2[k] = s2; s2 += t2;
    }

    for (int64_t i = 0; i < n; i++) { uint32_t v = a[i]; b[c0[v & 2047u]++] = v; }
    for (int64_t i = 0; i < n; i++) { uint32_t v = b[i]; a[c1[(v >> 11) & 2047u]++] = v; }
    for (int64_t i = 0; i < n; i++) { uint32_t v = a[i]; b[c2[v >> 22]++] = v; }

    uint64_t checksum = 0x9E3779B97F4A7C15ULL;
    int sorted = 1;
    uint32_t prev = 0;
    for (int64_t i = 0; i < n; i++) {
        uint32_t v = b[i];
        if (i > 0 && v < prev) sorted = 0;
        prev = v;
        checksum = checksum * 31ULL + (uint64_t)v;
    }
    printf("W6 pixels=%lld sorted=%d min=%u mid=%u max=%u checksum=%016llx\n",
           (long long)n, sorted, b[0], b[n / 2], b[n - 1], (unsigned long long)checksum);
    free(a); free(b);
    return sorted ? 0 : 2;
}

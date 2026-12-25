#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    int64_t n = (argc > 1) ? atoll(argv[1]) : 1000000;
    uint32_t *src = (uint32_t *)malloc((size_t)n * sizeof(uint32_t));
    uint32_t *dst = (uint32_t *)malloc((size_t)n * sizeof(uint32_t));
    if (!src || !dst) return 1;

    uint64_t rng = 0x123456789ABCDEF0ULL;
    for (int64_t i = 0; i < n; i++) {
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        src[i] = (uint32_t)(rng >> 32);
    }

    uint32_t counts[256];
    for (int shift = 0; shift < 32; shift += 8) {
        memset(counts, 0, sizeof(counts));
        for (int64_t i = 0; i < n; i++) counts[(src[i] >> shift) & 255u]++;
        uint32_t sum = 0;
        for (int b = 0; b < 256; b++) { uint32_t c = counts[b]; counts[b] = sum; sum += c; }
        for (int64_t i = 0; i < n; i++) {
            uint32_t v = src[i];
            dst[counts[(v >> shift) & 255u]++] = v;
        }
        uint32_t *tmp = src; src = dst; dst = tmp;
    }

    uint64_t checksum = 0x9E3779B97F4A7C15ULL;
    int sorted = 1;
    for (int64_t i = 0; i < n; i++) {
        if (i > 0 && src[i] < src[i - 1]) sorted = 0;
        checksum = checksum * 31ULL + (uint64_t)src[i];
    }
    printf("W6 pixels=%lld sorted=%d min=%u mid=%u max=%u checksum=%016llx\n",
           (long long)n, sorted, src[0], src[n / 2], src[n - 1], (unsigned long long)checksum);
    free(src); free(dst);
    return sorted ? 0 : 2;
}

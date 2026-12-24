#include <stdint.h>
#include <stdio.h>
#include <string.h>

static uint64_t fnv1a(const char *s, size_t n) {
    uint64_t h = 0xcbf29ce484222325ULL;
    for (size_t i = 0; i < n; i++) {
        h ^= (uint8_t)s[i];
        h *= 0x100000001b3ULL;
    }
    return h;
}

int main(int argc, char **argv) {
    const char *input = (argc > 1) ? argv[1] : "prpl-lang-bench-360-edge-payload";
    size_t n = strlen(input);
    uint64_t h = fnv1a(input, n);
    printf("{\"workload\":\"W5\",\"len\":%zu,\"fnv1a\":\"%016llx\"}\n", n, (unsigned long long)h);
    return 0;
}

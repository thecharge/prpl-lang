#include <stdint.h>
#include <string.h>
#include <unistd.h>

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
    char buf[128];
    const char *hex = "0123456789abcdef";
    int pos = 0;
    const char *p1 = "{\"workload\":\"W5\",\"len\":";
    while (*p1) buf[pos++] = *p1++;
    char num[24];
    int np = 0;
    size_t v = n;
    if (v == 0) num[np++] = '0';
    while (v > 0) { num[np++] = (char)('0' + (v % 10)); v /= 10; }
    while (np > 0) buf[pos++] = num[--np];
    const char *p2 = ",\"fnv1a\":\"";
    while (*p2) buf[pos++] = *p2++;
    for (int i = 15; i >= 0; i--) buf[pos++] = hex[(h >> (i * 4)) & 0xF];
    buf[pos++] = '"'; buf[pos++] = '}'; buf[pos++] = '\n';
    ssize_t r = write(1, buf, (size_t)pos);
    return r < 0 ? 1 : 0;
}

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint64_t mix64(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}

static int parse_int_after(const char *line, const char *key, int64_t *out) {
    const char *p = strstr(line, key);
    if (!p) return 0;
    p += strlen(key);
    char *end = NULL;
    *out = strtoll(p, &end, 10);
    return end != p;
}

static int parse_str_after(const char *line, const char *key, char *buf, size_t cap) {
    const char *p = strstr(line, key);
    if (!p) return 0;
    p += strlen(key);
    size_t n = 0;
    while (*p && *p != '"' && n + 1 < cap) {
        buf[n++] = *p++;
    }
    buf[n] = '\0';
    return *p == '"';
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s <ndjson_file>\n", argv[0]);
        return 1;
    }
    FILE *f = fopen(argv[1], "rb");
    if (!f) {
        perror("fopen");
        return 1;
    }

    char line[1024];
    int64_t total = 0, matched = 0, sum_lat = 0, max_lat = 0, sum_bytes = 0;
    uint64_t hash = 0x14650fb0739d0383ULL;

    while (fgets(line, sizeof(line), f)) {
        if (line[0] != '{') continue;
        total++;
        char svc[32], lvl[16];
        int64_t ts = 0, lat = 0, bytes = 0;
        if (!parse_int_after(line, "\"ts\":", &ts)) continue;
        if (!parse_str_after(line, "\"svc\":\"", svc, sizeof(svc))) continue;
        if (!parse_str_after(line, "\"lvl\":\"", lvl, sizeof(lvl))) continue;
        if (!parse_int_after(line, "\"lat\":", &lat)) continue;
        if (!parse_int_after(line, "\"bytes\":", &bytes)) continue;

        int lvl_ok = (strcmp(lvl, "error") == 0 || strcmp(lvl, "warn") == 0);
        int svc_ok = (strcmp(svc, "checkout") == 0 || strcmp(svc, "billing") == 0);
        if (lvl_ok && svc_ok && lat >= 250) {
            matched++;
            sum_lat += lat;
            if (lat > max_lat) max_lat = lat;
            sum_bytes += bytes;
            hash ^= mix64((uint64_t)ts ^ ((uint64_t)lat << 17) ^ ((uint64_t)bytes << 33));
        }
    }
    fclose(f);
    printf("W1 total=%lld matched=%lld sum_lat=%lld max_lat=%lld sum_bytes=%lld hash=%016llx\n",
           (long long)total, (long long)matched, (long long)sum_lat,
           (long long)max_lat, (long long)sum_bytes, (unsigned long long)hash);
    return 0;
}

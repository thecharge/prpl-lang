module w1;
import std::io;
import libc;

fn ulong mix64(ulong x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9UL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebUL;
    x ^= x >> 31;
    return x;
}

fn bool parse_int_after(char* line, ZString key, long* out) {
    char* p = libc::strstr((ZString)line, key);
    if (!p) return false;
    p += (long)libc::strlen(key);
    char* end = null;
    *out = libc::strtol((ZString)p, &end, 10);
    return end != p;
}

fn bool parse_str_after(char* line, ZString key, char* buf, usz cap) {
    char* p = libc::strstr((ZString)line, key);
    if (!p) return false;
    p += (long)libc::strlen(key);
    usz n = 0;
    while (*p != 0 && *p != '"' && n + 1 < cap) {
        buf[n++] = *p++;
    }
    buf[n] = 0;
    return *p == '"';
}

fn int main(int argc, char** argv) {
    if (argc < 2) return 1;
    CFile f = libc::fopen((ZString)argv[1], "rb");
    if (!f) return 1;

    char[1024] line;
    long total = 0;
    long matched = 0;
    long sum_lat = 0;
    long max_lat = 0;
    long sum_bytes = 0;
    ulong hash = 0x14650fb0739d0383UL;

    while (libc::fgets(&line[0], 1024, f) != null) {
        if (line[0] != '{') continue;
        total++;
        char[32] svc;
        char[16] lvl;
        long ts = 0;
        long lat = 0;
        long bytes = 0;
        if (!parse_int_after(&line[0], "\"ts\":", &ts)) continue;
        if (!parse_str_after(&line[0], "\"svc\":\"", &svc[0], 32)) continue;
        if (!parse_str_after(&line[0], "\"lvl\":\"", &lvl[0], 16)) continue;
        if (!parse_int_after(&line[0], "\"lat\":", &lat)) continue;
        if (!parse_int_after(&line[0], "\"bytes\":", &bytes)) continue;

        bool lvl_ok = libc::strcmp((ZString)&lvl[0], "error") == 0 || libc::strcmp((ZString)&lvl[0], "warn") == 0;
        bool svc_ok = libc::strcmp((ZString)&svc[0], "checkout") == 0 || libc::strcmp((ZString)&svc[0], "billing") == 0;
        if (lvl_ok && svc_ok && lat >= 250) {
            matched++;
            sum_lat += lat;
            if (lat > max_lat) max_lat = lat;
            sum_bytes += bytes;
            hash ^= mix64((ulong)ts ^ ((ulong)lat << 17) ^ ((ulong)bytes << 33));
        }
    }
    libc::fclose(f);
    libc::printf("W1 total=%lld matched=%lld sum_lat=%lld max_lat=%lld sum_bytes=%lld hash=%016llx\n",
                 total, matched, sum_lat, max_lat, sum_bytes, hash);
    return 0;
}

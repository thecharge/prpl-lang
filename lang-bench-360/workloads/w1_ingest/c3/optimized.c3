module w1_opt;
import libc;
import std::thread;

fn ulong mix64(ulong x) @inline {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9UL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebUL;
    x ^= x >> 31;
    return x;
}

fn long parse_u64_fast(char** pp) @inline {
    char* p = *pp;
    long v = 0;
    while ((uint)(*p - '0') < 10) {
        v = v * 10 + (long)(*p - '0');
        p++;
    }
    *pp = p;
    return v;
}

struct WorkerArgs {
    char* base;
    usz start;
    usz end;
    long total;
    long matched;
    long sum_lat;
    long max_lat;
    long sum_bytes;
    ulong hash;
}

fn int worker_fn(void* arg) {
    WorkerArgs* w = (WorkerArgs*)arg;
    char* p = w.base + w.start;
    char* end = w.base + w.end;
    long total = 0;
    long matched = 0;
    long sum_lat = 0;
    long max_lat = 0;
    long sum_bytes = 0;
    ulong hash = 0;

    while (p < end) {
        char* nl = libc::memchr(p, '\n', (usz)(end - p));
        if (!nl) nl = end;
        if (p < nl && *p == '{') {
            total++;
            char* q = p + 6;
            long ts = parse_u64_fast(&q);
            q += 8;
            char svc0 = *q;
            bool svc_ok = (svc0 == 'c' && libc::memcmp(q, "checkout\"", 9) == 0) ||
                          (svc0 == 'b' && libc::memcmp(q, "billing\"", 8) == 0);
            if (svc_ok) {
                q += (svc0 == 'c') ? 9 : 8;
                q += 8;
                char lvl0 = *q;
                bool lvl_ok = (lvl0 == 'e' && libc::memcmp(q, "error\"", 6) == 0) ||
                              (lvl0 == 'w' && libc::memcmp(q, "warn\"", 5) == 0);
                if (lvl_ok) {
                    q += (lvl0 == 'e') ? 6 : 5;
                    q += 7;
                    long lat = parse_u64_fast(&q);
                    if (lat >= 250) {
                        q += 9;
                        long bytes = parse_u64_fast(&q);
                        matched++;
                        sum_lat += lat;
                        if (lat > max_lat) max_lat = lat;
                        sum_bytes += bytes;
                        hash ^= mix64((ulong)ts ^ ((ulong)lat << 17) ^ ((ulong)bytes << 33));
                    }
                }
            }
        }
        p = (nl < end) ? (nl + 1) : end;
    }

    w.total = total;
    w.matched = matched;
    w.sum_lat = sum_lat;
    w.max_lat = max_lat;
    w.sum_bytes = sum_bytes;
    w.hash = hash;
    return 0;
}

fn int main(int argc, char** argv) {
    if (argc < 2) return 1;
    CFile f = libc::fopen((ZString)argv[1], "rb");
    if (!f) return 1;
    libc::fseek(f, 0, libc::SEEK_END);
    usz fsize = (usz)libc::ftell(f);
    libc::fseek(f, 0, libc::SEEK_SET);
    char* data = libc::malloc(fsize + 1);
    if (!data) return 1;
    usz rd = libc::fread(data, 1, fsize, f);
    libc::fclose(f);
    data[rd] = 0;

    int nthreads = (rd < 1024 * 1024) ? 1 : 8;
    Thread[8] threads;
    WorkerArgs[8] args;
    usz cur = 0;
    usz chunk = rd / (usz)nthreads;
    for (int i = 0; i < nthreads; i++) {
        usz s = cur;
        usz e = (i == nthreads - 1) ? rd : (s + chunk);
        if (e < rd) {
            while (e < rd && data[e] != '\n') e++;
            if (e < rd) e++;
        }
        args[i].base = data;
        args[i].start = s;
        args[i].end = e;
        cur = e;
        threads[i].create(&worker_fn, &args[i])!!;
    }

    long total = 0;
    long matched = 0;
    long sum_lat = 0;
    long max_lat = 0;
    long sum_bytes = 0;
    ulong hash = 0x14650fb0739d0383UL;
    for (int i = 0; i < nthreads; i++) {
        threads[i].join()!!;
        total += args[i].total;
        matched += args[i].matched;
        sum_lat += args[i].sum_lat;
        if (args[i].max_lat > max_lat) max_lat = args[i].max_lat;
        sum_bytes += args[i].sum_bytes;
        hash ^= args[i].hash;
    }
    libc::free(data);
    libc::printf("W1 total=%lld matched=%lld sum_lat=%lld max_lat=%lld sum_bytes=%lld hash=%016llx\n",
                 total, matched, sum_lat, max_lat, sum_bytes, hash);
    return 0;
}

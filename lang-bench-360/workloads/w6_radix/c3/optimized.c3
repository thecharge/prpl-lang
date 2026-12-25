module w6_opt;
import libc;
import std::core::mem;

fn int main(int argc, char** argv) {
    long n = (argc > 1) ? libc::atoll((ZString)argv[1]) : 1000000;
    uint* a = mem::new_array(uint, (usz)n);
    uint* b = mem::new_array(uint, (usz)n);
    if (!a || !b) return 1;

    uint[2048] c0;
    uint[2048] c1;
    uint[1024] c2;
    for (int k = 0; k < 2048; k++) { c0[k] = 0; c1[k] = 0; }
    for (int k = 0; k < 1024; k++) c2[k] = 0;

    ulong rng = 0x123456789ABCDEF0UL;
    for (long i = 0; i < n; i++) {
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        uint v = (uint)(rng >> 32);
        a[i] = v;
        c0[v & 2047]++;
        c1[(v >> 11) & 2047]++;
        c2[v >> 22]++;
    }

    uint s0 = 0; uint s1 = 0; uint s2 = 0;
    for (int k = 0; k < 2048; k++) {
        uint t0 = c0[k]; c0[k] = s0; s0 += t0;
        uint t1 = c1[k]; c1[k] = s1; s1 += t1;
    }
    for (int k = 0; k < 1024; k++) { uint t2 = c2[k]; c2[k] = s2; s2 += t2; }

    for (long i = 0; i < n; i++) { uint v = a[i]; b[c0[v & 2047]++] = v; }
    for (long i = 0; i < n; i++) { uint v = b[i]; a[c1[(v >> 11) & 2047]++] = v; }
    for (long i = 0; i < n; i++) { uint v = a[i]; b[c2[v >> 22]++] = v; }

    ulong checksum = 0x9E3779B97F4A7C15UL;
    int sorted = 1;
    uint prev = 0;
    for (long i = 0; i < n; i++) {
        uint v = b[i];
        if (i > 0 && v < prev) sorted = 0;
        prev = v;
        checksum = checksum * 31UL + (ulong)v;
    }
    libc::printf("W6 pixels=%lld sorted=%d min=%u mid=%u max=%u checksum=%016llx\n",
        (long)n, sorted, b[0], b[n / 2], b[n - 1], checksum);
    free(a);
    free(b);
    return sorted ? 0 : 2;
}

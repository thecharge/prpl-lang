module w6;
import libc;
import std::core::mem;

fn int main(int argc, char** argv) {
    long n = (argc > 1) ? libc::atoll((ZString)argv[1]) : 1000000;
    uint* src = mem::new_array(uint, (usz)n);
    uint* dst = mem::new_array(uint, (usz)n);
    if (!src || !dst) return 1;

    ulong rng = 0x123456789ABCDEF0UL;
    for (long i = 0; i < n; i++) {
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        src[i] = (uint)(rng >> 32);
    }

    uint[256] counts;
    for (uint pass = 0; pass < 4; pass++) {
        uint shift = pass * 8;
        for (int k = 0; k < 256; k++) counts[k] = 0;
        for (long i = 0; i < n; i++) counts[(src[i] >> shift) & 0xFF]++;
        uint sum = 0;
        for (int k = 0; k < 256; k++) {
            uint c = counts[k];
            counts[k] = sum;
            sum += c;
        }
        for (long i = 0; i < n; i++) {
            uint v = src[i];
            dst[counts[(v >> shift) & 0xFF]++] = v;
        }
        uint* tmp = src;
        src = dst;
        dst = tmp;
    }

    ulong checksum = 0x9E3779B97F4A7C15UL;
    int sorted = 1;
    uint prev = 0;
    for (long i = 0; i < n; i++) {
        uint v = src[i];
        if (i > 0 && v < prev) sorted = 0;
        prev = v;
        checksum = checksum * 31UL + (ulong)v;
    }
    libc::printf("W6 pixels=%lld sorted=%d min=%u mid=%u max=%u checksum=%016llx\n",
        (long)n, sorted, src[0], src[n / 2], src[n - 1], checksum);
    free(src);
    free(dst);
    return sorted ? 0 : 2;
}

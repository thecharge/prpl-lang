module w5_opt;
import libc;

fn ulong fnv1a(char* s, usz n) @inline {
    ulong h = 0xcbf29ce484222325UL;
    for (usz i = 0; i < n; i++) {
        h ^= (ulong)(char)s[i];
        h *= 0x100000001b3UL;
    }
    return h;
}

fn int main(int argc, char** argv) {
    ZString input = (argc > 1) ? (ZString)argv[1] : "prpl-lang-bench-360-edge-payload";
    usz n = libc::strlen(input);
    ulong h = fnv1a((char*)input, n);
    libc::printf("{\"workload\":\"W5\",\"len\":%zu,\"fnv1a\":\"%016llx\"}\n", n, h);
    return 0;
}

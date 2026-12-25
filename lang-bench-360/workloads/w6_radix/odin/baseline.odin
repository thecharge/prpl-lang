package main

import "core:fmt"
import "core:os"
import "core:strconv"

main :: proc() {
    n := 1000000
    if len(os.args) > 1 {
        if parsed, ok := strconv.parse_int(os.args[1]); ok { n = parsed }
    }
    src := make([]u32, n)
    dst := make([]u32, n)
    defer delete(src)
    defer delete(dst)

    rng: u64 = 0x123456789ABCDEF0
    for i := 0; i < n; i += 1 {
        rng = rng * 6364136223846793005 + 1442695040888963407
        src[i] = u32(rng >> 32)
    }

    counts: [256]int
    for shift: u32 = 0; shift < 32; shift += 8 {
        counts = {}
        for i := 0; i < n; i += 1 { counts[(src[i] >> shift) & 255] += 1 }
        sum := 0
        for b := 0; b < 256; b += 1 { c := counts[b]; counts[b] = sum; sum += c }
        for i := 0; i < n; i += 1 {
            v := src[i]
            bkt := (v >> shift) & 255
            dst[counts[bkt]] = v
            counts[bkt] += 1
        }
        src, dst = dst, src
    }

    checksum: u64 = 0x9E3779B97F4A7C15
    sorted := 1
    for i := 0; i < n; i += 1 {
        if i > 0 && src[i] < src[i - 1] { sorted = 0 }
        checksum = checksum * 31 + u64(src[i])
    }
    fmt.printf("W6 pixels=%d sorted=%d min=%d mid=%d max=%d checksum=%016x\n", n, sorted, src[0], src[n / 2], src[n - 1], checksum)
}

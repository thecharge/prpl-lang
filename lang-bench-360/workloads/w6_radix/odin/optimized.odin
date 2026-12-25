package main

import "core:fmt"
import "core:os"
import "core:strconv"

main :: proc() {
    n := 1000000
    if len(os.args) > 1 {
        if parsed, ok := strconv.parse_int(os.args[1]); ok { n = parsed }
    }
    a := make([]u32, n)
    b := make([]u32, n)
    defer delete(a)
    defer delete(b)

    c0: [2048]int
    c1: [2048]int
    c2: [1024]int
    rng: u64 = 0x123456789ABCDEF0
    for i := 0; i < n; i += 1 {
        rng = rng * 6364136223846793005 + 1442695040888963407
        v := u32(rng >> 32)
        a[i] = v
        c0[v & 2047] += 1
        c1[(v >> 11) & 2047] += 1
        c2[v >> 22] += 1
    }

    s0, s1, s2 := 0, 0, 0
    for k := 0; k < 2048; k += 1 {
        t0 := c0[k]; c0[k] = s0; s0 += t0
        t1 := c1[k]; c1[k] = s1; s1 += t1
    }
    for k := 0; k < 1024; k += 1 { t2 := c2[k]; c2[k] = s2; s2 += t2 }

    for i := 0; i < n; i += 1 { v := a[i]; idx := v & 2047; b[c0[idx]] = v; c0[idx] += 1 }
    for i := 0; i < n; i += 1 { v := b[i]; idx := (v >> 11) & 2047; a[c1[idx]] = v; c1[idx] += 1 }
    for i := 0; i < n; i += 1 { v := a[i]; idx := v >> 22; b[c2[idx]] = v; c2[idx] += 1 }

    checksum: u64 = 0x9E3779B97F4A7C15
    sorted := 1
    prev: u32 = 0
    for i := 0; i < n; i += 1 {
        v := b[i]
        if i > 0 && v < prev { sorted = 0 }
        prev = v
        checksum = checksum * 31 + u64(v)
    }
    fmt.printf("W6 pixels=%d sorted=%d min=%d mid=%d max=%d checksum=%016x\n", n, sorted, b[0], b[n / 2], b[n - 1], checksum)
}

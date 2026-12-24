package main

import "core:fmt"
import "core:os"

fnv1a :: #force_inline proc(s: string) -> u64 {
    h: u64 = 0xcbf29ce484222325
    #no_bounds_check for i in 0..<len(s) {
        h ~= u64(s[i])
        h *= 0x100000001b3
    }
    return h
}

main :: proc() {
    input := os.args[1] if len(os.args) > 1 else "prpl-lang-bench-360-edge-payload"
    h := fnv1a(input)
    fmt.printf("{{\"workload\":\"W5\",\"len\":%d,\"fnv1a\":\"%016x\"}}\n", len(input), h)
}

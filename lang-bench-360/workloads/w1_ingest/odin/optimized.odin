package main

import "core:fmt"
import "core:os"
import "core:thread"

mix64 :: #force_inline proc(x0: u64) -> u64 {
    x := x0
    x ~= x >> 30
    x *= 0xbf58476d1ce4e5b9
    x ~= x >> 27
    x *= 0x94d049bb133111eb
    x ~= x >> 31
    return x
}

parse_u64_fast :: #force_inline proc(buf: []u8, pos: ^int) -> i64 {
    v: i64 = 0
    p := pos^
    n := len(buf)
    for p < n {
        d := buf[p] - '0'
        if d >= 10 do break
        v = v * 10 + i64(d)
        p += 1
    }
    pos^ = p
    return v
}

Worker :: struct {
    data: []u8,
    total: i64,
    matched: i64,
    sum_lat: i64,
    max_lat: i64,
    sum_bytes: i64,
    hash: u64,
}

worker_proc :: proc(t: ^thread.Thread) {
    w := cast(^Worker)t.data
    buf := w.data
    n := len(buf)
    p := 0
    total: i64 = 0
    matched: i64 = 0
    sum_lat: i64 = 0
    max_lat: i64 = 0
    sum_bytes: i64 = 0
    hash: u64 = 0

    for p < n {
        nl := p
        for nl < n && buf[nl] != '\n' { nl += 1 }
        if p < nl && buf[p] == '{' {
            total += 1
            q := p + 6
            ts := parse_u64_fast(buf[:nl], &q)
            q += 8
            svc0 := buf[q]
            svc_len := 0
            if svc0 == 'c' && q + 9 <= nl && string(buf[q:q+9]) == "checkout\"" {
                svc_len = 9
            } else if svc0 == 'b' && q + 8 <= nl && string(buf[q:q+8]) == "billing\"" {
                svc_len = 8
            }
            if svc_len > 0 {
                q += svc_len + 8
                lvl0 := buf[q]
                lvl_len := 0
                if lvl0 == 'e' && q + 6 <= nl && string(buf[q:q+6]) == "error\"" {
                    lvl_len = 6
                } else if lvl0 == 'w' && q + 5 <= nl && string(buf[q:q+5]) == "warn\"" {
                    lvl_len = 5
                }
                if lvl_len > 0 {
                    q += lvl_len + 7
                    lat := parse_u64_fast(buf[:nl], &q)
                    if lat >= 250 {
                        q += 9
                        bytes := parse_u64_fast(buf[:nl], &q)
                        matched += 1
                        sum_lat += lat
                        if lat > max_lat do max_lat = lat
                        sum_bytes += bytes
                        hash ~= mix64(u64(ts) ~ (u64(lat) << 17) ~ (u64(bytes) << 33))
                    }
                }
            }
        }
        p = nl + 1
    }

    w.total = total
    w.matched = matched
    w.sum_lat = sum_lat
    w.max_lat = max_lat
    w.sum_bytes = sum_bytes
    w.hash = hash
}

main :: proc() {
    if len(os.args) < 2 do os.exit(1)
    data, err := os.read_entire_file_from_path(os.args[1], context.allocator)
    if err != nil do os.exit(1)
    defer delete(data)

    sz := len(data)
    nthreads := 1 if sz < 1024 * 1024 else 8
    workers: [8]Worker
    threads: [8]^thread.Thread

    cur := 0
    chunk := sz / nthreads
    for i in 0..<nthreads {
        s := cur
        e := sz if i == nthreads - 1 else s + chunk
        if e < sz {
            for e < sz && data[e] != '\n' { e += 1 }
            if e < sz { e += 1 }
        }
        workers[i].data = data[s:e]
        cur = e
        threads[i] = thread.create(worker_proc)
        threads[i].data = &workers[i]
        thread.start(threads[i])
    }

    total: i64 = 0
    matched: i64 = 0
    sum_lat: i64 = 0
    max_lat: i64 = 0
    sum_bytes: i64 = 0
    hash: u64 = 0x14650fb0739d0383
    for i in 0..<nthreads {
        thread.join(threads[i])
        thread.destroy(threads[i])
        total += workers[i].total
        matched += workers[i].matched
        sum_lat += workers[i].sum_lat
        if workers[i].max_lat > max_lat do max_lat = workers[i].max_lat
        sum_bytes += workers[i].sum_bytes
        hash ~= workers[i].hash
    }
    fmt.printf("W1 total=%d matched=%d sum_lat=%d max_lat=%d sum_bytes=%d hash=%016x\n",
               total, matched, sum_lat, max_lat, sum_bytes, hash)
}

package main

import "core:fmt"
import "core:os"
import "core:strconv"
import "core:strings"

mix64 :: proc(x0: u64) -> u64 {
    x := x0
    x ~= x >> 30
    x *= 0xbf58476d1ce4e5b9
    x ~= x >> 27
    x *= 0x94d049bb133111eb
    x ~= x >> 31
    return x
}

parse_int_after :: proc(line: string, key: string) -> (i64, bool) {
    idx := strings.index(line, key)
    if idx < 0 do return 0, false
    rest := line[idx + len(key):]
    end := 0
    for end < len(rest) && rest[end] >= '0' && rest[end] <= '9' {
        end += 1
    }
    if end == 0 do return 0, false
    val, ok := strconv.parse_i64(rest[:end])
    return val, ok
}

parse_str_after :: proc(line: string, key: string) -> (string, bool) {
    idx := strings.index(line, key)
    if idx < 0 do return "", false
    rest := line[idx + len(key):]
    q := strings.index_byte(rest, '"')
    if q < 0 do return "", false
    return rest[:q], true
}

main :: proc() {
    if len(os.args) < 2 {
        os.exit(1)
    }
    data, err := os.read_entire_file_from_path(os.args[1], context.allocator)
    if err != nil {
        os.exit(1)
    }
    defer delete(data)

    text := string(data)
    total: i64 = 0
    matched: i64 = 0
    sum_lat: i64 = 0
    max_lat: i64 = 0
    sum_bytes: i64 = 0
    hash: u64 = 0x14650fb0739d0383

    for line in strings.split_lines_iterator(&text) {
        if len(line) == 0 || line[0] != '{' do continue
        total += 1
        ts, ok1 := parse_int_after(line, "\"ts\":")
        if !ok1 do continue
        svc, ok2 := parse_str_after(line, "\"svc\":\"")
        if !ok2 do continue
        lvl, ok3 := parse_str_after(line, "\"lvl\":\"")
        if !ok3 do continue
        lat, ok4 := parse_int_after(line, "\"lat\":")
        if !ok4 do continue
        bytes, ok5 := parse_int_after(line, "\"bytes\":")
        if !ok5 do continue

        if (lvl == "error" || lvl == "warn") && (svc == "checkout" || svc == "billing") && lat >= 250 {
            matched += 1
            sum_lat += lat
            if lat > max_lat do max_lat = lat
            sum_bytes += bytes
            hash ~= mix64(u64(ts) ~ (u64(lat) << 17) ~ (u64(bytes) << 33))
        }
    }
    fmt.printf("W1 total=%d matched=%d sum_lat=%d max_lat=%d sum_bytes=%d hash=%016x\n",
               total, matched, sum_lat, max_lat, sum_bytes, hash)
}

//! Wave 6B differential & performance regression tests for Tasks 6.4, 6.5, and 6.6:
//! - 6.4: Fused Tier-0 popcnt `SimHash` pre-filter (`>= 85%` pruning), lossless `i16 -> i32`
//!   centered SQ8 dot (safe Rust `[i16; 64]` + C11 AVX2 `vpmaddwd` + scalar), ARM64 `vdotq_s32`.
//! - 6.5: 64-byte ASCII-fast-path SIMD UTF-8 validation + Lemire-Keiser 3-table non-ASCII path
//!   vs `PRPL_FORCE_SCALAR` (0 diffs on RFC 3629 corpus + fuzz).
//! - 6.6: Portable SWAR/AVX2/NEON `simdjson` Stage-1 structural bitmask scanner vs scalar
//!   (0 diffs on JSON/CSV differential fuzz).

mod common;
use common::run_cmd_retry;
use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::process::Command;
use tempfile::tempdir;

const SQ8_HARNESS_BODY: &str = r#"
static uint64_t xorshift64(uint64_t *s) {
    uint64_t x = *s; x ^= x << 13; x ^= x >> 7; x ^= x << 17; *s = x; return x;
}
int main(void) {
    size_t dims[] = {0, 1, 7, 15, 16, 17, 31, 32, 63, 64, 65, 128, 257, 1024};
    uint64_t rng = UINT64_C(0x9E3779B97F4A7C15);
    int8_t a[1024], b[1024], mu[1024];
    for (size_t d = 0; d < sizeof(dims)/sizeof(dims[0]); ++d) {
        size_t n = dims[d];
        for (size_t i = 0; i < n; ++i) {
            a[i] = (int8_t)(xorshift64(&rng) & 0xFFu);
            b[i] = (int8_t)(xorshift64(&rng) & 0xFFu);
            mu[i] = (int8_t)(xorshift64(&rng) & 0xFFu);
        }
        if (pv_centered_sq8_dot(a, b, mu, n) != pv_centered_sq8_dot_scalar(a, b, mu, n)) return 1;
    }
    for (size_t i = 0; i < 64; ++i) { a[i] = 127; b[i] = 127; mu[i] = -128; }
    if (pv_centered_sq8_dot(a, b, mu, 64) != 4161600LL) return 2;
    enum { NCAND = 2005, DIM = 64 };
    static int8_t cands[NCAND * DIM];
    static uint64_t sigs[NCAND];
    int8_t query[DIM];
    for (size_t i = 0; i < DIM; ++i) {
        mu[i] = 0;
        query[i] = (int8_t)((int)(xorshift64(&rng) % 255u) - 127);
    }
    uint64_t qsig = pv_simhash64_sign(query, mu, DIM);
    for (size_t c = 0; c < 2000; ++c) {
        for (size_t i = 0; i < DIM; ++i)
            cands[c * DIM + i] = (int8_t)((int)(xorshift64(&rng) % 255u) - 127);
        sigs[c] = pv_simhash64_sign(cands + c * DIM, mu, DIM);
    }
    for (size_t c = 2000; c < NCAND; ++c) {
        for (size_t i = 0; i < DIM; ++i) cands[c * DIM + i] = query[i];
        sigs[c] = pv_simhash64_sign(cands + c * DIM, mu, DIM);
    }
    size_t out_idx[NCAND]; int64_t out_dots[NCAND];
    size_t kept = pv_simhash_prefilter_centered_sq8(
        query, qsig, mu, cands, sigs, NCAND, DIM, 24u, out_idx, out_dots, NCAND);
    double pruned_pct = 100.0 * (double)(NCAND - kept) / (double)NCAND;
    printf("kept=%zu pruned=%.2f\n", kept, pruned_pct);
    if (pruned_pct < 85.0) return 3;
    size_t dup_hits = 0;
    for (size_t k = 0; k < kept; ++k) {
        if (out_idx[k] >= 2000) dup_hits++;
        if (out_dots[k] != pv_centered_sq8_dot_scalar(query, cands + out_idx[k] * DIM, mu, DIM))
            return 4;
    }
    return dup_hits == 5 ? 0 : 5;
}
"#;

const UTF8_HARNESS_BODY: &str = r#"
static uint64_t xorshift64(uint64_t *s) {
    uint64_t x = *s; x ^= x << 13; x ^= x >> 7; x ^= x << 17; *s = x; return x;
}
static int check_case(const uint8_t *buf, size_t n) {
    return pv_utf8_valid_bytes(buf, n) != pv_utf8_valid_bytes_scalar(buf, n);
}
int main(void) {
    int diffs = 0;
    uint8_t ascii[192];
    for (size_t i = 0; i < sizeof(ascii); ++i) ascii[i] = (uint8_t)('a' + (i % 26));
    for (size_t n = 0; n <= sizeof(ascii); ++n) diffs += check_case(ascii, n);
    static const struct { uint8_t bytes[4]; size_t len; } vecs[] = {
        {{0xC2, 0x80}, 2}, {{0xDF, 0xBF}, 2}, {{0xE0, 0xA0, 0x80}, 3},
        {{0xED, 0x9F, 0xBF}, 3}, {{0xEE, 0x80, 0x80}, 3}, {{0xEF, 0xBF, 0xBF}, 3},
        {{0xF0, 0x90, 0x80, 0x80}, 4}, {{0xF4, 0x8F, 0xBF, 0xBF}, 4},
        {{0xC0, 0x80}, 2}, {{0xC1, 0xBF}, 2}, {{0xE0, 0x9F, 0xBF}, 3},
        {{0xED, 0xA0, 0x80}, 3}, {{0xED, 0xBF, 0xBF}, 3}, {{0xF0, 0x8F, 0xBF, 0xBF}, 4},
        {{0xF4, 0x90, 0x80, 0x80}, 4}, {{0xF5, 0x80, 0x80, 0x80}, 4},
        {{0x80}, 1}, {{0xC2}, 1}, {{0xE2, 0x82}, 2}, {{0xF0, 0x9F, 0x98}, 3},
    };
    size_t offsets[] = {0, 1, 14, 15, 16, 30, 31, 32, 61, 62, 63, 64, 65, 127};
    uint8_t buf[256];
    for (size_t v = 0; v < sizeof(vecs)/sizeof(vecs[0]); ++v) {
        for (size_t o = 0; o < sizeof(offsets)/sizeof(offsets[0]); ++o) {
            size_t off = offsets[o];
            memset(buf, 'A', sizeof(buf));
            memcpy(buf + off, vecs[v].bytes, vecs[v].len);
            diffs += check_case(buf, off + vecs[v].len);
            diffs += check_case(buf, off + vecs[v].len + 17);
            diffs += check_case(buf, 192);
        }
    }
    uint64_t rng = UINT64_C(0x123456789ABCDEF0);
    for (int t = 0; t < 2000; ++t) {
        size_t n = (size_t)(xorshift64(&rng) % 220u);
        for (size_t i = 0; i < n; ++i) {
            uint64_t r = xorshift64(&rng);
            buf[i] = (r & 3u) ? (uint8_t)(r & 0x7Fu) : (uint8_t)(r & 0xFFu);
        }
        diffs += check_case(buf, n);
    }
    printf("diffs=%d\n", diffs);
    return diffs == 0 ? 0 : 1;
}
"#;

const STAGE1_HARNESS_BODY: &str = r#"
static uint64_t xorshift64(uint64_t *s) {
    uint64_t x = *s; x ^= x << 13; x ^= x >> 7; x ^= x << 17; *s = x; return x;
}
int main(void) {
    static const char *json_cases[] = {
        "{\"a\":1,\"b\":\"hello, {world}\",\"c\":[1,2,3]}",
        "{\"escaped\":\"a\\\"b\\\\\\\"c\\\\\\\\\",\"x\":true,\"y\":false}",
        "{\"pad\":\"012345678901234567890123456789012345678901234567890123456789\\\\\",\"k\":42}",
    };
    static const char *csv_cases[] = {
        "a,b,c\n1,\"hello,world\",3\n4,\"a\"\"b\",6\n",
        "col1,col2,col3\r\n\"012345678901234567890123456789012345678901234567890123456789,x\",2,3\r\n",
    };
    size_t out[4096]; uint64_t checksum = 0;
    for (size_t i = 0; i < sizeof(json_cases)/sizeof(json_cases[0]); ++i) {
        size_t n = pv_simd_stage1_json((const uint8_t *)json_cases[i], strlen(json_cases[i]), out, 4096);
        checksum = checksum * 1315423911ULL + n;
        for (size_t k = 0; k < n; ++k) checksum = checksum * 131ULL + out[k];
    }
    for (size_t i = 0; i < sizeof(csv_cases)/sizeof(csv_cases[0]); ++i) {
        size_t n = pv_simd_stage1_csv((const uint8_t *)csv_cases[i], strlen(csv_cases[i]), out, 4096);
        checksum = checksum * 1315423911ULL + n;
        for (size_t k = 0; k < n; ++k) checksum = checksum * 131ULL + out[k];
    }
    static const char alpha[] = "{}[]:,\"\\abc123,\r\n ";
    uint8_t buf[300]; uint64_t rng = UINT64_C(0xCAFEBABE12345678);
    for (int t = 0; t < 400; ++t) {
        size_t len = (size_t)(xorshift64(&rng) % 280u) + 1u;
        for (size_t i = 0; i < len; ++i)
            buf[i] = (uint8_t)alpha[xorshift64(&rng) % (sizeof(alpha) - 1u)];
        size_t nj = pv_simd_stage1_json(buf, len, out, 4096);
        checksum = checksum * 131ULL + nj;
        for (size_t k = 0; k < nj; ++k) checksum ^= (out[k] + 0x9e3779b9ULL) << (k & 15u);
        size_t nc = pv_simd_stage1_csv(buf, len, out, 4096);
        checksum = checksum * 131ULL + nc;
        for (size_t k = 0; k < nc; ++k) checksum ^= (out[k] + 0x517cc1b7ULL) << (k & 15u);
    }
    printf("checksum=%llu\n", (unsigned long long)checksum);
    return 0;
}
"#;

fn compile_c_harness(
    dir: &std::path::Path,
    name: &str,
    src: &str,
    extra_flags: &[&str],
) -> std::path::PathBuf {
    let c_path = dir.join(format!("{name}.c"));
    let bin_path = dir.join(name);
    std::fs::write(&c_path, src).expect("write harness");
    let out = Command::new("cc")
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"])
        .args(extra_flags)
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .expect("invoke cc");
    assert!(
        out.status.success(),
        "cc failed for {name}:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    bin_path
}

fn rust_centered_sq8_dot_64(a: &[i8; 64], b: &[i8; 64], mu: &[i8; 64]) -> i32 {
    let mut da = [0i16; 64];
    let mut db = [0i16; 64];
    for i in 0..64 {
        da[i] = i16::from(a[i]) - i16::from(mu[i]);
        db[i] = i16::from(b[i]) - i16::from(mu[i]);
    }
    let mut acc = 0i32;
    for i in 0..64 {
        acc += i32::from(da[i]) * i32::from(db[i]);
    }
    acc
}

#[test]
fn task_6_4_centered_sq8_dot_and_simhash_prefilter_parity() {
    let portable_src = include_str!("../c_src/portable_product.c");
    assert!(portable_src.contains("__ARM_FEATURE_DOTPROD") && portable_src.contains("vdotq_s32"));
    assert!(portable_src.contains("_mm256_madd_epi16"));
    assert_eq!(
        rust_centered_sq8_dot_64(&[127i8; 64], &[127i8; 64], &[-128i8; 64]),
        64 * 255 * 255
    );
    let harness = format!(
        "#include <stdint.h>\n#include <stddef.h>\n#include <stdio.h>\n#include <stdlib.h>\n{portable_src}\n{SQ8_HARNESS_BODY}"
    );
    let dir = tempdir().unwrap();
    let simd_bin = compile_c_harness(dir.path(), "sq8_simd", &harness, &[]);
    let scalar_bin = compile_c_harness(
        dir.path(),
        "sq8_scalar",
        &harness,
        &["-DPRPL_FORCE_SCALAR=1"],
    );
    let out_simd = run_cmd_retry(&mut Command::new(&simd_bin));
    let out_scalar = run_cmd_retry(&mut Command::new(&scalar_bin));
    assert!(out_simd.status.success(), "simd failed: {out_simd:?}");
    assert!(out_scalar.status.success(), "scalar failed: {out_scalar:?}");
    assert_eq!(out_simd.stdout, out_scalar.stdout);
}

#[test]
fn task_6_5_utf8_simd_vs_scalar_rfc3629_differential_fuzz() {
    let utf8_src = include_str!("../c_src/rt_utf8.c");
    let harness = format!(
        "#include <stdint.h>\n#include <stddef.h>\n#include <string.h>\n#include <stdio.h>\n{utf8_src}\n{UTF8_HARNESS_BODY}"
    );
    let dir = tempdir().unwrap();
    let simd_bin = compile_c_harness(dir.path(), "utf8_simd", &harness, &[]);
    let scalar_bin = compile_c_harness(
        dir.path(),
        "utf8_scalar",
        &harness,
        &["-DPRPL_FORCE_SCALAR=1"],
    );
    let out_simd = run_cmd_retry(&mut Command::new(&simd_bin));
    let out_scalar = run_cmd_retry(&mut Command::new(&scalar_bin));
    assert!(out_simd.status.success(), "utf8 simd failed: {out_simd:?}");
    assert!(
        out_scalar.status.success(),
        "utf8 scalar failed: {out_scalar:?}"
    );
    assert_eq!(out_simd.stdout, b"diffs=0\n");
    assert_eq!(out_scalar.stdout, b"diffs=0\n");
}

#[test]
fn task_6_6_stage1_json_csv_simd_vs_scalar_differential_fuzz() {
    let scan_src = include_str!("../c_src/simd_scan.c");
    let harness = format!(
        "#include <stdint.h>\n#include <stddef.h>\n#include <string.h>\n#include <stdio.h>\n{scan_src}\n{STAGE1_HARNESS_BODY}"
    );
    let dir = tempdir().unwrap();
    let simd_bin = compile_c_harness(dir.path(), "scan_simd", &harness, &[]);
    let scalar_bin = compile_c_harness(
        dir.path(),
        "scan_scalar",
        &harness,
        &["-DPRPL_FORCE_SCALAR=1"],
    );
    let out_simd = run_cmd_retry(&mut Command::new(&simd_bin));
    let out_scalar = run_cmd_retry(&mut Command::new(&scalar_bin));
    assert!(out_simd.status.success(), "scan simd failed: {out_simd:?}");
    assert!(
        out_scalar.status.success(),
        "scan scalar failed: {out_scalar:?}"
    );
    assert_eq!(out_simd.stdout, out_scalar.stdout);

    let src = r"
use `std/data`
type Item = { k: text, n: int }
let raw = data.format({ k: `hello world 01234567890123456789`, n: 42 }, `json`) or exit `fmt`
let obj = (raw as Item) or exit `bad`
print(obj.k)
print(obj.n)
";
    let parsed = parse(src, "json_scan.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "json_scan.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c = emit_c11(&pir, None).expect("emit_c11");
    let bin = dir.path().join("json_scan_bin");
    compile_c11_to_binary(&c, &bin).expect("compile");
    let run = run_cmd_retry(&mut Command::new(&bin));
    assert!(run.status.success(), "{run:?}");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "hello world 01234567890123456789\n42\n"
    );
}

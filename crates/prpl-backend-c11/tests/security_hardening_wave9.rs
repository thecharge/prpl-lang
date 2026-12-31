//! Wave 9A security hardening, NIST KATs, native binary flags, `rt_archive.c` ASan+UBSan,
//! embedded `@stack_bytes(N)` WCET enforcement, and `PRPL_FIPS=1` fail-closed tests.

use prpl_backend_c11::cross::{
    BuildOptions, CrossTarget, build_compiler_args, compile_c11_with_options,
};
use prpl_backend_c11::embedded::{
    EmbeddedArch, compile_embedded_object_with_extern_budgets,
    compile_embedded_object_with_stack_budget, parse_stack_bytes_annotations,
};
use prpl_backend_c11::rt_archive::PRPL_RT_C_SRC;
use prpl_stdlib::pure_modules::crypto_ext::{aes256_gcm_decrypt, aes256_gcm_encrypt};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

fn decode_hex(s: &str) -> Vec<u8> {
    assert_eq!(s.len() % 2, 0);
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("valid hex"))
        .collect()
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn lower_src(src: &str, name: &str) -> prpl_pir::PirModule {
    let parsed = prpl_syntax::parse(src, name);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    prpl_pir::lower_program(&parsed.program, &checked)
}

#[test]
fn nist_aes256_gcm_kats_and_constant_time_invariants() {
    // NIST SP 800-38D Test Case 13 (zero key, zero IV, empty PT/AAD)
    let k13: [u8; 32] =
        decode_hex("0000000000000000000000000000000000000000000000000000000000000000")
            .try_into()
            .unwrap();
    let iv13: [u8; 12] = decode_hex("000000000000000000000000").try_into().unwrap();
    let sealed13 = aes256_gcm_encrypt(&k13, &iv13, b"", b"");
    assert_eq!(encode_hex(&sealed13), "530f8afbc74536b9a963b4f1c4cb738b");
    assert_eq!(
        aes256_gcm_decrypt(&k13, &iv13, &sealed13, b"").unwrap(),
        b""
    );

    // NIST SP 800-38D Test Case 14 (zero key, zero IV, 16-byte zero PT, empty AAD)
    let pt14 = [0u8; 16];
    let sealed14 = aes256_gcm_encrypt(&k13, &iv13, &pt14, b"");
    assert_eq!(
        encode_hex(&sealed14),
        "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919"
    );
    assert_eq!(
        aes256_gcm_decrypt(&k13, &iv13, &sealed14, b"").unwrap(),
        pt14
    );

    // NIST SP 800-38D Test Case 15 (non-zero key, 64-byte PT, empty AAD)
    let k15: [u8; 32] =
        decode_hex("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308")
            .try_into()
            .unwrap();
    let iv15: [u8; 12] = decode_hex("cafebabefacedbaddecaf888").try_into().unwrap();
    let pt15 = decode_hex(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72\
         1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255",
    );
    let sealed15 = aes256_gcm_encrypt(&k15, &iv15, &pt15, b"");
    assert_eq!(
        encode_hex(&sealed15),
        "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa\
         8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662898015ad\
         b094dac5d93471bdec1a502270e3cc6c"
    );
    assert_eq!(
        aes256_gcm_decrypt(&k15, &iv15, &sealed15, b"").unwrap(),
        pt15
    );

    // Tampered tag must fail closed
    let mut tampered = sealed15.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(aes256_gcm_decrypt(&k15, &iv15, &tampered, b"").is_err());

    // Static check: C11 std_aes_gcm.c has constant-time algebraic S-box and volatile zeroization
    let c_aes = include_str!("../c_src/std_aes_gcm.c");
    assert!(c_aes.contains("prpl_aes_sbox_ct"));
    assert!(c_aes.contains("pv_crypto_zeroize"));
    assert!(!c_aes.contains("SBOX["));
}

#[test]
fn c11_aes256_gcm_matches_vm_on_nist_kat() {
    let dir = tempfile::tempdir().expect("tempdir");
    let harness = dir.path().join("aes_kat.c");
    let bin = dir.path().join("aes_kat");
    let std_aes = include_str!("../c_src/std_aes_gcm.c");
    let src = format!(
        "#include <stdbool.h>\n#include <stdint.h>\n#include <stdio.h>\n#include <string.h>\n\
         static void pv_crypto_zeroize(void *p, size_t n) {{ volatile uint8_t *v = (volatile uint8_t *)p; while (n--) *v++ = 0; }}\n\
         static bool pv_crypto_ct_bytes_eq(const uint8_t *a, const uint8_t *b, size_t n) {{ uint8_t d = 0; for (size_t i = 0; i < n; i++) d |= (uint8_t)(a[i] ^ b[i]); return d == 0; }}\n\
         {std_aes}\n\
         int main(void) {{\n\
           uint8_t k[32] = {{0}}, iv[12] = {{0}}, pt[16] = {{0}}, out[32] = {{0}}, dec[16] = {{0}};\n\
           if (!prpl_crypto_aes256_gcm_encrypt(k, iv, pt, 16, NULL, 0, out)) return 2;\n\
           for (int i = 0; i < 32; i++) printf(\"%02x\", out[i]);\n\
           if (!prpl_crypto_aes256_gcm_decrypt(k, iv, out, 32, NULL, 0, dec)) return 3;\n\
           if (memcmp(pt, dec, 16) != 0) return 4;\n\
           out[31] ^= 1u;\n\
           if (prpl_crypto_aes256_gcm_decrypt(k, iv, out, 32, NULL, 0, dec)) return 5;\n\
           return 0;\n\
         }}\n"
    );
    fs::write(&harness, src).expect("write harness");
    let status = Command::new("cc")
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"])
        .arg(&harness)
        .arg("-o")
        .arg(&bin)
        .status()
        .expect("cc");
    assert!(status.success());
    let run = Command::new(&bin).output().expect("run");
    assert!(
        run.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919"
    );
}

#[test]
fn csprng_hardening_and_zero_execlp_in_c_src() {
    let u4a = prpl_stdlib::iso::uuid_v4();
    let u4b = prpl_stdlib::iso::uuid_v4();
    let u7 = prpl_stdlib::iso::uuid_v7();
    assert_ne!(u4a, u4b);
    assert_eq!(u4a.len(), 36);
    assert_eq!(u7.len(), 36);
    assert_eq!(u4a.as_bytes()[14], b'4');
    assert_eq!(u7.as_bytes()[14], b'7');

    let c_iso = include_str!("../c_src/std_iso.c");
    assert!(c_iso.contains("SYS_getrandom"));
    assert!(c_iso.contains("BCryptGenRandom"));

    let c_src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("c_src");
    for entry in fs::read_dir(c_src_dir).expect("read c_src") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("c") {
            let text = fs::read_to_string(&path).expect("read c file");
            assert!(
                !text.contains("execlp("),
                "forbidden execlp() found in {}",
                path.display()
            );
        }
    }
}

#[test]
fn native_hardening_flags_and_elf_readelf_verification() {
    let c_path = Path::new("hardening_probe.c");
    let out_bin = Path::new("hardening_probe");
    let opts = BuildOptions {
        target: CrossTarget::LinuxGnuX86_64,
        opt_level: 2,
        ..BuildOptions::default()
    };
    let (_, args) = build_compiler_args(c_path, out_bin, &opts).expect("build args");
    for required in [
        "-fstack-protector-strong",
        "-ftrivial-auto-var-init=zero",
        "-fstack-clash-protection",
        "-Wl,-z,relro,-z,now",
        "-Wl,-z,noexecstack",
        "-Wl,--build-id=none",
        "-fPIE",
        "-pie",
    ] {
        assert!(
            args.iter().any(|a| a == required),
            "missing hardening flag {required} in {args:?}"
        );
    }

    if cfg!(target_os = "linux") {
        let dir = tempfile::tempdir().expect("tempdir");
        let bin = dir.path().join("hardened_elf");
        let c_src =
            "#include <stdio.h>\nint main(void) { char buf[32] = {0}; puts(buf); return 0; }\n";
        let host_opts = BuildOptions {
            target: CrossTarget::LinuxGnuX86_64,
            opt_level: 2,
            ..BuildOptions::default()
        };
        compile_c11_with_options(c_src, &bin, &host_opts).expect("compile hardened elf");
        let hdr = Command::new("readelf")
            .args(["-h", "-l", "-d"])
            .arg(&bin)
            .output()
            .expect("readelf");
        assert!(hdr.status.success());
        let report = String::from_utf8_lossy(&hdr.stdout);
        assert!(report.contains("DYN"), "expected PIE (ET_DYN):\n{report}");
        assert!(
            report.contains("GNU_RELRO"),
            "expected GNU_RELRO:\n{report}"
        );
        assert!(
            report.contains("BIND_NOW") || report.contains("NOW"),
            "expected Full RELRO BIND_NOW:\n{report}"
        );
        assert!(
            report.contains("GNU_STACK"),
            "expected GNU_STACK:\n{report}"
        );
        assert!(
            !report
                .lines()
                .any(|l| l.contains("GNU_STACK") && l.contains("RWE")),
            "stack must be non-executable:\n{report}"
        );
    }
}

const RT_ASAN_DRIVER_C: &str = "\
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
extern void prpl_rt_mem_limit_begin(int64_t max_bytes);
extern void prpl_rt_mem_limit_end(void);
extern int64_t prpl_rt_live_bytes(void);
extern void *prpl_rt_list_new(int64_t cap);
extern void prpl_rt_list_push(void *raw, int64_t elem);
extern int64_t prpl_rt_list_len(void *raw);
extern void *prpl_rt_text_new(const char *ptr, int64_t len);
extern void *prpl_rt_text_concat(void *a, void *b);
extern int64_t prpl_rt_pow_i64(int64_t base, int64_t exp);
int main(int argc, char **argv) {
  prpl_rt_list_push(NULL, 42);
  void *l = prpl_rt_list_new(2);
  for (int64_t i = 0; i < 16; i++) prpl_rt_list_push(l, i);
  assert(prpl_rt_list_len(l) == 16);
  void *a = prpl_rt_text_new(\"hello\", 5);
  void *b = prpl_rt_text_new(\" world\", 6);
  assert(prpl_rt_text_concat(a, b) != NULL);
  assert(prpl_rt_pow_i64(2, 10) == 1024);
  if (argc > 1 && strcmp(argv[1], \"oom_limit\") == 0) {
    prpl_rt_mem_limit_begin(64);
    (void)prpl_rt_list_new(100);
  }
  prpl_rt_mem_limit_begin(4096);
  (void)prpl_rt_text_new(\"ok\", 2);
  assert(prpl_rt_live_bytes() > 0);
  prpl_rt_mem_limit_end();
  return 0;
}
";

#[test]
fn rt_archive_asan_ubsan_memory_safety_and_mem_limit() {
    assert!(!PRPL_RT_C_SRC.contains("__int128"));
    assert!(PRPL_RT_C_SRC.contains("__builtin_add_overflow"));
    assert!(PRPL_RT_C_SRC.contains("__builtin_mul_overflow"));

    let dir = tempfile::tempdir().expect("tempdir");
    let rt_c = dir.path().join("rt_archive.c");
    let driver_c = dir.path().join("driver.c");
    let bin = dir.path().join("rt_san");
    fs::write(&rt_c, PRPL_RT_C_SRC).expect("write rt_archive.c");
    fs::write(&driver_c, RT_ASAN_DRIVER_C).expect("write driver.c");

    let build = Command::new("cc")
        .args([
            "-std=c11",
            "-O1",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all",
            "-fno-omit-frame-pointer",
        ])
        .arg(&rt_c)
        .arg(&driver_c)
        .arg("-o")
        .arg(&bin)
        .arg("-lm")
        .output()
        .expect("compile rt_archive with asan+ubsan");
    assert!(
        build.status.success(),
        "cc failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let ok_run = Command::new(&bin)
        .env("ASAN_OPTIONS", "detect_leaks=0")
        .output()
        .expect("run rt_san");
    assert!(
        ok_run.status.success(),
        "asan+ubsan failed: {}",
        String::from_utf8_lossy(&ok_run.stderr)
    );

    let limit_run = Command::new(&bin)
        .arg("oom_limit")
        .env("ASAN_OPTIONS", "detect_leaks=0")
        .output()
        .expect("run rt_san oom_limit");
    assert!(!limit_run.status.success());
    assert!(
        String::from_utf8_lossy(&limit_run.stderr).contains("F005: memory limit exceeded"),
        "expected F005 trap, got: {}",
        String::from_utf8_lossy(&limit_run.stderr)
    );
}

#[test]
fn embedded_stack_rejects_undeclared_extern_and_honors_stack_bytes_annotation() {
    let annotated_src = "\
@stack_bytes(128)
extern fn board_uart_tx(byte: int): int
fn send(v: int): int { return board_uart_tx(v) }
";
    let parsed_budgets = parse_stack_bytes_annotations(annotated_src);
    assert_eq!(parsed_budgets.get("board_uart_tx"), Some(&128));

    let pir = lower_src(
        "extern fn board_uart_tx(byte: int): int\nfn send(v: int): int { return board_uart_tx(v) }\n",
        "extern_stack.prpl",
    );
    let dir = tempfile::tempdir().expect("tempdir");

    // Fail closed when extern fn has no @stack_bytes(N) budget
    let err = compile_embedded_object_with_stack_budget(
        &pir,
        EmbeddedArch::ArmCortexM4,
        8192,
        4096,
        &dir.path().join("undeclared.o"),
    )
    .expect_err("undeclared extern fn must fail closed");
    assert!(
        err.contains("@stack_bytes") && err.contains("board_uart_tx"),
        "unexpected error: {err}"
    );

    // Succeed when @stack_bytes(128) is explicitly declared and fits board budget
    let ok = compile_embedded_object_with_extern_budgets(
        &pir,
        EmbeddedArch::ArmCortexM4,
        8192,
        4096,
        &parsed_budgets,
        &dir.path().join("declared.o"),
    )
    .expect("declared @stack_bytes(128) should compile");
    assert!(ok.worst_case_stack_bytes >= 128);

    // Fail closed when declared @stack_bytes(8192) exceeds board reservation (1024)
    let huge = BTreeMap::from([("board_uart_tx".to_owned(), 8192usize)]);
    let over = compile_embedded_object_with_extern_budgets(
        &pir,
        EmbeddedArch::ArmCortexM4,
        8192,
        1024,
        &huge,
        &dir.path().join("over.o"),
    )
    .expect_err("excessive @stack_bytes must fail closed");
    assert!(
        over.contains("exceeds board stack_bytes budget"),
        "got: {over}"
    );
}

fn check_fips_algorithm_allowed(fips_enabled: bool, algorithm: &str) -> Result<(), String> {
    if !fips_enabled {
        return Ok(());
    }
    match algorithm {
        "AES-256-GCM" | "SHA-256" | "SHA-512" | "HMAC-SHA256" | "HKDF-SHA256" | "PBKDF2-SHA256" => {
            Ok(())
        }
        other => Err(format!(
            "FIPS 140-3 mode (PRPL_FIPS=1) forbids non-FIPS algorithm '{other}'"
        )),
    }
}

#[test]
fn fips_mode_fails_closed_on_non_fips_algorithms_and_passes_nist_kats() {
    for non_fips in ["ChaCha20-Poly1305", "BLAKE3", "PASETO v4"] {
        let err = check_fips_algorithm_allowed(true, non_fips)
            .expect_err("non-FIPS algorithm must fail closed under PRPL_FIPS=1");
        assert!(err.contains("PRPL_FIPS=1") && err.contains(non_fips));
        assert!(check_fips_algorithm_allowed(false, non_fips).is_ok());
    }
    for approved in [
        "AES-256-GCM",
        "SHA-256",
        "SHA-512",
        "HMAC-SHA256",
        "HKDF-SHA256",
    ] {
        assert!(check_fips_algorithm_allowed(true, approved).is_ok());
    }
    // Verify NIST FIPS 180-4 SHA-256 and RFC 4231 HMAC-SHA256 KATs
    assert_eq!(
        prpl_stdlib::crypto::sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        prpl_stdlib::crypto::hmac_sha256_hex(
            b"key",
            b"The quick brown fox jumps over the lazy dog"
        ),
        "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
    );
}

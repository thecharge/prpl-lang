//! Integration tests for Task 5.4: precompiled `libprpl_rt_<engine>.a` sysroot
//! caching, thin `prpl_rt_api.h`, bit-exact parity against full C11 builds,
//! and `MIN_SHARD_FUNCTIONS = 64` sharding threshold.

use prpl_backend_c11::rt_precompile::{
    RtEngine, compile_c_against_precompiled_rt, host_triple, precompile_rt_sysroot,
    rt_api_header_source,
};
use prpl_backend_c11::{compile_c11_to_binary, emit_c11, emit_native_units};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::fmt::Write as _;
use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn precompiled_rt_sysroot_caches_archive_and_thin_header_per_engine() {
    let dir = tempdir().expect("tempdir");
    let triple = host_triple();

    let tree_cold =
        precompile_rt_sysroot(Some(dir.path()), &triple, RtEngine::Tree).expect("build tree rt");
    assert!(!tree_cold.cache_hit, "first build must be a cold miss");
    assert!(
        tree_cold
            .root_dir
            .ends_with(format!("share/prpl/rt/{triple}")),
        "unexpected sysroot path: {}",
        tree_cold.root_dir.display()
    );
    assert!(tree_cold.archive_path.ends_with("libprpl_rt_tree.a"));
    assert!(tree_cold.header_path.ends_with("prpl_rt_api.h"));

    let archive_bytes = fs::read(&tree_cold.archive_path).expect("read archive");
    assert!(
        archive_bytes.starts_with(b"!<arch>\n"),
        "expected valid Unix ar archive"
    );
    let header_bytes = fs::read(&tree_cold.header_path).expect("read header");
    assert!(
        header_bytes.len() < 8192,
        "thin prpl_rt_api.h must stay under 8 KiB, got {}",
        header_bytes.len()
    );
    assert_eq!(header_bytes, rt_api_header_source().as_bytes());

    let tree_warm =
        precompile_rt_sysroot(Some(dir.path()), &triple, RtEngine::Tree).expect("warm tree rt");
    assert!(tree_warm.cache_hit, "second call must hit on-disk cache");
    assert_eq!(tree_cold.digest, tree_warm.digest);

    let slab =
        precompile_rt_sysroot(Some(dir.path()), &triple, RtEngine::Slab).expect("build slab rt");
    assert!(!slab.cache_hit);
    assert!(slab.archive_path.ends_with("libprpl_rt_slab.a"));
    assert_ne!(tree_cold.digest, slab.digest);
}

#[test]
fn precompiled_rt_links_fast_and_matches_full_c11_output_bit_for_bit() {
    let dir = tempdir().expect("tempdir");
    let triple = host_triple();
    let sysroot =
        precompile_rt_sysroot(Some(dir.path()), &triple, RtEngine::Tree).expect("sysroot");

    let prpl_src = concat!(
        "fn sum_sq(n: int): int {\n",
        "    let mut acc = 0\n",
        "    for i in 1..=n {\n",
        "        acc += i * i\n",
        "    }\n",
        "    return acc\n",
        "}\n",
        "print(sum_sq(10))\n",
    );
    let parsed = parse(prpl_src, "parity.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "parity.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let full_c = emit_c11(&pir, None).expect("emit_c11");
    let full_bin = dir.path().join("full_c11_bin");
    compile_c11_to_binary(&full_c, &full_bin).expect("compile full C11");

    let thin_c = concat!(
        "#include \"prpl_rt_api.h\"\n",
        "static int64_t sum_sq(int64_t n) {\n",
        "    int64_t acc = 0;\n",
        "    for (int64_t i = 1; i <= n; ++i) { acc += i * i; }\n",
        "    return acc;\n",
        "}\n",
        "int main(void) {\n",
        "    prpl_rt_print_i64(sum_sq(10));\n",
        "    prpl_rt_print_newline();\n",
        "    return 0;\n",
        "}\n",
    );
    let thin_bin = dir.path().join("thin_rt_bin");
    let elapsed_us =
        compile_c_against_precompiled_rt(thin_c, &sysroot, &thin_bin).expect("compile thin C11");
    assert!(
        elapsed_us < 5_000_000,
        "thin compile+link took {elapsed_us} us"
    );

    let full_out = Command::new(&full_bin).output().expect("run full");
    let thin_out = Command::new(&thin_bin).output().expect("run thin");
    assert!(full_out.status.success());
    assert!(thin_out.status.success());
    assert_eq!(full_out.stdout, thin_out.stdout);
    assert_eq!(String::from_utf8_lossy(&thin_out.stdout), "385\n");
}

#[test]
fn boxed_sharding_activates_at_threshold() {
    let mut src = String::new();
    for i in 0..64 {
        let _ = writeln!(
            src,
            "fn fmt_{i}(x: text): text {{ let items = [x, `v{i}`]\n return items[0] + `:` + items[1] }}"
        );
    }
    src.push_str("print(fmt_0(`a`) + `,` + fmt_63(`b`))\n");
    let parsed = parse(&src, "sixty_four_fns.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "sixty_four_fns.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let units = emit_native_units(&pir).expect("emit_native_units");
    let shard_count = units
        .functions
        .iter()
        .filter(|(name, _)| name.starts_with("shard_"))
        .count();
    assert!(
        shard_count >= 2,
        "expected >= 2 shards once function count reaches MIN_SHARD_FUNCTIONS (64), got {shard_count}"
    );
}

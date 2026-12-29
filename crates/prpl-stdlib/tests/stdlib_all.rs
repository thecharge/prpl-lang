//! Unit, property, and integration tests for Tasks 5.1–5.3 (`crates/prpl-stdlib`).

use proptest::prelude::*;
use prpl_stdlib::{
    BUILTINS, Buf, BuildMeta, ByteBuf, MemBoundary, MvccBoard, OnceCell, OrderedMap, OrderedSet,
    ProbeCounter, RingBuf, STD_MODULES, TaintRole, TargetProfile, bits, canonicalize_nan,
    check_module_target_support, checked_div_i64, checked_float_to_i64, csv, floor_f64, html, json,
    kv_row, lookup_builtin, lookup_std_module, matmul_f64, round_f64, safe_path, sort_f64, stats,
    text, tree_sum_f64, unicode_scalar_len, utf8_byte_len,
};
use std::path::Path;

#[test]
fn all_builtins_are_registered_with_taint_metadata() {
    assert_eq!(BUILTINS.len(), 56);
    for intrinsic in ["dot_i8", "norm2_i8"] {
        assert_eq!(lookup_builtin(intrinsic).unwrap().name, intrinsic);
    }
    for b in BUILTINS {
        assert_eq!(lookup_builtin(b.name), Some(b));
    }
    assert!(lookup_builtin("nonexistent").is_none());
    assert_eq!(lookup_builtin("read").unwrap().taint, TaintRole::Source);
    assert_eq!(lookup_builtin("write").unwrap().taint, TaintRole::Sink);
    assert!(lookup_builtin("byte_len").is_some());
}

#[test]
fn sort_and_search_support_all_targets() {
    for universal in ["std/sort", "std/search"] {
        let spec = lookup_std_module(universal).unwrap();
        assert!(spec.targets.supports(TargetProfile::Native));
        assert!(spec.targets.supports(TargetProfile::Wasm));
        assert!(spec.targets.supports(TargetProfile::Embedded));
    }
}

#[test]
fn all_std_modules_are_registered_with_target_support() {
    assert_eq!(STD_MODULES.len(), 65);
    for hosted in [
        "std/signal",
        "std/fft",
        "std/frame",
        "std/interpolate",
        "std/sparse",
        "std/spatial",
        "std/ndimage",
        "std/integrate",
        "std/optimize",
        "std/plot",
        "std/linalg",
        "std/array",
        "std/math",
    ] {
        assert_eq!(
            lookup_std_module(hosted).unwrap().targets,
            prpl_stdlib::TargetSupport::HOSTED
        );
        assert_eq!(
            check_module_target_support(hosted, TargetProfile::Embedded, "a.prpl", 1)
                .unwrap_err()
                .code,
            "E015"
        );
    }
    for m in STD_MODULES {
        assert_eq!(lookup_std_module(m.path), Some(m));
    }
    for pure_mod in ["std/time", "std/decimal", "std/iso"] {
        assert!(lookup_std_module(pure_mod).is_some());
        assert!(
            check_module_target_support(pure_mod, TargetProfile::Embedded, "a.prpl", 1).is_ok()
        );
    }
    assert!(check_module_target_support("std/bits", TargetProfile::Embedded, "a.prpl", 1).is_ok());
    assert_eq!(
        check_module_target_support("std/http", TargetProfile::Embedded, "a.prpl", 2)
            .unwrap_err()
            .code,
        "E015"
    );
    assert_eq!(
        check_module_target_support("std/os", TargetProfile::Wasm, "a.prpl", 3)
            .unwrap_err()
            .code,
        "E015"
    );
    assert_eq!(
        check_module_target_support("std/unknown", TargetProfile::Native, "a.prpl", 4)
            .unwrap_err()
            .code,
        "E002"
    );
}

#[test]
fn numeric_and_string_builtins_behave_deterministically() {
    assert_eq!(checked_div_i64(7, 2), Ok(3));
    assert_eq!(checked_div_i64(-7, 2), Ok(-3));
    assert_eq!(checked_div_i64(1, 0), Err("F004"));
    assert_eq!(checked_div_i64(i64::MIN, -1), Err("F002"));

    assert_eq!(checked_float_to_i64(3.9), Ok(3));
    assert_eq!(checked_float_to_i64(f64::NAN), Err("F005"));
    assert_eq!(checked_float_to_i64(f64::INFINITY), Err("F005"));
    assert_eq!(round_f64(2.5), Ok(3));
    assert_eq!(floor_f64(-1.2), Ok(-2));

    // Unicode scalar count vs UTF-8 byte count.
    assert_eq!(unicode_scalar_len("café"), 4);
    assert_eq!(utf8_byte_len("café"), 5);
    assert_eq!(text::slice_chars("café", 1, 4), "afé");
    assert_eq!(text::slice_chars("café", 3, 1), "");
}

#[test]
fn reduction_sort_and_matmul_builtins_behave_deterministically() {
    // Fixed 4,096-element tree sum across multiple chunks.
    let big = vec![0.25_f64; 10_000];
    assert!((tree_sum_f64(&big) - 2500.0).abs() < 1e-9);
    assert_eq!(tree_sum_f64(&[]).to_bits(), 0.0_f64.to_bits());
    assert!(canonicalize_nan(f64::NAN).is_nan());

    let sorted = sort_f64(&[3.0, f64::NAN, -0.0, 0.0, -2.0]);
    assert_eq!(sorted[0].to_bits(), (-2.0_f64).to_bits());
    assert_eq!(sorted[1].to_bits(), (-0.0_f64).to_bits());
    assert_eq!(sorted[2].to_bits(), (0.0_f64).to_bits());
    assert!(sorted[4].is_nan());

    let prod = matmul_f64(&[vec![1.0, 2.0], vec![3.0, 4.0]], &[vec![5.0], vec![6.0]]).unwrap();
    assert_eq!(prod, vec![vec![17.0], vec![39.0]]);
    assert!(matmul_f64(&[vec![1.0]], &[vec![1.0], vec![2.0]]).is_err());
}

#[test]
fn pure_std_bits_module_wrapping_and_bitwise_ops() {
    assert_eq!(bits::wrap_add(i64::MAX, 1), i64::MIN);
    assert_eq!(bits::wrap_sub(i64::MIN, 1), i64::MAX);
    assert_eq!(bits::wrap_mul(i64::MAX, 2), -2);
    assert_eq!(bits::add_carry(u64::MAX, 1), (0, true));
    assert_eq!(bits::sub_borrow(0, 1), (u64::MAX, true));
    assert_eq!(bits::mul_wide(u64::MAX, 2), (u64::MAX - 1, 1));
    assert_eq!(bits::and(0b1100, 0b1010), 0b1000);
    assert_eq!(bits::or(0b1100, 0b1010), 0b1110);
    assert_eq!(bits::xor(0b1100, 0b1010), 0b0110);
    assert_eq!(bits::not(0), u64::MAX);
}

#[test]
fn pure_std_bits_shifts_and_text_helpers() {
    assert_eq!(bits::shl(1, 4), 16);
    assert_eq!(bits::shr(16, 4), 1);
    assert_eq!(bits::rotl(1, 63), 1 << 63);
    assert_eq!(bits::rotr(1, 1), 1 << 63);
    assert_eq!(bits::popcount(0b10110), 3);
    assert_eq!(bits::clz(1), 63);
    assert_eq!(bits::ctz(8), 3);

    assert_eq!(text::split("a,b,c", ","), vec!["a", "b", "c"]);
    assert_eq!(text::join(&["a".to_owned(), "b".to_owned()], "-"), "a-b");
    assert_eq!(text::trim("  hi \n"), "hi");
    assert_eq!(text::replace("foo bar", "bar", "baz"), "foo baz");
}

#[test]
fn pure_std_ordered_map_and_ordered_set() {
    let mut m = OrderedMap::new();
    m.insert("b", 2);
    m.insert("a", 1);
    m.insert("b", 20);
    assert_eq!(m.entries(), &[("b", 20), ("a", 1)]);
    assert_eq!(m.get(&"a"), Some(&1));
    assert_eq!(m.remove(&"b"), Some(20));
    assert_eq!(m.len(), 1);
    assert!(!m.is_empty());

    let mut s1 = OrderedSet::new();
    assert!(s1.insert("x"));
    assert!(!s1.insert("x"));
    s1.insert("y");
    let mut s2 = OrderedSet::new();
    s2.insert("y");
    s2.insert("z");
    assert_eq!(s1.union(&s2).as_slice(), &["x", "y", "z"]);
    assert_eq!(s1.intersection(&s2).as_slice(), &["y"]);
    assert!(s1.remove(&"x"));
    assert!(!s1.remove(&"missing"));
}

#[test]
fn pure_std_buf_and_byte_buf() {
    let mut buf = Buf::new();
    buf.push(1);
    buf.extend_from([2, 3]);
    assert_eq!(buf.len(), 3);
    assert!(!buf.is_empty());
    assert_eq!(buf.freeze(), vec![1, 2, 3]);

    let mut byte_writer = ByteBuf::new();
    byte_writer.push_u8(0xAA);
    byte_writer.write_u32_le(0x0102_0304);
    byte_writer.write_bytes(b"ok");
    assert_eq!(
        byte_writer.freeze(),
        vec![0xAA, 0x04, 0x03, 0x02, 0x01, b'o', b'k']
    );
}

#[test]
fn pure_csv_json_stats_and_html_modules() {
    let rows = csv::parse_csv("name,note\nAda,\"hi, \"\"world\"\"\"\n");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["note"], "hi, \"world\"");
    let formatted = csv::format_csv(
        &["name".to_owned(), "note".to_owned()],
        &[kv_row(&[("name", "Ada"), ("note", "a,b")])],
    );
    assert!(formatted.contains("\"a,b\""));

    let jv = json::parse_json("{\"b\":1,\"a\":2}").unwrap();
    assert_eq!(json::format_json(&jv), "{\"a\":2,\"b\":1}");
    assert_eq!(stats::mean(&[2.0, 4.0]), Some(3.0));
    assert_eq!(stats::median(&[10.0, 2.0, 4.0]), Some(4.0));
    assert_eq!(stats::median(&[1.0, 3.0]), Some(2.0));
    assert_eq!(stats::stddev(&[2.0, 4.0]), Some(1.0));
    assert_eq!(
        html::escape("<a href=\"x\" & 'y'>"),
        "&lt;a href=&quot;x&quot; &amp; &#x27;y&#x27;&gt;"
    );
}

#[test]
fn pure_queue_meta_and_once_modules() {
    let mut ring = RingBuf::new(2);
    ring.push(10);
    ring.push(20);
    ring.push(30); // overwrites 10
    assert_eq!(ring.capacity(), 2);
    assert_eq!(ring.len(), 2);
    assert_eq!(ring.pop(), Some(20));
    assert_eq!(ring.pop(), Some(30));
    assert_eq!(ring.pop(), None);
    assert!(ring.is_empty());

    let meta = BuildMeta {
        name: "app".to_owned(),
        version: "1.0.0".to_owned(),
        git_rev: "abc".to_owned(),
        lock_sha256: "def".to_owned(),
    };
    assert_eq!(meta.version, "1.0.0");

    let mut once = OnceCell::new();
    assert_eq!(once.get(), None);
    assert_eq!(*once.get_or_init(|| 42), 42);
    assert_eq!(*once.get_or_init(|| 99), 42);
}

#[test]
fn effect_modules_safe_path_mvcc_board_mem_boundary_and_probe() {
    let base = Path::new("/srv/data");
    assert_eq!(
        safe_path(base, "sub/file.txt").unwrap(),
        base.join("sub/file.txt")
    );
    assert!(safe_path(base, "../etc/passwd").is_err());
    assert!(safe_path(base, "/etc/passwd").is_err());

    let mut board = MvccBoard::open();
    let v0 = board.version();
    assert_eq!(board.get_or_make("k", || 10), 10);
    assert_eq!(board.get_or_make("k", || 99), 10);
    assert_eq!(board.get_at(v0, "k"), None);
    // Highest cap round wins deterministically regardless of input vector order (S-MEM-16).
    let v2 = board.commit_cap_rounds(vec![(5, "k".to_owned(), 50), (2, "k".to_owned(), 20)]);
    assert_eq!(board.get_at(v2, "k"), Some(50));

    let mut lim = MemBoundary::new(100);
    assert!(lim.try_alloc(60).is_ok());
    assert_eq!(lim.try_alloc(50), Err((50, 100)));
    lim.reset();
    assert_eq!(lim.used_bytes, 0);

    let mut probe = ProbeCounter::default();
    probe.add_steps(12);
    probe.add_bytes(256);
    assert_eq!((probe.steps, probe.bytes), (12, 256));
}

proptest! {
    #[test]
    fn ordered_map_preserves_insertion_order_deterministically(keys in proptest::collection::vec(0i32..50, 0..30)) {
        let mut m1 = OrderedMap::new();
        let mut m2 = OrderedMap::new();
        for (i, k) in keys.iter().enumerate() {
            m1.insert(*k, i);
            m2.insert(*k, i);
        }
        prop_assert_eq!(m1.entries(), m2.entries());
    }
}

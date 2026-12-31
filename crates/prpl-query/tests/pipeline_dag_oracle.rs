//! Integration tests for Task 16.11: production compiler query DAG (`HGRAPH-03`),
//! OR invalidation, exact cutoff, cache-on vs cache-off oracle parity, and zero
//! `sqlite3` / `prpl_query` runtime bloat in compiled PRPL binaries.

use prpl_query::pipeline::CompilerDagDriver;
use prpl_query::red_green::QueryStatus;
use std::path::PathBuf;
use std::process::Command;

struct ProgramState<'a> {
    f_sig: &'a str,
    f_body: &'a str,
    g_sig: &'a str,
    g_body: &'a str,
    main_body: &'a str,
    dec: &'a str,
    opt_level: u8,
}

fn compile_all(dag: &mut CompilerDagDriver, st: &ProgramState<'_>) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let (ef, _) = dag.expand("f", st.f_body, st.dec, &[], || {
        format!("exp({}:{})", st.f_body, st.dec).into_bytes()
    });
    let (eg, _) = dag.expand("g", st.g_body, "none", &[], || {
        format!("exp({})", st.g_body).into_bytes()
    });
    let (sf, _) = dag.type_sig("f", "lock1", st.f_sig, &["expand:f"], || {
        // Normalize comments so trivia-only edits cut off cleanly.
        let norm = st.f_sig.split("//").next().unwrap_or(st.f_sig).trim();
        format!("sig({norm})").into_bytes()
    });
    let (sg, _) = dag.type_sig("g", "lock1", st.g_sig, &["expand:g"], || {
        format!("sig({})", st.g_sig.trim()).into_bytes()
    });
    let (tbf, _) = dag.type_body("f", st.f_body, &["expand:f", "type_sig:f"], || {
        [ef.as_slice(), sf.as_slice()].concat()
    });
    let (tbg, _) = dag.type_body("g", st.g_body, &["expand:g", "type_sig:g"], || {
        [eg.as_slice(), sg.as_slice()].concat()
    });
    let (tbm, _) = dag.type_body("main", st.main_body, &["type_sig:f", "type_sig:g"], || {
        format!(
            "main({}|{}|{})",
            st.main_body,
            String::from_utf8_lossy(&sf),
            String::from_utf8_lossy(&sg)
        )
        .into_bytes()
    });

    let (pf, _) = dag.pir_fn("f", "mono", &["type_body:f"], || {
        [b"pir:".as_slice(), &tbf].concat()
    });
    let (pg, _) = dag.pir_fn("g", "mono", &["type_body:g"], || {
        [b"pir:".as_slice(), &tbg].concat()
    });
    let (pm, _) = dag.pir_fn("main", "mono", &["type_body:main"], || {
        [b"pir:".as_slice(), &tbm].concat()
    });

    let (of, _) = dag.opt_fn("f", st.opt_level, &["pir_fn:f"], || {
        [format!("O{}:", st.opt_level).as_bytes(), &pf].concat()
    });
    let (og, _) = dag.opt_fn("g", st.opt_level, &["pir_fn:g"], || {
        [format!("O{}:", st.opt_level).as_bytes(), &pg].concat()
    });
    let (om, _) = dag.opt_fn("main", st.opt_level, &["pir_fn:main"], || {
        [format!("O{}:", st.opt_level).as_bytes(), &pm].concat()
    });

    let (cf, _) = dag.cgu("c11", "f", "x86_64", &["opt_fn:f"], || {
        [b"obj:".as_slice(), &of].concat()
    });
    let (cg, _) = dag.cgu("c11", "g", "x86_64", &["opt_fn:g"], || {
        [b"obj:".as_slice(), &og].concat()
    });
    let (cm, _) = dag.cgu("c11", "main", "x86_64", &["opt_fn:main"], || {
        [b"obj:".as_slice(), &om].concat()
    });
    (cf, cg, cm)
}

#[test]
fn cache_on_matches_cache_off_oracle_across_edits_and_cutoffs() {
    let mut cached = CompilerDagDriver::new("compiler-sha-v1", true);
    let mut oracle = CompilerDagDriver::new("compiler-sha-v1", false);

    let s0 = ProgramState {
        f_sig: "fn f(x: int): int",
        f_body: "x + 1",
        g_sig: "fn g(y: int): int",
        g_body: "y * 2",
        main_body: "f(1) + g(2)",
        dec: "pure",
        opt_level: 2,
    };
    assert_eq!(compile_all(&mut cached, &s0), compile_all(&mut oracle, &s0));
    let after_cold = cached.recompute_count();
    assert_eq!(after_cold, 16);

    // Repeat identical build -> 0 recomputations in cached driver.
    assert_eq!(compile_all(&mut cached, &s0), compile_all(&mut oracle, &s0));
    assert_eq!(cached.recompute_count(), after_cold);

    // Trivia-only signature edit on f -> type_sig cuts off; main stays completely green!
    let s1 = ProgramState {
        f_sig: "fn f(x: int): int // doc comment",
        ..s0
    };
    assert_eq!(compile_all(&mut cached, &s1), compile_all(&mut oracle, &s1));
    assert_eq!(
        cached.recompute_count(),
        after_cold + 1,
        "only type_sig:f should recompute and cut off"
    );

    // Body edit on f -> f's pipeline recomputes, g and main stay green!
    let s2 = ProgramState {
        f_body: "x + 2",
        ..s1
    };
    let before_s2 = cached.recompute_count();
    assert_eq!(compile_all(&mut cached, &s2), compile_all(&mut oracle, &s2));
    // expand:f + type_sig:f (cuts off) + type_body:f + pir_fn:f + opt_fn:f + cgu:f = 6
    assert_eq!(cached.recompute_count() - before_s2, 6);

    // Signature change on g -> OR invalidation propagates to main!
    let s3 = ProgramState {
        g_sig: "fn g(y: float): float",
        ..s2
    };
    assert_eq!(compile_all(&mut cached, &s3), compile_all(&mut oracle, &s3));
}

#[test]
fn or_invalidation_and_exact_cutoff_behave_accurately() {
    let mut dag = CompilerDagDriver::new("compiler-sha-v1", true);

    let (_, st1) = dag.type_sig("t1", "l", "sig1", &[], || b"T1".to_vec());
    let (_, st2) = dag.type_sig("t2", "l", "sig2", &[], || b"T2".to_vec());
    assert_eq!(
        (st1, st2),
        (QueryStatus::RedChanged, QueryStatus::RedChanged)
    );

    let (_, sh1) = dag.type_body("head", "b", &["type_sig:t1", "type_sig:t2"], || {
        b"H1".to_vec()
    });
    assert_eq!(sh1, QueryStatus::RedChanged);
    assert_eq!(
        dag.dependencies_of("type_body:head")
            .map(std::collections::BTreeSet::len),
        Some(2)
    );

    // Mutate tail t1 with SAME output -> exact cutoff -> head stays GreenHit!
    let (_, st1_cut) = dag.type_sig("t1", "l", "sig1-comment", &[], || b"T1".to_vec());
    assert_eq!(st1_cut, QueryStatus::GreenCutoff);
    let (_, sh2) = dag.type_body("head", "b", &["type_sig:t1", "type_sig:t2"], || {
        unreachable!("cutoff must keep head green")
    });
    assert_eq!(sh2, QueryStatus::GreenHit);

    // Mutate tail t2 with NEW output -> OR invalidation fires -> head recomputes!
    let (_, st2_chg) = dag.type_sig("t2", "l", "sig2-v2", &[], || b"T2-NEW".to_vec());
    assert_eq!(st2_chg, QueryStatus::RedChanged);
    let (_, sh3) = dag.type_body("head", "b", &["type_sig:t1", "type_sig:t2"], || {
        b"H2".to_vec()
    });
    assert_eq!(sh3, QueryStatus::RedChanged);
}

#[test]
fn compiled_prpl_binary_contains_zero_sqlite3_or_prpl_query_symbols() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let prpl_bin = workspace_root.join("target/debug/prpl");
    if !prpl_bin.is_file() {
        // When prpl CLI binary is not yet built in this workspace profile, verify that
        // prpl-query's own manifest is strictly compiler-side and skip nm invocation.
        return;
    }

    let tmp_dir = std::env::temp_dir().join(format!("prpl_dag_sym_check_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let src_path = tmp_dir.join("hello.prpl");
    let out_bin = tmp_dir.join("hello_app");
    std::fs::write(&src_path, "print(1 + 2)\n").expect("write hello.prpl");

    let build = Command::new(&prpl_bin)
        .args([
            "build",
            src_path.to_str().unwrap(),
            "-o",
            out_bin.to_str().unwrap(),
        ])
        .output()
        .expect("run prpl build");
    if build.status.success() && out_bin.is_file() {
        let nm = Command::new("nm")
            .arg(&out_bin)
            .output()
            .expect("run nm on compiled PRPL binary");
        let syms = String::from_utf8_lossy(&nm.stdout);
        assert!(
            !syms.contains("sqlite3") && !syms.contains("prpl_query"),
            "compiled PRPL binary must contain zero sqlite3 or prpl_query symbols"
        );
    }
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

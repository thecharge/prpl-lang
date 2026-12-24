//! Deterministic witnesses for dependent shapes and named bounds.
use prpl_test::run_type_fuzzer;

#[test]
fn type_fuzzer_builds_arrays_with_shared_symbolic_lengths_and_fixed_rows() {
    let source = "fn verify(x: int[2,N], y: int[N]): int {
        assert(len(x) == 2, `rows`)
        assert(len(x[0]) == len(y), `shared`)
        assert(len(y) != 2, `hit`)
        return 0
    }";
    let failures = run_type_fuzzer("axes.prpl", source, 9, 3);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].iteration, 2);
    assert_eq!(failures[0].repro_call, "verify([[1, 1], [1, 1]], [1, 1])");
    let recovered = source.replace("len(y) != 2", "len(y) <= 2");
    assert!(run_type_fuzzer("axes.prpl", &recovered, 9, 6).is_empty());
}

#[test]
fn type_fuzzer_exercises_both_endpoints_of_a_named_integer_range() {
    for value in [49152, 65535] {
        let src = format!(
            "type Port = int(49152, 65535)\ntype TcpPort = Port\nfn check(p: TcpPort) {{ assert(p != {value}, `endpoint`) }}\n"
        );
        let crashes = run_type_fuzzer("port.prpl", &src, 7, 8);
        assert_eq!(crashes.len(), 1);
        assert_eq!(crashes[0].repro_call, format!("check({value})"));
        assert_eq!(crashes[0].fault_code, "F001");
    }
}

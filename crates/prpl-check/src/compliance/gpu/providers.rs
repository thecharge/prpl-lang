//! Review target declarations independently of per-host execution evidence.
use super::{is_gpu_allowed_builtin, is_gpu_forbidden_call};
use prpl_stdlib::{BUILTINS, STD_MODULES, TargetSupport, std_module_members};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const HEADER: &str = "operation\tnative\twasm\tembedded\tgpu_listed\tsignature\n";
const FROZEN: &str = include_str!("../../../../../tests/language/provider_matrix.tsv");

fn listed(call: &str) -> bool {
    if is_gpu_forbidden_call(call) {
        return false;
    }
    if let Some(method) = call.strip_prefix("math.") {
        let (op, single) = prpl_stdlib::math::lookup(method).expect("registered operation");
        return op.gpu_supported(single);
    }
    is_gpu_allowed_builtin(call)
}

fn matrix() -> String {
    let mut rows = BTreeMap::new();
    let mut insert = |key: String, signature: &str, targets: TargetSupport| {
        assert!(!signature.contains(['\n', '\t', '\r']));
        let gpu = listed(&key);
        let value = format!(
            "{}\t{}\t{}\t{gpu}\t{signature}",
            targets.native, targets.wasm, targets.embedded
        );
        assert!(rows.insert(key.clone(), value).is_none(), "{key}");
    };
    for builtin in BUILTINS {
        insert(builtin.name.to_owned(), builtin.signature, builtin.targets);
    }
    for module in STD_MODULES {
        let name = module.path.strip_prefix("std/").unwrap();
        let members = std_module_members(name);
        assert!(!members.is_empty(), "missing operations for {name}");
        for member in members {
            let key = format!("{name}.{}", member.name);
            let targets = module.member_targets(member.name).unwrap();
            insert(key, member.signature, targets);
        }
    }
    let mut result = String::from(HEADER);
    for (name, value) in rows {
        writeln!(result, "{name}\t{value}").unwrap();
    }
    result
}

fn verify(expected: &str, observed: &str) -> Result<(), usize> {
    let mut left = expected.split_inclusive('\n');
    let mut right = observed.split_inclusive('\n');
    for line in 1.. {
        match (left.next(), right.next()) {
            (None, None) => break,
            (Some(a), Some(b)) if a == b => {}
            _ => return Err(line),
        }
    }
    Ok(())
}

#[test]
fn provider_matrix_matches_reviewed_operations() {
    let actual = matrix();
    if let Err(line) = verify(FROZEN, &actual) {
        println!("BEGIN MATRIX\n{actual}END MATRIX");
        panic!("target declaration or signature changed at line {line}");
    }
    let missing = actual.replacen("math.sqrt\ttrue\ttrue", "math.sqrt\ttrue\tfalse", 1);
    assert!(verify(FROZEN, &missing).is_err());
    assert!(verify(FROZEN, actual.trim_end()).is_err());
    assert!(verify(FROZEN, &format!("{actual}{HEADER}")).is_err());
    assert!(verify(FROZEN, &matrix()).is_ok());
}

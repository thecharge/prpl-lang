//! Keep Port checks observable when typed PIR becomes SSA.
use prpl_check::check_program;
use prpl_pir::{PirBound, SsaInst, lower_program, lower_to_ssa, verify_ssa_module};
use prpl_syntax::parse;

#[test]
fn ssa_keeps_scalar_and_spread_port_checks_before_use() {
    let source = r"type Port = int(1, 65535, `choose a port`)
type Config = { port: Port }
fn checked(value: int): int {
    let port: Port = value
    let base = { port: value }
    let cfg: Config = { ...base }
    return port + cfg.port
}";
    let parsed = parse(source, "guards.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "guards.prpl");
    let ssa = lower_to_ssa(&lower_program(&parsed.program, &checked));
    verify_ssa_module(&ssa).unwrap();
    let values = &ssa.functions[0].arena.values;
    for (name, line) in [("port", 4), ("cfg", 6)] {
        let id = values
            .iter()
            .find_map(|value| match &value.inst {
                SsaInst::StoreVar { name: stored, val } if stored == name => Some(*val),
                _ => None,
            })
            .unwrap();
        let checked = &values[id.0 as usize];
        let checked = if name == "cfg" {
            let SsaInst::CheckContract {
                val,
                line: at,
                guard,
                fallible: false,
            } = &checked.inst
            else {
                panic!("missing whole-record check before store at {line}: {checked:?}");
            };
            assert_eq!(*at, line);
            assert!(guard.nodes().iter().any(|node| matches!(
                node,
                prpl_syntax::range_guard::Node::Limits { message, .. } if message == "choose a port"
            )));
            let merged = &values[val.0 as usize];
            assert_eq!(
                (&checked.ty, checked.taint, &checked.bounds),
                (&merged.ty, merged.taint, &merged.bounds)
            );
            merged
        } else {
            checked
        };
        let operand = match &checked.inst {
            SsaInst::CheckRange {
                scalar: prpl_syntax::range_guard::Scalar::Int,
                val,
                limits,
                line: at,
            } if name == "port" && *at == line => {
                assert_eq!(
                    limits,
                    &(
                        Some(PirBound::Int(1)),
                        Some(PirBound::Int(65535)),
                        Some("choose a port".to_owned())
                    )
                );
                *val
            }
            SsaInst::CheckRecord { val, line: at, .. } if name == "cfg" && *at == line => *val,
            other => panic!("missing {name} guard at {line}: {other:?}"),
        };
        let input = &values[operand.0 as usize];
        assert_eq!(
            (&checked.ty, checked.taint, &checked.bounds),
            (&input.ty, input.taint, &input.bounds)
        );
    }
}

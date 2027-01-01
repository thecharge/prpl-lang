use crate::{CheckResult, FieldInfo, FnSig, IO_GUARD, RecordSchema, Ty, WaitKind};
use prpl_syntax::ast::{Item, TypeExpr};
use prpl_syntax::parse;

#[test]
fn field_info_defaults_and_from_decl() {
    let parsed = parse("type Box = { count?: int = 42 }\n", "box.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let Some(Item::TypeDecl(td)) = parsed.program.items.first() else {
        panic!("expected type decl");
    };
    let TypeExpr::Record(fields) = &td.ty else {
        panic!("expected record body");
    };
    let info = FieldInfo::from_decl(&fields[0], Ty::Int, Some(0), Some(100));
    assert!(info.has_default());
    assert_eq!(info.default_int, Some(42));
    assert_eq!(info.min_bound, Some(0));
    assert_eq!(info.max_bound, Some(100));
    assert!(info.optional);
}

#[test]
fn check_result_and_wait_kind_basics() {
    let mut res = CheckResult::default();
    res.functions.insert(
        "add".to_owned(),
        FnSig {
            params: vec![Ty::Int, Ty::Int],
            ret: Ty::Int,
        },
    );
    res.records.insert(
        "Point".to_owned(),
        RecordSchema {
            name: "Point".to_owned(),
            fields: Vec::new(),
        },
    );
    assert_eq!(res.functions.len(), 1);
    assert_eq!(res.records.len(), 1);
    assert_ne!(WaitKind::Sync, WaitKind::MayWait);
    assert_eq!(IO_GUARD, "$unit_io");
}

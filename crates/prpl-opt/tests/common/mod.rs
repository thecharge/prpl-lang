//! Shared PIR construction factories for `prpl-opt` mutation-killing integration tests.
#![allow(dead_code)]

use prpl_pir::{
    CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirStmt, array::ArraySignature,
};
use prpl_syntax::ast::BinOp;
use prpl_types::{Ty, WaitKind};
use std::collections::{BTreeMap, BTreeSet};

pub fn empty_module(functions: Vec<PirFn>, main_stmts: Vec<PirStmt>) -> PirModule {
    PirModule {
        records: BTreeMap::new(),
        record_field_c_types: BTreeMap::new(),
        record_field_arrays: BTreeMap::new(),
        type_checks: BTreeMap::new(),
        enums: BTreeMap::new(),
        packed_records: BTreeSet::new(),
        record_aligns: BTreeMap::new(),
        imports: Vec::new(),
        externs: Vec::new(),
        functions,
        main_stmts,
        tests: Vec::new(),
        proves: Vec::new(),
        build_meta: PirBuildMeta::default(),
    }
}

pub fn simple_fn_with_markers(
    name: &str,
    params: Vec<(&str, Ty)>,
    mut_params: Vec<bool>,
    markers: CompilerMarkers,
    body: Vec<PirStmt>,
) -> PirFn {
    let n = params.len();
    PirFn {
        name: name.to_string(),
        params: params
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        param_defaults: vec![None; n],
        param_setup_ends: vec![0; n],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: ArraySignature::default(),
        mut_params,
        ret: Ty::Int,
        wait_kind: WaitKind::Sync,
        is_generator: false,
        is_isolated: false,
        is_gpu: false,
        is_checkpoint: false,
        stage_name: None,
        span_name: None,
        decorators: Vec::new(),
        is_decorator: false,
        markers,
        body,
    }
}

pub fn simple_fn(name: &str, params: Vec<(&str, Ty)>, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
    simple_fn_with_markers(
        name,
        params,
        vec![false; n],
        CompilerMarkers::default(),
        body,
    )
}

pub fn hot_pure_fn(name: &str, params: Vec<(&str, Ty)>, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
    let markers = CompilerMarkers {
        is_pure: true,
        is_hot: true,
        ..Default::default()
    };
    simple_fn_with_markers(name, params, vec![false; n], markers, body)
}

pub fn list_ty() -> Ty {
    Ty::List(Box::new(Ty::Int))
}

pub fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), Ty::Int)
}

pub fn var_l(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), list_ty())
}

pub fn bin_i(op: BinOp, left: PirExpr, right: PirExpr) -> PirExpr {
    PirExpr::Binary {
        op,
        left: Box::new(left),
        right: Box::new(right),
        ty: Ty::Int,
        line: 1,
    }
}

pub fn call_i(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.to_string(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

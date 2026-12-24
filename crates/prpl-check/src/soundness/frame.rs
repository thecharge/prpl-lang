//! Structural descriptors for heterogeneous, explicitly typed columns.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

fn vector(t: Ty) -> Ty {
    Ty::List(Box::new(t))
}
fn int() -> Ty {
    Ty::Int(None, None)
}
fn record<const N: usize>(fields: [(&str, Ty); N]) -> Ty {
    Ty::Record {
        name: None,
        nominal: false,
        fields: fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    }
}
fn column() -> Ty {
    record([
        ("name", Ty::Text),
        ("dtype", Ty::Text),
        ("data", vector(Ty::Unknown)),
        ("validity", vector(int())),
    ])
}
pub(super) fn table() -> Ty {
    record([
        ("names", vector(Ty::Text)),
        ("columns", vector(column())),
        ("index", vector(Ty::Unknown)),
        ("rows", int()),
    ])
}

fn signature(method: &str) -> (Vec<Ty>, Ty) {
    let names = || vector(Ty::Text);
    match method {
        "group_fixed" => (
            vec![Ty::Text, Ty::Text, int()],
            record([
                ("error_row", int()),
                (
                    "groups",
                    vector(record([
                        ("key", Ty::Text),
                        ("low", int()),
                        ("high", int()),
                        ("total", int()),
                        ("count", int()),
                    ])),
                ),
            ]),
        ),
        "rolling" => (
            vec![table(), Ty::Text, int(), int(), Ty::Text, table()],
            record([("result", table()), ("carry", table())]),
        ),
        "read_parquet" => (vec![vector(int()), names()], table()),
        "to_parquet" => (vec![table()], vector(int())),
        "describe" => (vec![table(), names()], table()),
        "resample" => (
            vec![table(), Ty::Text, Ty::Text, Ty::Text, Ty::Text, Ty::Text],
            table(),
        ),
        "pivot_table" => (
            vec![table(), Ty::Text, Ty::Text, Ty::Text, Ty::Text],
            table(),
        ),
        "melt" => (vec![table(), names(), names()], table()),
        _ => basic_signature(method),
    }
}
fn basic_signature(method: &str) -> (Vec<Ty>, Ty) {
    let labels = || vector(Ty::Unknown);
    let names = || vector(Ty::Text);
    let flags = || vector(Ty::Bool);
    match method {
        "apply" => (
            vec![table(), Ty::Text, Ty::Text, Ty::Text, Ty::Unknown],
            table(),
        ),
        "read_csv" => (vec![names(), names(), Ty::Text], table()),
        "to_csv" => (vec![table(), Ty::Text], Ty::Text),
        "positions" => (vec![labels(), Ty::Unknown], vector(int())),
        "unique" => (vec![table(), Ty::Text], table()),
        "value_counts" | "sort_values" => (vec![table(), Ty::Text, Ty::Bool], table()),
        "drop_duplicates" => (vec![table(), names(), Ty::Text], table()),
        "concat" => (vec![table(), table()], table()),
        "Index" => (vec![labels()], labels()),
        "Categorical" => (
            vec![names(), names()],
            record([("categories", names()), ("codes", vector(int()))]),
        ),
        "column" => (vec![Ty::Text, Ty::Text, labels(), flags()], column()),
        "new" => (vec![labels(), names(), vector(column())], table()),
        "values" => (vec![table(), Ty::Text], labels()),
        "isna" => (vec![table(), Ty::Text], flags()),
        _ => table_signature(method),
    }
}
fn table_signature(method: &str) -> (Vec<Ty>, Ty) {
    let names = || vector(Ty::Text);
    let flags = || vector(Ty::Bool);
    match method {
        "head" | "tail" => (vec![table(), int()], table()),
        "iloc" => (vec![table(), int(), int()], table()),
        "loc" => (vec![table(), Ty::Unknown, Ty::Unknown], table()),
        "filter" => (vec![table(), flags()], table()),
        "select" | "dropna" => (vec![table(), names()], table()),
        "drop" | "reset_index" => (vec![table(), Ty::Text], table()),
        "rename" | "astype" => (vec![table(), Ty::Text, Ty::Text], table()),
        "assign" => (vec![table(), column()], table()),
        "fillna" => (vec![table(), Ty::Text, Ty::Unknown], table()),
        "replace" => (vec![table(), Ty::Text, Ty::Unknown, Ty::Unknown], table()),
        "copy" => (vec![table()], table()),
        _ => group_signature(method),
    }
}
fn group_signature(method: &str) -> (Vec<Ty>, Ty) {
    let groups = record([
        ("keys", table()),
        ("table", table()),
        ("sizes", vector(int())),
    ]);
    match method {
        "join" => (vec![table(), table(), Ty::Text], table()),
        "merge" => (vec![table(), table(), vector(Ty::Text), Ty::Text], table()),
        "groupby" => (vec![table(), vector(Ty::Text), Ty::Bool], groups),
        "agg" => (vec![groups, Ty::Text, vector(Ty::Text)], table()),
        "sum" | "count" | "mean" | "min" | "max" => (vec![groups, Ty::Text], table()),
        _ => unreachable!(),
    }
}

impl SoundnessCtx<'_> {
    pub(super) fn infer_frame(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("frame.{field}");
        if prpl_stdlib::frame::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let (expected, result) = signature(field);
        for (arg, ty) in args.iter().zip(expected) {
            self.check_argument_type(&call, line, arg, &ty, false);
        }
        if field == "Index" {
            return args[0].clone();
        }
        result
    }
}

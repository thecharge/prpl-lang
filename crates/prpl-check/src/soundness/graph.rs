//! Typed hypergraph and dual-orientation CSR checking for `std/graph`.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

fn record<const N: usize>(name: &str, fields: [(&str, Ty); N]) -> Ty {
    Ty::Record {
        name: Some(name.to_owned()),
        nominal: false,
        fields: fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    }
}

fn graph_types() -> (Ty, Ty, Ty, Ty) {
    let int_ty = Ty::Int(None, None);
    let text_list = Ty::List(Box::new(Ty::Text));
    let int_list = Ty::List(Box::new(int_ty.clone()));
    let edge_rec = record(
        "graph.edge",
        [("nodes", text_list.clone()), ("weight", int_ty.clone())],
    );
    let graph_rec = record(
        "graph.graph",
        [
            ("nodes", text_list.clone()),
            ("edges", Ty::List(Box::new(edge_rec))),
        ],
    );
    let packed_rec = record(
        "graph.csr",
        [
            ("node_count", int_ty.clone()),
            ("edge_count", int_ty.clone()),
            ("incidence_count", int_ty.clone()),
            ("node_offsets", int_list.clone()),
            ("edge_offsets", int_list),
        ],
    );
    (graph_rec, packed_rec, text_list, int_ty)
}

impl SoundnessCtx<'_> {
    pub(super) fn infer_graph(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("graph.{field}");
        let (graph_rec, packed_rec, text_list, int_ty) = graph_types();
        let (expected, result) = match field {
            "new" => (vec![], graph_rec),
            "add_node" => (vec![graph_rec.clone(), Ty::Text], graph_rec),
            "add_edge" => (vec![graph_rec.clone(), text_list, int_ty], graph_rec),
            "neighbors" => (vec![graph_rec, Ty::Text], text_list),
            "affected" => (vec![graph_rec, text_list.clone()], text_list),
            "pack" => (vec![graph_rec], packed_rec),
            "len" => (vec![graph_rec], int_ty),
            _ => return Ty::Unknown,
        };
        if args.len() != expected.len() {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        for (arg, required) in args.iter().zip(expected) {
            self.check_argument_type(&call, line, arg, &required, false);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use crate::check_program;
    use prpl_syntax::parse;

    fn diag_codes(lines: &[&str]) -> Vec<String> {
        let src = lines.join("\n");
        let parsed = parse(&src, "graph_test.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        check_program(&parsed.program, "graph_test.prpl")
            .diags
            .into_iter()
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn accepts_valid_std_graph_calls() {
        let codes = diag_codes(&[
            "use `std/graph`",
            "let g = graph.add_edge(graph.add_node(graph.new(), `a`), [`a`, `b`], 1)",
            "let n: int = graph.len(g)",
            "let nbrs: text[] = graph.neighbors(g, `a`)",
            "let hit: text[] = graph.affected(g, [`a`])",
            "let csr = graph.pack(g)",
            "let c: int = csr.incidence_count + n + nbrs.len + hit.len",
            "print(c)",
        ]);
        assert!(codes.is_empty(), "{codes:?}");
    }

    #[test]
    fn rejects_invalid_std_graph_argument_types_with_e005() {
        for bad in [
            "let _ = graph.add_node(42, `a`)",
            "let _ = graph.add_node(graph.new(), 42)",
            "let _ = graph.add_edge(graph.new(), [1, 2], 1)",
            "let _ = graph.add_edge(graph.new(), [`a`], `bad`)",
            "let _ = graph.neighbors(graph.new(), 99)",
            "let _ = graph.affected(graph.new(), [1])",
            "let _ = graph.pack(`not_a_graph`)",
            "let _ = graph.len(true)",
        ] {
            let codes = diag_codes(&["use `std/graph`", bad]);
            assert!(
                codes.contains(&"E005".to_owned()),
                "expected E005 for `{bad}`, got {codes:?}"
            );
        }
    }
}

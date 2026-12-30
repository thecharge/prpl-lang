//! Emit each distinct contract once. Indexed assignments pass their already
//! evaluated path. A projected check visits only the branch being replaced.
use super::{ValEmitter, record_store::accepts, words::width_code};
use crate::emit_val_ext::emit_bound;
use crate::escape_c_str;
use prpl_pir::PirBound;
use prpl_syntax::ast::LimitBound;
use prpl_syntax::range_guard::{Field, Guard, MAX_DEPTH, Node};
use prpl_syntax::record_contract::Entry;
use std::fmt::Write as _;

impl ValEmitter<'_> {
    pub(super) fn guard_call(
        &mut self,
        plan: &Guard,
        value: &str,
        path: &[String],
        fallible: bool,
        line: usize,
    ) -> String {
        let id = self
            .range_guards
            .iter()
            .position(|g| g == plan)
            .unwrap_or_else(|| {
                self.range_guards.push(plan.clone());
                self.range_guards.len() - 1
            });
        let keys = if path.is_empty() {
            "NULL".to_owned()
        } else {
            format!("(const prpl_val_t[]){{ {} }}", path.join(", "))
        };
        format!(
            "prpl_guard_{id}({value}, {}, {keys}, {fallible}, {line})",
            path.len()
        )
    }

    pub(super) fn check_store(
        &mut self,
        out: &mut String,
        pad: &str,
        plan: &Guard,
        value: &str,
        path: &[String],
        line: usize,
    ) {
        let call = self.guard_call(plan, value, path, false, line);
        let _ = writeln!(out, "{pad}(void){call};");
    }

    pub(super) fn emit_guards(&self, out: &mut String) {
        for (id, plan) in self.range_guards.iter().enumerate() {
            let name = format!("prpl_range_{id}");
            let _ = writeln!(
                out,
                "static const char *{name}(prpl_val_t v, unsigned node, size_t count, const prpl_val_t *keys, unsigned depth) {{"
            );
            let _ = writeln!(out, "    (void)v; (void)count; (void)keys;");
            let _ = writeln!(
                out,
                "    if (depth >= {MAX_DEPTH}) return PRPL_MSG_RANGE_DEPTH;"
            );
            let _ = writeln!(out, "    switch (node) {{");
            for (i, node) in plan.nodes().iter().enumerate() {
                let _ = writeln!(out, "    case {i}: {{");
                emit_node(out, &name, plan.nodes(), node);
                let _ = writeln!(out, "    }}");
            }
            let _ = writeln!(out, "    default: return PRPL_MSG_RANGE_DEPTH;\n    }}\n}}");
            let _ = writeln!(
                out,
                "static prpl_val_t prpl_guard_{id}(prpl_val_t v, size_t count, const prpl_val_t *keys, bool fallible, int line) {{"
            );
            let _ = writeln!(
                out,
                "    if (g_prpl_in_fault || (fallible && v.tag != PV_NULL && pv_is_fail(v))) return v;"
            );
            let _ = writeln!(
                out,
                "    const char *why = {name}(v, {}, count, keys, 0);",
                plan.root()
            );
            let _ = writeln!(
                out,
                "    if (why) prpl_fault(PRPL_CODE_F005, why, line);\n    return v;\n}}"
            );
        }
    }
}

fn bound(limit: Option<&LimitBound>) -> String {
    emit_bound(limit.and_then(|b| match b {
        LimitBound::Int(n) => Some(PirBound::Int(*n)),
        LimitBound::Float(n) => Some(PirBound::Float(*n)),
        LimitBound::Ident(_) => None,
    }))
}

#[allow(clippy::too_many_lines)]
fn emit_node(out: &mut String, name: &str, nodes: &[Node], node: &Node) {
    let next = |id| format!("{name}(v, {id}, count, keys, depth + 1)");
    match node {
        Node::Any => out.push_str("        return NULL;\n"),
        Node::Depth => out.push_str("        return PRPL_MSG_RANGE_DEPTH;\n"),
        Node::Kind(k) => {
            let test = accepts(std::slice::from_ref(k), "v");
            let _ = writeln!(
                out,
                "        return !count && ({test}) ? NULL : PRPL_MSG_TYPED_VALUE;"
            );
        }
        Node::Word(format) => {
            let width = width_code(*format);
            let _ = writeln!(
                out,
                "        return !count && pv_word_fits(v, {width}, {}) ? NULL : PRPL_MSG_INT_OUT_OF_RANGE;",
                format.signed
            );
        }
        Node::Limits {
            base,
            lo,
            hi,
            message,
        } => {
            let _ = writeln!(out, "        const char *why = {};", next(base));
            let _ = writeln!(out, "        if (why || count) return why;");
            let _ = writeln!(
                out,
                "        return pv_in_range(v, {}, {}) ? NULL : \"{}\";",
                bound(lo.as_ref()),
                bound(hi.as_ref()),
                escape_c_str(message)
            );
        }
        Node::Alias(child) | Node::Optional(child) => {
            if matches!(node, Node::Optional(_)) {
                out.push_str("        if (!count && v.tag == PV_NULL) return NULL;\n");
            }
            let _ = writeln!(out, "        return {};", next(child));
        }
        Node::Items(child) => emit_items_node(out, name, nodes, *child),
        Node::Fields(fields, other) => emit_fields(out, name, fields, *other),
        Node::Union(branches) => {
            for child in branches {
                let _ = writeln!(out, "        if (!{}) return NULL;", next(child));
            }
            out.push_str("        return PRPL_MSG_NO_MATCHING_UNION_MEMBER;\n");
        }
    }
}

fn is_signed_byte_node(node: Option<&Node>) -> bool {
    matches!(node, Some(Node::Word(format)) if format.signed && width_code(*format) == "8")
}

fn emit_items_node(out: &mut String, name: &str, nodes: &[Node], child: usize) {
    let _ = writeln!(
        out,
        "        if (count) return keys->tag == PV_INT ? {name}(v, {child}, count - 1, keys + 1, depth + 1) : PRPL_MSG_INDEX_MUST_BE_INT;"
    );
    let _ = writeln!(
        out,
        "        if (v.tag != PV_LIST || !v.as.list) return PRPL_MSG_EXPECTED_LIST;"
    );
    let target = nodes.get(child);
    match target {
        Some(Node::Kind(Entry::Float)) => {
            out.push_str("        if (v.as.list->numbers || v.as.list->singles) return NULL;\n");
        }
        Some(Node::Kind(Entry::Int)) => {
            out.push_str(
                "        if (v.as.list->integers || v.as.list->signed_bytes) return NULL;\n",
            );
        }
        Some(Node::Kind(Entry::Bool)) => {
            out.push_str("        if (v.as.list->marks) return NULL;\n");
        }
        _ if is_signed_byte_node(target) => {
            out.push_str(
                "        if (v.as.list->signed_bytes || v.as.list->packing == PRPL_PACK_I8) return NULL;\n",
            );
        }
        _ => {}
    }
    let _ = writeln!(
        out,
        "        for (int64_t i = 0; i < v.as.list->len; i++) {{"
    );
    let _ = writeln!(
        out,
        "            const char *why = {name}(pv_at(v.as.list, i), {child}, 0, NULL, depth + 1);"
    );
    out.push_str("            if (why) return why;\n        }\n");
    if is_signed_byte_node(target) {
        out.push_str(
            "        if (v.as.list->packing == PRPL_PACK_U8) v.as.list->packing = PRPL_PACK_I8;\n",
        );
    }
    out.push_str("        return NULL;\n");
}

fn emit_fields(out: &mut String, name: &str, fields: &[Field], index: Option<usize>) {
    let project = |node| format!("{name}(v, {node}, count - 1, keys + 1, depth + 1)");
    out.push_str("        if (count) {\n            if (keys->tag != PV_TEXT) return PRPL_MSG_INDEX_MUST_BE_TEXT;\n");
    for field in fields {
        let key = escape_c_str(&field.name);
        let _ = writeln!(
            out,
            "            if (pv_eq_raw(*keys, pv_text(\"{key}\"))) return {};",
            project(field.node)
        );
    }
    let otherwise = index.map_or_else(|| "NULL".to_owned(), project);
    let _ = writeln!(out, "            return {otherwise};\n        }}");
    out.push_str("        if (v.tag != PV_REC || !v.as.rec) return PRPL_MSG_EXPECTED_RECORD;\n");
    for (i, field) in fields.iter().enumerate() {
        let key = escape_c_str(&field.name);
        let _ = writeln!(
            out,
            "        const prpl_val_t *f{i} = pv_record_lookup(v.as.rec, \"{key}\");"
        );
        if !field.may_omit {
            let _ = writeln!(
                out,
                "        if (!f{i}) return PRPL_MSG_MISSING_REQUIRED_FIELD;"
            );
        }
        let _ = writeln!(out, "        if (f{i}) {{");
        let _ = writeln!(
            out,
            "            const char *why = {name}(*f{i}, {}, 0, NULL, depth + 1);",
            field.node
        );
        out.push_str("            if (why) return why;\n        }\n");
    }
    if let Some(other) = index {
        out.push_str("        for (int64_t i = 0; i < v.as.rec->len; i++) {\n            const prpl_val_t *field = &v.as.rec->entries[i].val;\n");
        for i in 0..fields.len() {
            let _ = writeln!(out, "            if (field == f{i}) continue;");
        }
        let _ = writeln!(
            out,
            "            const char *why = {name}(*field, {other}, 0, NULL, depth + 1);"
        );
        out.push_str("            if (why) return why;\n        }\n");
    }
    out.push_str("        return NULL;\n");
}

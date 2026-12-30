//! Non-coercing C11 runtime contract validators for `check(...)` predicates.
//! Emits each distinct `(schema, type_args)` validator once and faults with `F005`
//! on violation without JSON parsing or primitive coercion.

use super::{ValEmitter, record_store::accepts, words::width_code};
use crate::emit_val_ext::{emit_bound, emit_range_message, field_default};
use crate::escape_c_str;
use prpl_pir::{PirExpr, PirFieldCheck, PirTypeCheck};
use prpl_syntax::bitwise::IntFormat;
use prpl_syntax::range_guard::MAX_DEPTH;
use prpl_syntax::record_contract::Entry;
use std::collections::BTreeSet;
use std::fmt::Write as _;

impl ValEmitter<'_> {
    pub(super) fn emit_type_guard_call(
        &mut self,
        out: &mut String,
        pad: &str,
        args: &[PirExpr],
        line: usize,
    ) -> String {
        let [
            value_expr,
            PirExpr::Text(schema),
            PirExpr::Bool(fallible),
            rest @ ..,
        ] = args
        else {
            self.errors
                .push("invalid internal __prpl_check_type call".to_owned());
            return "pv_null()".to_owned();
        };
        let type_args: Vec<String> = rest
            .iter()
            .filter_map(|a| match a {
                PirExpr::Text(s) => Some(s.clone()),
                _ => None,
            })
            .collect();
        let val = self.emit_expr(out, value_expr, pad);
        let id = self.register_type_guard(schema, type_args);
        format!("prpl_tguard_entry_{id}({val}, {fallible}, {line})")
    }

    fn register_type_guard(&mut self, schema: &str, type_args: Vec<String>) -> usize {
        let key = (schema.to_owned(), type_args);
        if let Some(&id) = self.type_guards.get(&key) {
            return id;
        }
        let id = self.type_guards.len();
        self.type_guards.insert(key, id);
        id
    }

    pub(super) fn emit_type_guards(&mut self) -> (String, String) {
        let mut decls = String::new();
        let mut bodies = String::new();
        let mut done: BTreeSet<(String, Vec<String>)> = BTreeSet::new();
        while let Some((key, id)) = self
            .type_guards
            .iter()
            .find(|(k, _)| !done.contains(*k))
            .map(|(k, &id)| (k.clone(), id))
        {
            done.insert(key.clone());
            let (schema, type_args) = key;
            let _ = writeln!(
                decls,
                "static const char *prpl_tguard_{id}(prpl_val_t v, unsigned depth);"
            );
            let _ = writeln!(
                decls,
                "static prpl_val_t prpl_tguard_entry_{id}(prpl_val_t v, bool fallible, int line);"
            );
            self.emit_type_guard_body(&mut bodies, id, &schema, &type_args);
            let _ = writeln!(
                bodies,
                "static prpl_val_t prpl_tguard_entry_{id}(prpl_val_t v, bool fallible, int line) {{\n    if (g_prpl_in_fault || (fallible && v.tag != PV_NULL && pv_is_fail(v))) return v;\n    const char *why = prpl_tguard_{id}(v, 0);\n    if (why) prpl_fault(PRPL_CODE_F005, why, line);\n    return v;\n}}"
            );
        }
        (decls, bodies)
    }

    fn emit_type_guard_body(
        &mut self,
        out: &mut String,
        id: usize,
        schema: &str,
        type_args: &[String],
    ) {
        let _ = writeln!(
            out,
            "static const char *prpl_tguard_{id}(prpl_val_t v, unsigned depth) {{"
        );
        let _ = writeln!(out, "    (void)v;");
        let _ = writeln!(
            out,
            "    if (depth >= {MAX_DEPTH}) return PRPL_MSG_RANGE_DEPTH;"
        );
        if let Some(inner) = schema.strip_suffix('?') {
            let child = self.register_type_guard(inner, Vec::new());
            let _ = writeln!(out, "    if (v.tag == PV_NULL) return NULL;");
            let _ = writeln!(out, "    return prpl_tguard_{child}(v, depth + 1);\n}}");
            return;
        }
        if let Some(elem) = schema.strip_suffix("[]") {
            let child = self.register_type_guard(elem, Vec::new());
            out.push_str(
                "    if (v.tag != PV_LIST || !v.as.list) return PRPL_MSG_EXPECTED_LIST;\n",
            );
            let _ = writeln!(
                out,
                "    for (int64_t i = 0; i < v.as.list->len; ++i) {{\n        const char *why = prpl_tguard_{child}(pv_at(v.as.list, i), depth + 1);\n        if (why) return why;\n    }}\n    return NULL;\n}}"
            );
            return;
        }
        if let Some(tc) = self.module.type_checks.get(schema).cloned() {
            self.emit_schema_guard(out, &tc, type_args);
            out.push_str("    return NULL;\n}\n");
            return;
        }
        emit_primitive_guard(out, schema, self.module.enums.contains_key(schema));
        out.push_str("}\n");
    }

    fn emit_schema_guard(&mut self, out: &mut String, tc: &PirTypeCheck, type_args: &[String]) {
        if !tc.axes.is_empty() {
            let matches = super::array_matches("v", &tc.axes);
            let child = self.register_type_guard(&tc.base, Vec::new());
            let _ = writeln!(out, "    if (!({matches})) return PRPL_MSG_SHAPE_MISMATCH;");
            let _ = writeln!(
                out,
                "    const char *why = prpl_tguard_{child}(v, depth + 1);\n    if (why) return why;"
            );
        } else if let Some(lit) = &tc.literal {
            let test = accepts(&[Entry::Literal(lit.clone())], "v");
            let _ = writeln!(out, "    if (!({test})) return PRPL_MSG_EXPECTED_LITERAL;");
        } else if tc.base == "record" || tc.index.is_some() {
            self.emit_record_guard(out, tc);
        } else if !tc.alternatives.is_empty() {
            self.emit_union_guard(out, &tc.alternatives);
        } else {
            let base_id = self.register_type_guard(&tc.base, Vec::new());
            let _ = writeln!(
                out,
                "    const char *why = prpl_tguard_{base_id}(v, depth + 1);\n    if (why) return why;"
            );
            if let Some((lo, hi, ref msg)) = tc.limits {
                let message = emit_range_message(lo, hi, msg.as_deref());
                let _ = writeln!(
                    out,
                    "    if (!pv_in_range(v, {}, {})) return {message};",
                    emit_bound(lo),
                    emit_bound(hi)
                );
            }
        }
        if let Some((param, cond_expr, msg)) = &tc.check
            && type_args.len() >= tc.type_params.len()
        {
            self.emit_check_predicate(out, param, cond_expr, msg, &tc.type_params, type_args);
        }
    }

    fn emit_record_guard(&mut self, out: &mut String, tc: &PirTypeCheck) {
        out.push_str("    if (v.tag != PV_REC || !v.as.rec) return PRPL_MSG_EXPECTED_RECORD;\n");
        for (i, field) in tc.fields.iter().enumerate() {
            self.emit_field_guard(out, i, field);
        }
        if let Some(contract) = &tc.index {
            emit_index_contract_guard(out, &tc.fields, contract);
        }
    }

    fn emit_field_guard(&mut self, out: &mut String, idx: usize, f: &PirFieldCheck) {
        let key = escape_c_str(&f.info.name);
        let _ = writeln!(
            out,
            "    const prpl_val_t *f{idx} = pv_record_lookup(v.as.rec, \"{key}\");"
        );
        if !f.info.optional && field_default(&f.info).is_none() {
            let _ = writeln!(
                out,
                "    if (!f{idx}) return PRPL_MSG_MISSING_REQUIRED_FIELD;"
            );
        }
        let child = self.register_type_guard(&f.base, Vec::new());
        let _ = writeln!(out, "    if (f{idx}) {{");
        if f.info.optional {
            let _ = writeln!(out, "        if (f{idx}->tag != PV_NULL) {{");
            emit_field_value_check(out, "            ", idx, child, f);
            out.push_str("        }\n");
        } else {
            emit_field_value_check(out, "        ", idx, child, f);
        }
        out.push_str("    }\n");
    }

    fn emit_union_guard(&mut self, out: &mut String, alternatives: &[String]) {
        out.push_str("    bool matched = false;\n");
        for alt in alternatives {
            let child = self.register_type_guard(alt, Vec::new());
            let _ = writeln!(
                out,
                "    if (!matched && !prpl_tguard_{child}(v, depth + 1)) matched = true;"
            );
        }
        out.push_str("    if (!matched) return PRPL_MSG_NO_MATCHING_UNION_MEMBER;\n");
    }

    fn emit_check_predicate(
        &mut self,
        out: &mut String,
        param: &str,
        cond_expr: &PirExpr,
        msg: &str,
        type_params: &[String],
        type_args: &[String],
    ) {
        let saved_locals = std::mem::take(&mut self.local_vars);
        self.local_vars.push(BTreeSet::new());
        out.push_str("    {\n");
        let _ = writeln!(out, "        prpl_val_t prpl_v_{param} = v;");
        let _ = writeln!(out, "        (void)prpl_v_{param};");
        self.declare_var(param);
        for (tp, ta) in type_params.iter().zip(type_args.iter()) {
            let _ = writeln!(
                out,
                "        prpl_val_t prpl_v_{tp} = pv_text(\"{}\");",
                escape_c_str(ta)
            );
            let _ = writeln!(out, "        (void)prpl_v_{tp};");
            self.declare_var(tp);
        }
        let cv = self.emit_expr(out, cond_expr, "        ");
        let _ = writeln!(
            out,
            "        if (!pv_truthy({cv})) return \"{}\";",
            escape_c_str(msg)
        );
        out.push_str("    }\n");
        self.local_vars = saved_locals;
    }
}

fn emit_field_value_check(
    out: &mut String,
    pad: &str,
    idx: usize,
    child: usize,
    f: &PirFieldCheck,
) {
    if let Some(lit) = &f.literal {
        let test = accepts(&[Entry::Literal(lit.clone())], &format!("(*f{idx})"));
        let _ = writeln!(out, "{pad}if (!({test})) return PRPL_MSG_EXPECTED_LITERAL;");
    } else {
        let _ = writeln!(
            out,
            "{pad}const char *fwhy{idx} = prpl_tguard_{child}(*f{idx}, depth + 1);"
        );
        let _ = writeln!(out, "{pad}if (fwhy{idx}) return fwhy{idx};");
    }
    if let Some((lo, hi, ref msg)) = f.limits {
        let message = emit_range_message(lo, hi, msg.as_deref());
        let _ = writeln!(
            out,
            "{pad}if (!pv_in_range(*f{idx}, {}, {})) return {message};",
            emit_bound(lo),
            emit_bound(hi)
        );
    }
}

fn emit_index_contract_guard(
    out: &mut String,
    fields: &[PirFieldCheck],
    contract: &prpl_syntax::record_contract::RecordContract,
) {
    let other_entries = contract.for_key("");
    if other_entries.is_empty() {
        return;
    }
    let test = accepts(other_entries, "v.as.rec->entries[i].val");
    out.push_str("    for (int64_t i = 0; i < v.as.rec->len; ++i) {\n");
    for i in 0..fields.len() {
        let _ = writeln!(
            out,
            "        if (&v.as.rec->entries[i].val == f{i}) continue;"
        );
    }
    let _ = writeln!(
        out,
        "        if (!({test})) return PRPL_MSG_INVALID_RECORD_FIELD;\n    }}"
    );
}

fn emit_primitive_guard(out: &mut String, schema: &str, is_enum: bool) {
    if let Some(fmt) = IntFormat::named(schema) {
        let width = width_code(fmt);
        let _ = writeln!(
            out,
            "    return pv_word_fits(v, {width}, {}) ? NULL : PRPL_MSG_INT_OUT_OF_RANGE;",
            fmt.signed
        );
        return;
    }
    if let Some(entry) = Entry::primitive(schema) {
        let test = accepts(&[entry], "v");
        let _ = writeln!(out, "    return ({test}) ? NULL : PRPL_MSG_TYPED_VALUE;");
        return;
    }
    match schema {
        "record" => out.push_str("    return v.tag == PV_REC ? NULL : PRPL_MSG_EXPECTED_RECORD;\n"),
        "decimal" | "Decimal" => {
            out.push_str("    return v.tag == PV_DECIMAL ? NULL : PRPL_MSG_TYPED_VALUE;\n");
        }
        _ if is_enum => {
            let escaped = escape_c_str(schema);
            let _ = writeln!(
                out,
                "    return (v.tag == PV_ENUM && v.as.en && strcmp(v.as.en->enum_name, \"{escaped}\") == 0) ? NULL : PRPL_MSG_TYPED_VALUE;"
            );
        }
        _ => out.push_str("    return NULL;\n"),
    }
}

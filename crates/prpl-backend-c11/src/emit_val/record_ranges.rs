//! Emit static C tables shared by every traversal of a typed record binding.
use crate::escape_c_str;
use prpl_syntax::record_ranges::MergedRange;
use std::fmt::Write as _;

pub(super) fn emit(out: &mut String, pad: &str, record: &str, rules: &[MergedRange], line: usize) {
    for (id, rule) in rules.iter().enumerate() {
        let MergedRange::Record(fields) = rule else {
            continue;
        };
        if fields.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "{pad}static const prpl_range_field {record}_fields_{id}[] = {{"
        );
        for field in fields {
            let name = escape_c_str(&field.name);
            let _ = writeln!(
                out,
                "{pad}    {{\"{name}\", {}, {}, {}}},",
                field.target, field.allow_absent, field.optional
            );
        }
        let _ = writeln!(out, "{pad}}};");
    }
    let _ = writeln!(
        out,
        "{pad}static const prpl_range_rule {record}_rules[] = {{"
    );
    for (id, rule) in rules.iter().enumerate() {
        let row = match rule {
            MergedRange::Integer { lo, hi, detail } => format!(
                "\"{}\", {}, {}, NULL, 0",
                escape_c_str(detail),
                crate::emit_val_ext::integer_literal(*lo),
                crate::emit_val_ext::integer_literal(*hi)
            ),
            MergedRange::Record(fields) if fields.is_empty() => "NULL, 0, 0, NULL, 0".into(),
            MergedRange::Record(fields) => {
                format!("NULL, 0, 0, {record}_fields_{id}, {}", fields.len())
            }
        };
        let _ = writeln!(out, "{pad}    {{{row}}},");
    }
    let _ = writeln!(
        out,
        "{pad}}};\n{pad}pv_check_merged_ranges({record}, {record}_rules, {line});"
    );
}

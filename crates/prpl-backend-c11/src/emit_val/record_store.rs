//! Guard a resolved key before changing the destination record.
use crate::emit_val_ext::integer_literal;
use crate::escape_c_str;
use prpl_syntax::ast::LiteralType;
use prpl_syntax::record_contract::{Entry, RecordContract};
use std::fmt::Write as _;

pub(super) fn emit(
    out: &mut String,
    pad: &str,
    key: &str,
    rhs: &str,
    contract: &RecordContract,
    line: usize,
) {
    let _ = writeln!(
        out,
        "{pad}if ({key}.tag != PV_TEXT) prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_MUST_BE_TEXT, {line});"
    );
    for (name, rules) in &contract.fields {
        let condition = accepts(rules, rhs);
        let message = escape_c_str(&prpl_diag::runtime::invalid_record_field(name));
        let name = escape_c_str(name);
        let _ = writeln!(out, "{pad}if (strcmp({key}.as.s, \"{name}\") == 0) {{");
        let _ = writeln!(
            out,
            "{pad}    if (!({condition})) prpl_fault(PRPL_CODE_F005, \"{message}\", {line});"
        );
        let _ = write!(out, "{pad}}} else ");
    }
    let condition = accepts(&contract.index, rhs);
    let _ = writeln!(
        out,
        "{pad}if (!({condition})) prpl_fault(PRPL_CODE_F005, PRPL_MSG_INVALID_RECORD_FIELD, {line});"
    );
}

pub(crate) fn accepts(entries: &[Entry], var: &str) -> String {
    if entries.is_empty() {
        return "false".to_owned();
    }
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Int => format!("{var}.tag == PV_INT"),
            Entry::Float => format!("{var}.tag == PV_FLOAT"),
            Entry::Text => format!("{var}.tag == PV_TEXT"),
            Entry::Bool => format!("{var}.tag == PV_BOOL"),
            Entry::Null => format!("{var}.tag == PV_NULL"),
            Entry::Literal(LiteralType::Text(value)) => format!(
                "({var}.tag == PV_TEXT && strcmp({var}.as.s, \"{}\") == 0)",
                escape_c_str(value)
            ),
            Entry::Literal(LiteralType::Int(value)) => format!(
                "({var}.tag == PV_INT && {var}.as.i == {})",
                integer_literal(*value)
            ),
            Entry::Literal(LiteralType::Bool(value)) => {
                format!("({var}.tag == PV_BOOL && {var}.as.b == {value})")
            }
        })
        .collect::<Vec<_>>()
        .join(" || ")
}

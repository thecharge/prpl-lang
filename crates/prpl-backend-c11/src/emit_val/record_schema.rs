//! Native validation for literal tags and open dictionaries.
use crate::emit_val::{ValEmitter, record_store::accepts};
use crate::emit_val_ext::schema_call_in;
use crate::escape_c_str;
use prpl_syntax::ast::LiteralType;
use prpl_syntax::record_contract::{Discriminator, Entry, RecordContract};
use std::fmt::Write as _;

pub(crate) fn literal(value: &str, tag: &LiteralType) -> String {
    let test = accepts(&[Entry::Literal(tag.clone())], value);
    format!(
        "({value}.tag == PV_ERR || ({test})) ? {value} : pv_err(\"ValidationError\", PRPL_MSG_EXPECTED_LITERAL)"
    )
}

pub(crate) fn tagged(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    input: &str,
    result: &str,
    tag: &Discriminator,
    members: &[String],
) {
    let key = escape_c_str(&tag.name);
    let name = em.fresh("tag");
    let _ = writeln!(out, "{pad}prpl_val_t {result} = pv_parse_json({input});");
    let _ = writeln!(out, "{pad}if ({result}.tag != PV_ERR) {{");
    let _ = writeln!(
        out,
        "{pad}    prpl_val_t {name} = pv_rec_get_field({result}, \"{key}\");"
    );
    for (value, member) in tag.tags.iter().zip(members) {
        let condition = accepts(&[Entry::Literal(value.clone())], &name);
        let checked = schema_call_in(em, result, member, true);
        let _ = writeln!(
            out,
            "{pad}    if ({condition}) {{ {result} = {checked}; }} else"
        );
    }
    let _ = writeln!(
        out,
        "{pad}    {{ {result} = pv_err_path(\"ValidationError\", PRPL_MSG_EXPECTED_LITERAL, \"{key}\"); }}"
    );
    let _ = writeln!(out, "{pad}}}");
}

pub(crate) fn open(
    out: &mut String,
    pad: &str,
    input: &str,
    result: &str,
    contract: &RecordContract,
) {
    let _ = writeln!(out, "{pad}prpl_val_t {result} = pv_parse_json({input});");
    let _ = writeln!(
        out,
        "{pad}if ({result}.tag != PV_ERR && {result}.tag != PV_REC) {result} = pv_err(\"ValidationError\", PRPL_MSG_EXPECTED_RECORD);"
    );
    for field in &contract.required {
        let key = escape_c_str(field);
        let _ = writeln!(
            out,
            "{pad}if ({result}.tag == PV_REC && !pv_record_lookup({result}.as.rec, \"{key}\")) {result} = pv_err_path(\"ValidationError\", PRPL_MSG_MISSING_REQUIRED_FIELD, \"{key}\");"
        );
    }
    let _ = writeln!(out, "{pad}if ({result}.tag == PV_REC) {{");
    let _ = writeln!(
        out,
        "{pad}    for (int64_t i = 0; i < {result}.as.rec->len; ++i) {{"
    );
    let _ = writeln!(
        out,
        "{pad}        const char *key = {result}.as.rec->entries[i].key;"
    );
    let _ = writeln!(
        out,
        "{pad}        prpl_val_t item = {result}.as.rec->entries[i].val;"
    );
    let _ = writeln!(
        out,
        "{pad}        bool valid = {};",
        accepts(&contract.index, "item")
    );
    for (field, entries) in &contract.fields {
        let key = escape_c_str(field);
        let _ = writeln!(
            out,
            "{pad}        if (!strcmp(key, \"{key}\")) valid = {};",
            accepts(entries, "item")
        );
    }
    let _ = writeln!(
        out,
        "{pad}        if (!valid) {{ {result} = pv_err_path(\"ValidationError\", PRPL_MSG_INVALID_RECORD_FIELD, key); break; }}"
    );
    let _ = writeln!(out, "{pad}    }}\n{pad}}}");
}

pub(crate) fn member_primitive(ty: &str) -> String {
    let test = if let Some(entry) = Entry::primitive(ty) {
        accepts(&[entry], "value")
    } else {
        match ty {
            prpl_constants::types::UINT64 => "pv_is_uint64(value)".to_owned(),
            "decimal" | "Decimal" => "value.tag == PV_DECIMAL".to_owned(),
            "record" => "value.tag == PV_REC".to_owned(),
            _ => format!(
                "value.tag == PV_ENUM && !strcmp(value.as.en->enum_name, \"{}\")",
                escape_c_str(ty)
            ),
        }
    };
    format!(
        "(value.tag == PV_ERR || ({test})) ? value : pv_err(\"ValidationError\", PRPL_MSG_NO_MATCHING_UNION_MEMBER)"
    )
}

pub(crate) fn union(
    em: &mut ValEmitter<'_>,
    out: &mut String,
    pad: &str,
    iv: &str,
    result: &str,
    alternatives: &[String],
    member: bool,
) {
    let input = em.fresh("union_input");
    let source = if member {
        iv.to_owned()
    } else {
        format!("pv_union_input({iv})")
    };
    let _ = writeln!(out, "{pad}prpl_val_t {input} = {source};");
    let _ = writeln!(
        out,
        "{pad}prpl_val_t {result} = {input}.tag == PV_ERR ? {input} : pv_err(\"ValidationError\", PRPL_MSG_NO_MATCHING_UNION_MEMBER);"
    );
    for alternative in alternatives {
        let checked = schema_call_in(em, &input, alternative, true);
        let _ = writeln!(
            out,
            "{pad}if ({input}.tag != PV_ERR && {result}.tag == PV_ERR) {{
{pad}    prpl_val_t candidate = {checked};
{pad}    if (candidate.tag != PV_ERR) {result} = candidate;
{pad}}}"
        );
    }
}

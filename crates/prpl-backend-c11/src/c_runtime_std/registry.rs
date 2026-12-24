//! Emit lookup tables from the same immutable dataset used by the VM.
use crate::escape_c_str;
use prpl_stdlib::iso::registry::{ASSOCIATIONS, COUNTRIES, CURRENCIES, NOTICE};
use std::fmt::Write as _;

fn date(raw: Option<&str>) -> String {
    raw.map_or_else(|| "NULL".to_owned(), |d| format!("\"{}\"", escape_c_str(d)))
}

pub(super) fn emit(out: &mut String) {
    writeln!(out, "\n/*{NOTICE}*/\n#define PRPL_REGISTRY_DATA 1").unwrap();
    out.push_str("static const unsigned short pv_calling_codes[][2] = {\n");
    for (first, last) in prpl_stdlib::iso::parts::PREFIXES {
        writeln!(out, "{{{first},{last}}},").unwrap();
    }
    out.push_str("};\n");
    out.push_str("static const struct pv_iso_entry { const char *code, *alpha3, *numeric, *name; int digits; } pv_countries[] = {\n");
    for row in COUNTRIES {
        writeln!(
            out,
            "{{\"{}\",\"{}\",\"{}\",\"{}\",-1}},",
            row.code.as_str(),
            row.alpha3,
            row.numeric,
            escape_c_str(row.name)
        )
        .unwrap();
    }
    out.push_str("};\nstatic const struct pv_iso_entry pv_currencies[] = {\n");
    for row in CURRENCIES {
        writeln!(
            out,
            "{{\"{}\",NULL,\"{}\",\"{}\",{}}},",
            row.code.as_str(),
            row.numeric,
            escape_c_str(row.name),
            row.minor_units.map_or(-1, i32::from)
        )
        .unwrap();
    }
    out.push_str("};\nstatic const struct pv_iso_period { const char *country, *currency, *from, *to; int tender; } pv_periods[] = {\n");
    for row in ASSOCIATIONS {
        writeln!(
            out,
            "{{\"{}\",\"{}\",{},{},{}}},",
            row.country.as_str(),
            row.currency,
            date(row.from),
            date(row.to),
            u8::from(row.tender)
        )
        .unwrap();
    }
    out.push_str("};\n");
}

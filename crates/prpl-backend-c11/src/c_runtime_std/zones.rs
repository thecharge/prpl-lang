//! Emit the VM's shared timelines once, only when a zoned operation is present.
use prpl_stdlib::time::zones::{END_MS, NAMES, TABLES};
use std::fmt::Write as _;

pub(super) fn emit(out: &mut String) {
    writeln!(out,"\n/* IANA 2026f, public domain */\n#define PRPL_ZONE_DATA 1\n#define PV_ZONE_END {END_MS}LL").unwrap();
    out.push_str("static const struct { uint32_t start; int32_t east; } pv_zone_rows[] = {\n");
    let mut ranges = Vec::new();
    let mut n = 0;
    for table in TABLES {
        ranges.push((n, n + table.len()));
        for (start, east) in *table {
            writeln!(out, "{{{start}u,{east}}},").unwrap();
        }
        n += table.len();
    }
    out.push_str("};\nstruct pv_zone {const char *name; uint32_t first,end;};\nstatic const struct pv_zone pv_zones[] = {\n");
    for &(name, index) in NAMES {
        let (first, end) = ranges[index];
        writeln!(out, "{{\"{}\",{first},{end}}},", crate::escape_c_str(name)).unwrap();
    }
    out.push_str("};\n");
}

//! Generate native case mappings using the same Rust Unicode tables as the VM.
use std::{fmt::Write as _, path::PathBuf};

fn encoded(value: impl Iterator<Item = char>, original: char) -> String {
    let mapped: String = value.collect();
    if mapped == original.to_string() {
        return String::new();
    }
    assert!(mapped.len() <= 12);
    mapped.bytes().fold(String::new(), |mut out, byte| {
        write!(out, "\\x{byte:02x}").unwrap();
        out
    })
}

// Rust's contextual sigma distinguishes cased, case-ignorable and other scalars.
// An ignorable scalar passes the following letter through to the sigma rule.
fn context(c: char) -> u8 {
    if format!("AΣ{c}B").to_lowercase().starts_with("aς") {
        0
    } else if format!("AΣ{c}").to_lowercase().starts_with("aς") {
        2
    } else {
        1
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut table = String::new();
    for c in char::MIN..=char::MAX {
        let lower = encoded(c.to_lowercase(), c);
        let upper = encoded(c.to_uppercase(), c);
        let class = context(c);
        if class != 0 || !lower.is_empty() || !upper.is_empty() {
            writeln!(
                table,
                "{{{}u,{class},\"{lower}\",\"{upper}\"}},",
                u32::from(c)
            )
            .unwrap();
        }
    }
    let dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(dir.join("case_table.inc"), table).unwrap();
}

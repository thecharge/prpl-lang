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

fn emit_case_table() -> String {
    let mut lower_single: Vec<(u32, i32)> = Vec::new();
    let mut upper_single: Vec<(u32, i32)> = Vec::new();
    let mut lower_exc: Vec<(u32, String)> = Vec::new();
    let mut upper_exc: Vec<(u32, String)> = Vec::new();
    let mut ctx_runs: Vec<(u32, u16, u8)> = Vec::new();

    for c in char::MIN..=char::MAX {
        let cp = u32::from(c);
        collect_mapping(c, c.to_lowercase(), &mut lower_single, &mut lower_exc);
        collect_mapping(c, c.to_uppercase(), &mut upper_single, &mut upper_exc);
        let cls = context(c);
        if cls != 0 {
            if let Some(last) = ctx_runs.last_mut()
                && last.2 == cls
                && last.0 + u32::from(last.1) == cp
                && last.1 < u16::MAX
            {
                last.1 += 1;
            } else {
                ctx_runs.push((cp, 1, cls));
            }
        }
    }

    let mut out =
        String::from("#ifndef PRPL_CASE_STORAGE\n#define PRPL_CASE_STORAGE static\n#endif\n");
    write_case_ranges(&mut out, "prpl_lower_ranges", &lower_single);
    write_case_ranges(&mut out, "prpl_upper_ranges", &upper_single);
    write_case_excs(&mut out, "prpl_lower_exc", &lower_exc);
    write_case_excs(&mut out, "prpl_upper_exc", &upper_exc);
    out.push_str("PRPL_CASE_STORAGE const prpl_ctx_range prpl_case_ctx[] = {\n");
    for (first, count, cls) in ctx_runs {
        writeln!(out, "{{{first}u,{count}u,{cls}u}},").unwrap();
    }
    out.push_str("};\n");
    out.push_str("PRPL_CASE_STORAGE const size_t prpl_case_ctx_len = sizeof(prpl_case_ctx) / sizeof(prpl_case_ctx[0]);\n");
    out
}

fn collect_mapping(
    original: char,
    iter: impl Iterator<Item = char>,
    single: &mut Vec<(u32, i32)>,
    exc: &mut Vec<(u32, String)>,
) {
    let chars: Vec<char> = iter.collect();
    if chars.len() == 1 && chars[0] == original {
        return;
    }
    if chars.len() == 1 {
        let delta = i64::from(u32::from(chars[0])) - i64::from(u32::from(original));
        single.push((u32::from(original), i32::try_from(delta).unwrap()));
    } else {
        let mapped = encoded(chars.into_iter(), original);
        exc.push((u32::from(original), mapped));
    }
}

fn write_case_ranges(out: &mut String, name: &str, items: &[(u32, i32)]) {
    let mut ranges: Vec<(u32, i32, u16, u16)> = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let (first, delta) = items[i];
        let mut count: u16 = 1;
        let mut step: u16 = 1;
        if i + 1 < items.len() && items[i + 1].1 == delta {
            let diff = items[i + 1].0 - first;
            if diff <= 2 {
                step = u16::try_from(diff).unwrap();
                while i + usize::from(count) < items.len()
                    && count < u16::MAX
                    && items[i + usize::from(count)].1 == delta
                    && items[i + usize::from(count)].0 == first + u32::from(count) * u32::from(step)
                {
                    count += 1;
                }
            }
        }
        ranges.push((first, delta, count, step));
        i += usize::from(count);
    }
    writeln!(out, "PRPL_CASE_STORAGE const prpl_case_range {name}[] = {{").unwrap();
    for (first, delta, count, step) in ranges {
        writeln!(out, "{{{first}u,{delta},{count}u,{step}u}},").unwrap();
    }
    out.push_str("};\n");
    writeln!(
        out,
        "PRPL_CASE_STORAGE const size_t {name}_len = sizeof({name}) / sizeof({name}[0]);"
    )
    .unwrap();
}

fn write_case_excs(out: &mut String, name: &str, excs: &[(u32, String)]) {
    writeln!(out, "PRPL_CASE_STORAGE const prpl_case_exc {name}[] = {{").unwrap();
    if excs.is_empty() {
        out.push_str("{0xFFFFFFFFu,\"\"},\n");
    } else {
        for (scalar, mapped) in excs {
            writeln!(out, "{{{scalar}u,\"{mapped}\"}},").unwrap();
        }
    }
    out.push_str("};\n");
    writeln!(
        out,
        "PRPL_CASE_STORAGE const size_t {name}_len = sizeof({name}) / sizeof({name}[0]);"
    )
    .unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(dir.join("case_table.inc"), emit_case_table()).unwrap();
    std::fs::write(dir.join("regex_alphabet.inc"), regex_alphabet()).unwrap();
}

/// Emit the same input alphabet and case predicates the Rust matcher uses.
fn regex_alphabet() -> String {
    use prpl_constants::regex::{self, case_pair};
    let mut out = String::new();
    writeln!(
        out,
        "enum {{ PRPL_RX_WORD={}, PRPL_RX_META={}, PRPL_RX_REPEAT={}, PRPL_RX_WIDE_ALIAS={} }};",
        regex::WORD,
        regex::META,
        regex::REPEAT,
        regex::WIDE_ALIAS
    )
    .unwrap();
    for (name, classify) in [
        ("flags", regex::flags as fn(u8) -> u8),
        ("shorthand", regex::shorthand),
        ("escaped", regex::escaped),
    ] {
        writeln!(out, "static const uint8_t prpl_rx_{name}[256] = {{").unwrap();
        for byte in u8::MIN..=u8::MAX {
            write!(out, "{},", classify(byte)).unwrap();
            if byte % 32 == 31 {
                out.push('\n');
            }
        }
        out.push_str("};\n");
    }
    out.push_str(
        "typedef struct { uint32_t first; int32_t delta; uint16_t count, step; } prpl_rx_map;\n",
    );
    out.push_str("static const uint32_t prpl_rx_alternates[][2] = {\n");
    for &(key, alias) in regex::ALTERNATES {
        writeln!(out, "{{{},{}}},", u32::from(key), u32::from(alias)).unwrap();
    }
    out.push_str("};\n");
    for (name, upper) in [("fold", false), ("upper", true)] {
        let changes = ('\u{80}'..=char::MAX).filter_map(|c| {
            let pair = case_pair(c);
            let target = if upper { pair.1 } else { pair.0 };
            (c != target).then(|| {
                (
                    u32::from(c),
                    i64::from(u32::from(target)) - i64::from(u32::from(c)),
                )
            })
        });
        writeln!(out, "static const prpl_rx_map prpl_rx_{name}[] = {{").unwrap();
        let mut changes = changes.peekable();
        while let Some((first, delta)) = changes.next() {
            let step = match changes.peek() {
                Some(&(next, d)) if d == delta && next - first <= 2 => next - first,
                _ => 1,
            };
            let mut count = 1;
            while changes.next_if_eq(&(first + count * step, delta)).is_some() {
                count += 1;
            }
            assert!(u16::try_from(count).is_ok());
            writeln!(out, "{{{first},{delta},{count},{step}}},").unwrap();
        }
        out.push_str("};\n");
    }
    out
}

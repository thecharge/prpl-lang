//! Compile real PRPL scalar IR and its individually selectable mutations together.
use prpl_backend_llvm::emit_typed_llvm_ir;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const SOURCE: &str = "
fn int_sum(x: int, y: int): int { return x + y }
fn int_difference(x: int, y: int): int { return x - y }
fn int_product(x: int, y: int): int { return x * y }
fn int_negative(x: int): int { return -x }
fn int_equal(x: int, y: int): bool { return x == y }
fn int_different(x: int, y: int): bool { return x != y }
fn int_below(x: int, y: int): bool { return x < y }
fn int_at_most(x: int, y: int): bool { return x <= y }
fn int_above(x: int, y: int): bool { return x > y }
fn int_at_least(x: int, y: int): bool { return x >= y }
fn bool_equal(x: bool, y: bool): bool { return x == y }
fn bool_different(x: bool, y: bool): bool { return x != y }
fn bool_both(x: bool, y: bool): bool { return x && y }
fn bool_either(x: bool, y: bool): bool { return x || y }
fn bool_invert(x: bool): bool { return !x }
fn float_sum(x: float, y: float): float { return x + y }
fn float_difference(x: float, y: float): float { return x - y }
fn float_product(x: float, y: float): float { return x * y }
fn float_ratio(x: float, y: float): float { return x / y }
fn float_negative(x: float): float { return -x }
fn float_equal(x: float, y: float): bool { return x == y }
fn float_different(x: float, y: float): bool { return x != y }
fn float_below(x: float, y: float): bool { return x < y }
fn float_at_most(x: float, y: float): bool { return x <= y }
fn float_above(x: float, y: float): bool { return x > y }
fn float_at_least(x: float, y: float): bool { return x >= y }
fn pick_side(x: bool, y: int, z: int): int { if x { return y } else { return z } }
";

struct Site {
    name: &'static str,
    original: &'static str,
    replacement: &'static str,
    args: &'static str,
    ty: &'static str,
    expected: [i64; 2],
}

const fn site(
    name: &'static str,
    original: &'static str,
    replacement: &'static str,
    args: &'static str,
    ty: &'static str,
    expected: [i64; 2],
) -> Site {
    Site {
        name,
        original,
        replacement,
        args,
        ty,
        expected,
    }
}

const fn bits(x: f64) -> i64 {
    i64::from_ne_bytes(x.to_ne_bytes())
}

const INTS: &str = "i64 13, i64 5";
const EQUAL_INTS: &str = "i64 -2, i64 -2";
const BOOLS: &str = "i1 true, i1 false";
const FLOATS: &str = "double 6.000000e+00, double 2.000000e+00";
const EQUAL_FLOATS: &str = "double -2.000000e+00, double -2.000000e+00";

const SITES: [Site; 27] = [
    site("int_sum", "add i64", "sub i64", INTS, "i64", [18, 8]),
    site("int_difference", "sub i64", "add i64", INTS, "i64", [8, 18]),
    site("int_product", "mul i64", "add i64", INTS, "i64", [65, 18]),
    site(
        "int_negative",
        "sub i64",
        "add i64",
        "i64 4",
        "i64",
        [-4, 4],
    ),
    site("int_equal", "icmp eq", "icmp ne", INTS, "i1", [0, 1]),
    site("int_different", "icmp ne", "icmp eq", INTS, "i1", [1, 0]),
    site(
        "int_below",
        "icmp slt",
        "icmp sle",
        EQUAL_INTS,
        "i1",
        [0, 1],
    ),
    site(
        "int_at_most",
        "icmp sle",
        "icmp slt",
        EQUAL_INTS,
        "i1",
        [1, 0],
    ),
    site(
        "int_above",
        "icmp sgt",
        "icmp sge",
        EQUAL_INTS,
        "i1",
        [0, 1],
    ),
    site(
        "int_at_least",
        "icmp sge",
        "icmp sgt",
        EQUAL_INTS,
        "i1",
        [1, 0],
    ),
    site("bool_equal", "icmp eq", "icmp ne", BOOLS, "i1", [0, 1]),
    site("bool_different", "icmp ne", "icmp eq", BOOLS, "i1", [1, 0]),
    site("bool_both", "and i1", "or i1", BOOLS, "i1", [0, 1]),
    site("bool_either", "or i1", "and i1", BOOLS, "i1", [1, 0]),
    site("bool_invert", "xor i1", "and i1", "i1 false", "i1", [1, 0]),
    site(
        "float_sum",
        "fadd",
        "fsub",
        FLOATS,
        "double",
        [bits(8.0), bits(4.0)],
    ),
    site(
        "float_difference",
        "fsub",
        "fadd",
        FLOATS,
        "double",
        [bits(4.0), bits(8.0)],
    ),
    site(
        "float_product",
        "fmul",
        "fadd",
        FLOATS,
        "double",
        [bits(12.0), bits(8.0)],
    ),
    site(
        "float_ratio",
        "fdiv",
        "fmul",
        FLOATS,
        "double",
        [bits(3.0), bits(12.0)],
    ),
    site(
        "float_negative",
        "fneg double",
        "fadd double 0.000000e+00,",
        "double 2.000000e+00",
        "double",
        [bits(-2.0), bits(2.0)],
    ),
    site("float_equal", "fcmp oeq", "fcmp one", FLOATS, "i1", [0, 1]),
    site(
        "float_different",
        "fcmp one",
        "fcmp oeq",
        FLOATS,
        "i1",
        [1, 0],
    ),
    site(
        "float_below",
        "fcmp olt",
        "fcmp ole",
        EQUAL_FLOATS,
        "i1",
        [0, 1],
    ),
    site(
        "float_at_most",
        "fcmp ole",
        "fcmp olt",
        EQUAL_FLOATS,
        "i1",
        [1, 0],
    ),
    site(
        "float_above",
        "fcmp ogt",
        "fcmp oge",
        EQUAL_FLOATS,
        "i1",
        [0, 1],
    ),
    site(
        "float_at_least",
        "fcmp oge",
        "fcmp ogt",
        EQUAL_FLOATS,
        "i1",
        [1, 0],
    ),
    site(
        "pick_side",
        "label %then.0, label %else.1",
        "label %else.1, label %then.0",
        "i1 true, i64 31, i64 47",
        "i64",
        [31, 47],
    ),
];

fn emitted_module() -> String {
    let parsed = prpl_syntax::parse(SOURCE, "bundle.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "bundle.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let module = prpl_pir::lower_program(&parsed.program, &checked);
    prpl_pir::pir_verify(&module).expect("invalid PIR");
    assert_eq!(module.functions.len(), SITES.len());
    let ir = emit_typed_llvm_ir(&module, None);
    assert_eq!(ir.matches("define ").count(), SITES.len(), "{ir}");
    ir
}

// Clone only the function containing this site, keeping its signature and attributes.
fn mutated_function(ir: &str, site: &Site) -> String {
    let name = site.name;
    let symbol = format!("@prpl_llvm_{name}(");
    let params = site
        .args
        .split(", ")
        .enumerate()
        .map(|(i, arg)| {
            let (ty, _) = arg.split_once(' ').unwrap();
            format!("{ty} %arg.{i}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let signature = format!("define {} {symbol}{params}) ", site.ty);
    assert_eq!(
        ir.matches(&signature).count(),
        1,
        "{signature} missing or duplicated\n{ir}"
    );
    let (_, tail) = ir.split_once(&signature).unwrap();
    let (body, _) = tail.split_once("\n}\n").unwrap();
    assert_eq!(body.matches(site.original).count(), 1, "{name}: {body}");
    assert_ne!(site.expected[0], site.expected[1], "{name}");
    let variant = body.replacen(site.original, site.replacement, 1);
    let header = signature.replacen(&symbol, &format!("@mutant_{name}("), 1);
    format!("{header}{variant}\n}}\n\n")
}

fn append_probe(ir: &mut String, id: usize, site: &Site) {
    let name = site.name;
    writeln!(ir, "  %active{id} = icmp eq i32 %selected, {id}").unwrap();
    writeln!(
        ir,
        "  %target{id} = select i1 %active{id}, ptr @mutant_{name}, ptr @prpl_llvm_{name}"
    )
    .unwrap();
    writeln!(
        ir,
        "  %value{id} = call {} %target{id}({})",
        site.ty, site.args
    )
    .unwrap();
    let value = match site.ty {
        "i64" => format!("%value{id}"),
        "i1" => {
            writeln!(ir, "  %wide{id} = zext i1 %value{id} to i64").unwrap();
            format!("%wide{id}")
        }
        "double" => {
            writeln!(ir, "  %wide{id} = bitcast double %value{id} to i64").unwrap();
            format!("%wide{id}")
        }
        _ => unreachable!(),
    };
    writeln!(
        ir,
        "  %count{id} = call i32 (ptr, ...) @printf(ptr @fmt, i64 {value})"
    )
    .unwrap();
}

// Read one printable selector per row. A is the baseline. B onwards activate one site.
fn bundle(ir: &str) -> String {
    let mut out = ir.to_owned();
    let mut names = std::collections::BTreeSet::new();
    for site in &SITES {
        assert!(names.insert(site.name), "duplicate site {}", site.name);
        out.push_str(&mutated_function(ir, site));
    }
    out.push_str(
        r#"
@fmt = private unnamed_addr constant [6 x i8] c"%lld\0A\00"
declare i32 @getchar()
declare i32 @printf(ptr, ...)
define i32 @main() {
entry:
  br label %read
read:
  %byte = call i32 @getchar()
  %eof = icmp eq i32 %byte, -1
  br i1 %eof, label %done, label %check
done:
  ret i32 0
bad:
  ret i32 64
check:
  %selected = sub i32 %byte, 65
"#,
    );
    writeln!(out, "  %valid = icmp ule i32 %selected, {}", SITES.len()).unwrap();
    out.push_str("  br i1 %valid, label %run, label %bad\nrun:\n");
    for (index, site) in SITES.iter().enumerate() {
        append_probe(&mut out, index + 1, site);
    }
    out.push_str("  br label %read\n}\n");
    out
}

fn build(dir: &Path, ir: &str) -> PathBuf {
    let input = dir.join("bundle.ll");
    let exe = dir
        .join("bundle")
        .with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::write(&input, ir).unwrap();
    let output = prpl_backend::toolchain::command("zig")
        .expect("required Zig compiler")
        .args(["cc", "-O0", "-Wno-override-module"])
        .arg(&input)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "LLVM bundle build failed: {output:?}"
    );
    exe
}

fn run(exe: &Path, selectors: &[u8]) -> Output {
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(selectors).unwrap();
    child.wait_with_output().unwrap()
}

fn verify_rows(output: &Output, selectors: &[u8]) {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    let mut lines = std::str::from_utf8(&output.stdout).unwrap().lines();
    for &selector in selectors {
        let selected = usize::from(selector - b'A');
        for (i, site) in SITES.iter().enumerate() {
            let observed = lines
                .next()
                .expect("missing probe result")
                .parse::<i64>()
                .unwrap();
            let changed = usize::from(selected == i + 1);
            assert_eq!(
                observed, site.expected[changed],
                "selector {selected}, probe {}",
                site.name
            );
        }
        if selected == 0 {
            println!("LLVM baseline clean ({} probes)", SITES.len());
        } else {
            let site = &SITES[selected - 1];
            println!(
                "LLVM site {selected} {} ({} -> {}) detected by {} ({:?})",
                site.name, site.original, site.replacement, site.name, site.expected
            );
        }
    }
    assert_eq!(lines.next(), None, "unexpected probe output");
}

#[test]
fn scalar_ir_mutations_are_detected_and_isolated() {
    let original = emitted_module();
    let combined = bundle(&original);
    let dir = tempfile::tempdir().unwrap();
    let exe = build(dir.path(), &combined);
    println!(
        "LLVM emitted={:x} bundle={:x} executable={:x}",
        Sha256::digest(&original),
        Sha256::digest(&combined),
        Sha256::digest(std::fs::read(&exe).unwrap())
    );
    let last = b'A' + u8::try_from(SITES.len()).unwrap();
    let invalid = run(&exe, &[last + 1]);
    assert_eq!(invalid.status.code(), Some(64), "{invalid:?}");
    assert!(
        invalid.stdout.is_empty() && invalid.stderr.is_empty(),
        "{invalid:?}"
    );
    let mut selectors = (b'A'..=last).collect::<Vec<_>>();
    selectors.push(b'A');
    verify_rows(&run(&exe, &selectors), &selectors);
}

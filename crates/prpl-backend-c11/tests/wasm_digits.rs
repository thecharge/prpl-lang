//! Native and browser display and JSON must match the VM at binary64 edges.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::Command;

fn samples() -> Vec<f64> {
    let mut values = vec![0.0, -0.0, f64::MAX, f64::MIN, 1.0, -1.0, f64::EPSILON];
    for exponent in 0..2047_u64 {
        let start = exponent << 52;
        if start > 0 {
            values.push(f64::from_bits(start - 1));
        }
        values.push(f64::from_bits(start));
        values.push(f64::from_bits(start + 1));
    }
    let mut state = 0x07ea_c810_45f2_a913_u64;
    for _ in 0..16384 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let x = f64::from_bits(state);
        if x.is_finite() {
            values.push(x);
        }
    }
    values
}

#[test]
fn shortest_decimal_matches_vm() {
    let temp = tempfile::tempdir().unwrap();
    let exe = temp.path().join("digits");
    let status = Command::new("cc")
        .args([
            "-std=c11",
            "-O2",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all",
            "-no-pie",
            "../../tests/hooks/wasm_digits.c",
            "-o",
        ])
        .arg(&exe)
        .status()
        .unwrap();
    assert!(status.success());
    let numbers = samples();
    let file = temp.path().join("values");
    let mut input = std::fs::File::create(&file).unwrap();
    for x in &numbers {
        input.write_all(&x.to_ne_bytes()).unwrap();
    }
    drop(input);
    let output = Command::new(exe)
        .stdin(std::fs::File::open(file).unwrap())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).unwrap();
    let mut rendered = printed.lines();
    for x in &numbers {
        let digits = rendered.next().unwrap();
        let json = rendered.next().unwrap();
        let encoded = prpl_stdlib::data::encode(&(*x).into(), "json").unwrap();
        assert_eq!(json, encoded, "JSON bits {:016x}", x.to_bits());
        let decoded: f64 = json.parse().unwrap();
        assert_eq!(decoded.to_bits(), x.to_bits(), "round trip {json}");
        let expected = if *x == 0.0 {
            "0".to_owned()
        } else {
            x.to_string()
        };
        assert_eq!(digits, expected, "bits {:016x}", x.to_bits());
    }
    assert!(rendered.next().is_none());
    println!(
        "{} finite binary64 display and JSON pairs matched",
        numbers.len()
    );
}

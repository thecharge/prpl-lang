//! Compile-time SI physical-unit parser eliminating runtime `pv_qty_parse` (`12.3`).
#![allow(clippy::many_single_char_names)]

pub(super) fn emit_quantity_c(value: f64, unit: &str) -> String {
    let (scaled, m, s, kg, a, rad) = parse_quantity_unit(value, unit);
    if m == 0 && s == 0 && kg == 0 && a == 0 && rad == 0 {
        format!("pv_float({scaled:?})")
    } else {
        format!("pv_qty({scaled:?}, {m}, {s}, {kg}, {a}, {rad})")
    }
}

const SI_UNITS: &[(&str, f64, i8, i8, i8, i8)] = &[
    ("kg", 1.0, 0, 0, 1, 0),
    ("g", 1e-3, 0, 0, 1, 0),
    ("mg", 1e-6, 0, 0, 1, 0),
    ("km", 1e3, 1, 0, 0, 0),
    ("cm", 1e-2, 1, 0, 0, 0),
    ("mm", 1e-3, 1, 0, 0, 0),
    ("m", 1.0, 1, 0, 0, 0),
    ("ms", 1e-3, 0, 1, 0, 0),
    ("us", 1e-6, 0, 1, 0, 0),
    ("ns", 1e-9, 0, 1, 0, 0),
    ("s", 1.0, 0, 1, 0, 0),
    ("A", 1.0, 0, 0, 0, 1),
    ("Hz", 1.0, 0, -1, 0, 0),
    ("N", 1.0, 1, -2, 1, 0),
    ("J", 1.0, 2, -2, 1, 0),
    ("W", 1.0, 2, -3, 1, 0),
];

/// Parse a compile-time unit literal (e.g. `"km/s^2"`) into `(scaled_value, m, s, kg, a, rad)`.
pub(super) fn parse_quantity_unit(value: f64, unit: &str) -> (f64, i8, i8, i8, i8, i8) {
    let bytes = unit.as_bytes();
    let (mut m, mut s, mut kg, mut a, mut rad) = (0i8, 0i8, 0i8, 0i8, 0i8);
    let mut scale = 1.0f64;
    let mut sign = 1i32;
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b' ' || ch == b'*' {
            i += 1;
            continue;
        }
        if ch == b'/' {
            sign = -1;
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let tok = &unit[start..i];
        let (exp, next_i) = parse_unit_exp(unit, bytes, i);
        i = next_i;
        let signed_exp = sign * exp;
        if tok == "rad" {
            rad = rad.saturating_add(i8::try_from(signed_exp).unwrap_or(0));
        } else if let Some(&(_, factor, um, us, ukg, ua)) =
            SI_UNITS.iter().find(|&&(name, ..)| name == tok)
        {
            if (factor - 1.0).abs() > f64::EPSILON {
                scale *= factor.powi(signed_exp);
            }
            let e = i8::try_from(signed_exp).unwrap_or(0);
            m = m.saturating_add(um.saturating_mul(e));
            s = s.saturating_add(us.saturating_mul(e));
            kg = kg.saturating_add(ukg.saturating_mul(e));
            a = a.saturating_add(ua.saturating_mul(e));
        }
    }
    (value * scale, m, s, kg, a, rad)
}

fn parse_unit_exp(unit: &str, bytes: &[u8], mut i: usize) -> (i32, usize) {
    if i >= bytes.len() || bytes[i] != b'^' {
        return (1, i);
    }
    i += 1;
    let es = i;
    if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
        i += 1;
    }
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    (unit[es..i].parse::<i32>().unwrap_or(1), i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_dimensionless_and_compound_si_units() {
        for &(v, u, exp) in &[
            (5.0, "", "pv_float(5.0)"),
            (2.0, "m", "pv_qty(2.0, 1, 0, 0, 0, 0)"),
            (3.0, "km", "pv_qty(3000.0, 1, 0, 0, 0, 0)"),
            (1.0, "rad", "pv_qty(1.0, 0, 0, 0, 0, 1)"),
            (2.0, "km/s^2", "pv_qty(2000.0, 1, -2, 0, 0, 0)"),
            (4.0, "m * s^-1", "pv_qty(4.0, 1, -1, 0, 0, 0)"),
            (1.0, "m * s^+2", "pv_qty(1.0, 1, 2, 0, 0, 0)"),
            (1.0, "N", "pv_qty(1.0, 1, -2, 1, 0, 0)"),
            (1.0, "A * rad^2", "pv_qty(1.0, 0, 0, 0, 1, 2)"),
            (3.0, "m/m", "pv_float(3.0)"),
            (1.0, "kg", "pv_qty(1.0, 0, 0, 1, 0, 0)"),
            (1.0, "s", "pv_qty(1.0, 0, 1, 0, 0, 0)"),
            (1.0, "A", "pv_qty(1.0, 0, 0, 0, 1, 0)"),
            (1.0, "m^0", "pv_float(1.0)"),
            (1.0, "m^", "pv_qty(1.0, 1, 0, 0, 0, 0)"),
        ] {
            assert_eq!(emit_quantity_c(v, u), exp, "{u}");
        }
        let (v, m, s, kg, a, rad) = parse_quantity_unit(10.0, "g / ms");
        assert!((v - 10.0).abs() < 1e-9);
        assert_eq!((m, s, kg, a, rad), (0, -1, 1, 0, 0));
        let (v2, m2, s2, kg2, a2, rad2) = parse_quantity_unit(2.0, "123 m");
        assert!((v2 - 2.0).abs() < 1e-9);
        assert_eq!((m2, s2, kg2, a2, rad2), (1, 0, 0, 0, 0));
    }
}

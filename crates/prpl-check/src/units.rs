//! Compile-time physical unit algebra (`E012`, `S-TYP-28..31`) and static array
//! shape & `NumPy`-style broadcasting rules (`S-TYP-32..35`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Canonical dimensional unit represented as `base_unit -> exponent`.
/// Empty map represents a dimensionless scalar (`1`).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct UnitDim {
    /// Non-zero unit exponents keyed alphabetically.
    pub factors: BTreeMap<String, i32>,
}

impl UnitDim {
    /// True when no unit dimensions remain (dimensionless `1`).
    pub fn is_dimensionless(&self) -> bool {
        self.factors.is_empty()
    }

    /// Parse a unit expression such as `"m/s^2"`, `"kg*m/s^2"`, or `"1"`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "1" {
            return Ok(Self::default());
        }
        let mut factors: BTreeMap<String, i32> = BTreeMap::new();
        let mut sign = 1i32;
        let mut token = String::new();
        for ch in trimmed.chars() {
            if ch == '*' || ch == '/' {
                apply_unit_term(&token, sign, &mut factors)?;
                token.clear();
                sign = if ch == '*' { 1 } else { -1 };
            } else if !ch.is_whitespace() {
                token.push(ch);
            }
        }
        apply_unit_term(&token, sign, &mut factors)?;
        Ok(Self { factors })
    }

    /// Multiply two unit dimensions (`a * b` adds exponents).
    #[must_use]
    pub fn mul(&self, other: &Self) -> Self {
        let mut out = self.factors.clone();
        for (unit, &exp) in &other.factors {
            let next = out.get(unit).copied().unwrap_or(0) + exp;
            if next == 0 {
                out.remove(unit);
            } else {
                out.insert(unit.clone(), next);
            }
        }
        Self { factors: out }
    }

    /// Divide two unit dimensions (`a / b` subtracts exponents).
    #[must_use]
    pub fn div(&self, other: &Self) -> Self {
        let mut out = self.factors.clone();
        for (unit, &exp) in &other.factors {
            let next = out.get(unit).copied().unwrap_or(0) - exp;
            if next == 0 {
                out.remove(unit);
            } else {
                out.insert(unit.clone(), next);
            }
        }
        Self { factors: out }
    }

    /// Raise a unit dimension to an integer power (`a ^ k`).
    #[must_use]
    pub fn pow(&self, exp: i32) -> Self {
        if exp == 0 {
            return Self::default();
        }
        let factors = self
            .factors
            .iter()
            .filter_map(|(k, &v)| {
                let prod = v.saturating_mul(exp);
                if prod == 0 {
                    None
                } else {
                    Some((k.clone(), prod))
                }
            })
            .collect();
        Self { factors }
    }

    /// Render a canonical human-readable unit string (e.g. `"m/s^2"`).
    pub fn format_canonical(&self) -> String {
        if self.factors.is_empty() {
            return "1".to_owned();
        }
        let mut num = Vec::new();
        let mut den = Vec::new();
        for (u, &exp) in &self.factors {
            if exp > 0 {
                num.push(format_factor(u, exp));
            } else {
                den.push(format_factor(u, -exp));
            }
        }
        let num_str = if num.is_empty() {
            "1".to_owned()
        } else {
            num.join("*")
        };
        if den.is_empty() {
            num_str
        } else {
            format!("{num_str}/{}", den.join("*"))
        }
    }
}

fn format_factor(unit: &str, exp: i32) -> String {
    if exp == 1 {
        unit.to_owned()
    } else {
        let mut s = String::new();
        let _ = write!(s, "{unit}^{exp}");
        s
    }
}

fn apply_unit_term(
    term: &str,
    sign: i32,
    factors: &mut BTreeMap<String, i32>,
) -> Result<(), String> {
    if term.is_empty() || term == "1" {
        return Ok(());
    }
    let (name, exp) = if let Some((n, e)) = term.split_once('^') {
        let parsed = e
            .parse::<i32>()
            .map_err(|_| format!(prpl_diag::error_text!(invalid_exponent), e))?;
        (n, parsed)
    } else {
        (term, 1)
    };
    if name.is_empty()
        || !name.chars().all(|c| c.is_ascii_alphabetic() || c == '_')
        || !is_known_unit_symbol(name)
    {
        return Err(format!(prpl_diag::error_text!(invalid_unit_name), name));
    }
    let next = factors.get(name).copied().unwrap_or(0) + sign * exp;
    if next == 0 {
        factors.remove(name);
    } else {
        factors.insert(name.to_owned(), next);
    }
    Ok(())
}

/// Known SI, time, angle, electrical, and information unit symbols (`T4.9`).
#[allow(clippy::too_many_lines)]
pub fn is_known_unit_symbol(name: &str) -> bool {
    matches!(
        name,
        "m" | "km"
            | "cm"
            | "mm"
            | "um"
            | "nm"
            | "mi"
            | "ft"
            | "in"
            | "s"
            | "ms"
            | "us"
            | "ns"
            | "min"
            | "h"
            | "hr"
            | "d"
            | "day"
            | "g"
            | "kg"
            | "mg"
            | "ug"
            | "lb"
            | "A"
            | "mA"
            | "uA"
            | "K"
            | "C"
            | "degC"
            | "mol"
            | "cd"
            | "rad"
            | "deg"
            | "sr"
            | "Hz"
            | "kHz"
            | "MHz"
            | "GHz"
            | "N"
            | "Pa"
            | "kPa"
            | "MPa"
            | "bar"
            | "J"
            | "kJ"
            | "MJ"
            | "Wh"
            | "kWh"
            | "W"
            | "mW"
            | "kW"
            | "MW"
            | "V"
            | "mV"
            | "kV"
            | "Ohm"
            | "F"
            | "uF"
            | "nF"
            | "pF"
            | "H"
            | "mH"
            | "uH"
            | "T"
            | "Wb"
            | "lm"
            | "lx"
            | "L"
            | "mL"
            | "B"
            | "KB"
            | "MB"
            | "GB"
            | "TB"
            | "KiB"
            | "MiB"
            | "GiB"
            | "bit"
            | "bps"
            | "px"
            | "pct"
            | "ppm"
    )
}

/// One static dimension of a PRPL fixed/symbolic array (`S-TYP-32`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeDim {
    /// Concrete compile-time size (e.g. `3`).
    Fixed(usize),
    /// Symbolic compile-time dimension variable (e.g. `N`).
    Named(String),
}

/// Multi-dimensional array shape (`float[3, N]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrayShape {
    /// Dimension sizes from outermost to innermost.
    pub dims: Vec<ShapeDim>,
}

impl ArrayShape {
    /// Compute `NumPy`-style right-aligned broadcasted shape (`S-TYP-33`).
    pub fn broadcast(&self, other: &Self) -> Result<Self, String> {
        let max_rank = self.dims.len().max(other.dims.len());
        let mut out = Vec::with_capacity(max_rank);
        for i in 0..max_rank {
            let a = self
                .dims
                .len()
                .checked_sub(max_rank - i)
                .map(|idx| &self.dims[idx]);
            let b = other
                .dims
                .len()
                .checked_sub(max_rank - i)
                .map(|idx| &other.dims[idx]);
            let dim = match (a, b) {
                (Some(d), None) | (None, Some(d)) => d.clone(),
                (Some(ShapeDim::Fixed(1)), Some(d)) | (Some(d), Some(ShapeDim::Fixed(1))) => {
                    d.clone()
                }
                (Some(x), Some(y)) if x == y => x.clone(),
                (Some(x), Some(y)) => {
                    return Err(format!(
                        prpl_diag::error_text!(incompatible_dimensions),
                        x, y
                    ));
                }
                (None, None) => unreachable!(),
            };
            out.push(dim);
        }
        Ok(Self { dims: out })
    }

    /// Compute 2D matrix multiplication output shape `[M, K] x [K, N] -> [M, N]` (`S-TYP-34`).
    pub fn matmul(&self, other: &Self) -> Result<Self, String> {
        if self.dims.len() != 2 || other.dims.len() != 2 {
            return Err(prpl_diag::error_text!(matmul_rank).to_owned());
        }
        if self.dims[1] != other.dims[0] {
            return Err(format!(
                prpl_diag::error_text!(matmul_dimensions),
                self.dims[1], other.dims[0]
            ));
        }
        Ok(Self {
            dims: vec![self.dims[0].clone(), other.dims[1].clone()],
        })
    }
}

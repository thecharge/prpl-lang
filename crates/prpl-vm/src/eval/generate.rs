//! Shared property input generation. Only type declarations and validation
//! predicates run here. Test bodies are executed by their selected engine.

use super::{Vm, VmConfig, validation_err};
use crate::builtins_rt::json_output;
use crate::value::Value;
use indexmap::IndexMap;
use prpl_syntax::ast::{Item, LimitBound, TypeExpr};

/// One deterministic generator per trial. Each site consumes its own draws.
pub struct PropertyInputs<'a>(Vm<'a>);

impl<'a> PropertyInputs<'a> {
    /// Register the declarations available to this trial, without running a program.
    #[must_use]
    pub fn new(cfg: &'a VmConfig, declarations: &[Item]) -> Self {
        let mut vm = Vm::new(cfg);
        for item in declarations {
            let item = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            if matches!(
                item,
                Item::FnDecl(_) | Item::TypeDecl(_) | Item::EnumDecl(_)
            ) {
                vm.register_item(item.clone(), Vec::new());
            }
        }
        Self(vm)
    }

    /// Reject a type for which no witness could be built instead of substituting zero.
    pub fn sample(&mut self, ty: Option<&TypeExpr>) -> Option<Value> {
        match ty {
            Some(ty) => self.0.sample(ty),
            None => Some(self.0.gen_any_int()),
        }
    }

    /// Encode this trial's ordered inputs for the compiled test process.
    #[must_use]
    pub fn encode(inputs: &[Value]) -> String {
        json_output::array(inputs)
    }
}

impl Vm<'_> {
    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn bounded_int(&mut self, lo: i64, hi: i64) -> Option<Value> {
        if lo > hi {
            return None;
        }
        if lo == hi {
            return Some(Value::Int(lo));
        }
        let span = u128::from(lo.abs_diff(hi)) + 1;
        let off = u64::try_from(u128::from(self.next_rand()) % span).ok()?;
        Some(Value::Int(lo.wrapping_add(off.cast_signed())))
    }

    fn bounded_text(&mut self, lo: i64, hi: i64) -> Option<Value> {
        let (lo, hi) = (usize::try_from(lo).ok()?, usize::try_from(hi).ok()?);
        let width = hi.checked_sub(lo)?.checked_add(1)?;
        let len = lo + usize::try_from(self.next_rand() % u64::try_from(width).ok()?).ok()?;
        if len > 65_536 {
            return None;
        }
        let mut text = String::with_capacity(len);
        for _ in 0..len {
            text.push(char::from(b'a' + u8::try_from(self.next_rand() % 26).ok()?));
        }
        Some(Value::Text(text))
    }

    fn bounded(
        &mut self,
        base: &TypeExpr,
        lo: Option<&LimitBound>,
        hi: Option<&LimitBound>,
    ) -> Option<Value> {
        let TypeExpr::Named { path, .. } = base else {
            return None;
        };
        let name = path.last()?.as_str();
        if matches!(name, "float" | "f64" | "f32") {
            let lower =
                float_bound(lo).unwrap_or_else(|| float_bound(hi).unwrap_or_default().min(-100.0));
            let upper = float_bound(hi).unwrap_or_else(|| lower.max(100.0));
            if lower > upper || !lower.is_finite() || !upper.is_finite() {
                return None;
            }
            let rate = f64::from(u32::try_from(self.next_rand() >> 32).ok()?) / f64::from(u32::MAX);
            return Some(Value::Float(
                (lower * (1.0 - rate) + upper * rate).clamp(lower, upper),
            ));
        }
        let number = |bound: Option<&LimitBound>| match bound {
            Some(LimitBound::Int(n)) => Some(*n),
            _ => None,
        };
        let (min, max) = (number(lo), number(hi));
        if name == "text" {
            let lo = min.unwrap_or(0);
            self.bounded_text(lo, max.unwrap_or(lo.max(16)))
        } else {
            let lower = min.unwrap_or_else(|| max.unwrap_or_default().min(-100));
            self.bounded_int(lower, max.unwrap_or_else(|| lower.max(100)))
        }
    }

    pub(super) fn gen_any_int(&mut self) -> Value {
        let r = self.next_rand() % 201;
        Value::Int(r.cast_signed() - 100)
    }

    pub(super) fn gen_any_for_type(&mut self, ty: &TypeExpr) -> Value {
        self.sample(ty)
            .unwrap_or_else(|| validation_err("", prpl_diag::testing::NO_SAMPLE))
    }

    fn sample(&mut self, ty: &TypeExpr) -> Option<Value> {
        // A contradictory predicate must terminate. Bound expansion as well
        // as rejection sampling, including for recursive record aliases.
        for _ in 0..256 {
            let mut remaining = 4096;
            let value = self.draw(ty, 0, &mut remaining)?;
            let valid = self.validate_as(value, ty, "");
            if !matches!(valid, Value::Err { .. }) {
                return Some(valid);
            }
        }
        None
    }

    fn draw(&mut self, ty: &TypeExpr, depth: usize, remaining: &mut usize) -> Option<Value> {
        *remaining = remaining.checked_sub(1)?;
        if depth > 32 {
            return None;
        }
        match ty {
            TypeExpr::Limits { base, lo, hi, .. } => self.bounded(base, lo.as_ref(), hi.as_ref()),
            TypeExpr::Named { path, .. } => self.draw_named(path.last()?, depth, remaining),
            TypeExpr::Check { base, .. } => self.draw(base, depth + 1, remaining),
            TypeExpr::Record(fields) => {
                let mut map = IndexMap::new();
                for f in fields {
                    map.insert(f.name.clone(), self.draw(&f.ty, depth + 1, remaining)?);
                }
                Some(Value::Record(map))
            }
            TypeExpr::Optional(inner) => self.draw_optional(inner, depth, remaining),
            TypeExpr::List(inner) => self.draw_list(inner, depth, remaining),
            TypeExpr::Union(parts) => self.draw_union(parts, depth, remaining),
            _ => None,
        }
    }

    fn draw_union(
        &mut self,
        parts: &[TypeExpr],
        depth: usize,
        remaining: &mut usize,
    ) -> Option<Value> {
        let choices = u64::try_from(parts.len()).ok()?;
        let index = usize::try_from(self.next_rand().checked_rem(choices)?).ok()?;
        self.draw(parts.get(index)?, depth + 1, remaining)
    }

    fn draw_list(
        &mut self,
        inner: &TypeExpr,
        depth: usize,
        remaining: &mut usize,
    ) -> Option<Value> {
        let n = if depth >= 16 { 0 } else { self.next_rand() % 4 };
        (0..n)
            .map(|_| self.draw(inner, depth + 1, remaining))
            .collect::<Option<_>>()
            .map(Value::List)
    }

    fn draw_optional(
        &mut self,
        inner: &TypeExpr,
        depth: usize,
        remaining: &mut usize,
    ) -> Option<Value> {
        if depth >= 16 || self.next_rand().is_multiple_of(4) {
            Some(Value::Null)
        } else {
            self.draw(inner, depth + 1, remaining)
        }
    }

    fn draw_named(&mut self, name: &str, depth: usize, remaining: &mut usize) -> Option<Value> {
        match name {
            "int" | "i64" | "i32" | "i16" | "i8" | "any" => Some(self.gen_any_int()),
            "u64" | "u32" | "u16" | "u8" | "usize" => self.bounded_int(0, 100),
            "float" | "f64" | "f32" => {
                let r = f64::from(u32::try_from(self.next_rand() % 1000).ok()?) / 10.0;
                Some(Value::Float(r))
            }
            "bool" => Some(Value::Bool(self.next_rand().is_multiple_of(2))),
            "text" => self.bounded_text(1, 8),
            "char" => self.bounded_text(1, 1),
            _ => {
                let ty = self.records.get(name)?.ty.clone();
                self.draw(&ty, depth + 1, remaining)
            }
        }
    }
}

fn float_bound(bound: Option<&LimitBound>) -> Option<f64> {
    match bound {
        Some(LimitBound::Float(n)) => Some(*n),
        Some(LimitBound::Int(n)) => n.to_string().parse().ok(),
        _ => None,
    }
}

//! Declare only representable `any()` values. Every model binding must decode
//! to an admissible source value, including fields and fixed-width integers.

use crate::lower_pir::{SmtCtx, SymVal};
use crate::smtlib::{SmtSort, SmtVarInfo};
use prpl_pir::lower::input::{Domain, Scalar};
use prpl_syntax::bitwise::IntFormat;
use std::fmt::Write as _;

pub(crate) fn width(bits: IntFormat) -> u32 {
    u32::try_from(bits.width.limit() + 1).expect("integer widths are 8, 16 or 32")
}

impl SmtCtx<'_> {
    pub(crate) fn declare_input(&mut self, display: &str, domain: &Domain) -> SymVal {
        match domain {
            Domain::Scalar(kind) => self.scalar_input(display, *kind),
            Domain::Limited(kind, lo, hi) => {
                let value = self.scalar_input(display, *kind);
                self.apply_endpoints(&value, [*lo, *hi]);
                value
            }
            Domain::Array(elem, len) => SymVal::Array(
                (0..*len)
                    .map(|i| self.declare_input(&format!("{display}[{i}]"), elem))
                    .collect(),
            ),
            Domain::Record(fields) => SymVal::Record(
                fields
                    .iter()
                    .map(|(field, part)| {
                        (
                            field.clone(),
                            self.declare_input(&format!("{display}.{field}"), part),
                        )
                    })
                    .collect(),
            ),
        }
    }

    fn apply_endpoints(&mut self, value: &SymVal, limits: [Option<prpl_pir::PirBound>; 2]) {
        let (term, sort) = match value {
            SymVal::Bv64 {
                term, signed: true, ..
            } => (term, SmtSort::Bv64 { signed: true }),
            SymVal::Float64(term) => (term, SmtSort::Float64),
            _ => {
                self.unsupported = Some(prpl_diag::error_text!(solver_expression));
                return;
            }
        };
        for (index, bound) in limits.into_iter().enumerate() {
            if let Some(b) = bound
                && let Some(predicate) = self.bound_condition(term, sort, b, index == 0)
            {
                self.assumptions.push(predicate);
            }
        }
    }

    fn scalar_input(&mut self, display: &str, kind: Scalar) -> SymVal {
        let (sort, narrow) = match kind {
            Scalar::Narrow(bits) => (SmtSort::Bv64 { signed: true }, Some(bits)),
            Scalar::Int => (SmtSort::Bv64 { signed: true }, None),
            Scalar::Unsigned => (SmtSort::Bv64 { signed: false }, None),
            Scalar::Float => (SmtSort::Float64, None),
            Scalar::Bool => (SmtSort::Bool, None),
        };
        // Input symbols cannot collide with each other, even when a user
        // variable has the same spelling as a previously flattened field.
        let name = format!("prpl.in.{}", self.vars.len());
        let term = if let Some(bits) = narrow {
            let w = width(bits);
            let mode = if bits.signed {
                "sign_extend"
            } else {
                "zero_extend"
            };
            let _ = writeln!(self.decls, "(declare-const {name} (_ BitVec {w}))");
            format!("((_ {mode} {}) {name})", 64 - w)
        } else {
            let _ = writeln!(self.decls, "(declare-const {name} {})", sort.smt2_name());
            name.clone()
        };
        self.vars.push(SmtVarInfo {
            smt_name: name,
            display_name: display.to_owned(),
            sort,
            narrow,
        });
        match sort {
            SmtSort::Bv64 { signed } => SymVal::Bv64 {
                term,
                signed,
                const_val: None,
            },
            SmtSort::Float64 => {
                self.uses_float = true;
                SymVal::Float64(term)
            }
            SmtSort::Bool => SymVal::Bool(term),
        }
    }
}

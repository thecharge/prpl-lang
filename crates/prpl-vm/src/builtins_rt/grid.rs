//! Shared row validation, allocation accounting and results for numerical grids.
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{code, native};
use prpl_stdlib::grid::{self, Grid};

pub(super) fn invalid(line: usize, msg: &'static str) -> Control {
    Control::Fault(VmFault::new(code::F009, line, msg))
}
pub(super) fn range(line: usize, msg: &'static str) -> Control {
    Control::Fault(VmFault::new(code::F002, line, msg))
}
fn rows(v: &V) -> Option<&[V]> {
    match v {
        V::List(l) => Some(l),
        V::InputList(l) => Some(l),
        _ => None,
    }
}

pub(super) struct Input<'a> {
    values: &'a [V],
    pub rows: usize,
    pub cols: usize,
}

impl<'a> Input<'a> {
    pub fn shape(v: &'a V, line: usize) -> Result<Self, Control> {
        let fail = || invalid(line, native::GRID_INPUT);
        let values = rows(v).ok_or_else(fail)?;
        let n = values.len();
        let m = values.first().and_then(rows).ok_or_else(fail)?.len();
        if !grid::allowed(n, m) {
            return Err(fail());
        }
        Ok(Self {
            values,
            rows: n,
            cols: m,
        })
    }

    pub fn read(&self, vm: &mut Vm<'_>, line: usize) -> Result<Grid, Control> {
        let fail = || invalid(line, native::GRID_INPUT);
        let count = self.rows * self.cols;
        vm.charge_alloc(8 * count as u64, line)?;
        let mut data = Vec::with_capacity(count);
        for value in self.values {
            let row = rows(value).ok_or_else(fail)?;
            if row.len() != self.cols {
                return Err(fail());
            }
            for item in row {
                let V::Float(number) = item else {
                    return Err(fail());
                };
                data.push(*number);
            }
        }
        Grid::new(self.rows, self.cols, data).ok_or_else(fail)
    }
}

pub(super) fn matrix<T: Copy>(values: &[T], cols: usize, convert: impl Fn(T) -> V) -> V {
    V::List(
        values
            .chunks_exact(cols)
            .map(|row| V::List(row.iter().copied().map(&convert).collect()))
            .collect(),
    )
}
pub(super) fn integer(n: usize) -> V {
    V::Int(i64::try_from(n).expect("bounded grid index"))
}
pub(super) fn result(first: (&str, V), second: (&str, V)) -> V {
    V::Record(
        [first, second]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

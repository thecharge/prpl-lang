//! Dense results from two checked views. Batch axes stay as zero-stride views.
use super::{Control, DType, Error, Layout, Value, View, arithmetic::expand, fault, int};
use prpl_stdlib::builtins::tree_sum_indexed;

struct Product {
    a: View,
    b: View,
    layout: Layout,
    rows: usize,
    cols: usize,
    inner: usize,
}

impl Product {
    fn plan(mut a: View, mut b: View, dot: bool) -> Result<Self, Error> {
        if a.layout.dtype() != b.layout.dtype() {
            return Err(Error::Range);
        }
        let kind = match a.layout.dtype() {
            DType::F32 | DType::F64 => DType::F64,
            _ => DType::I64,
        };
        let left = a.layout.shape();
        let right = b.layout.shape();
        if dot {
            if left.len() != 1 || left != right {
                return Err(Error::Shape);
            }
            return Ok(Self {
                inner: left[0],
                rows: 1,
                cols: 1,
                a,
                b,
                layout: Layout::from_shape(kind, &[])?,
            });
        }
        let &[ref x @ .., rows, inner] = left else {
            return Err(Error::Shape);
        };
        let &[ref y @ .., shared, cols] = right else {
            return Err(Error::Shape);
        };
        if inner != shared {
            return Err(Error::Shape);
        }
        let mut batch = x.to_vec();
        expand(&mut batch, y)?;
        let dims = |m, n| [batch.as_slice(), &[m, n]].concat();
        let layout = Layout::from_shape(kind, &dims(rows, cols))?;
        a.layout = a.layout.broadcast_to(&dims(rows, inner))?;
        b.layout = b.layout.broadcast_to(&dims(inner, cols))?;
        Ok(Self {
            a,
            b,
            layout,
            rows,
            cols,
            inner,
        })
    }

    fn cell(&self, k: usize) -> Result<Value, Error> {
        let row = k / self.cols;
        let batch = row / self.rows;
        let col = k % self.cols;
        let pair = |j| {
            (
                self.a.item(row * self.inner + j),
                self.b.item((batch * self.inner + j) * self.cols + col),
            )
        };
        if self.layout.dtype() == DType::I64 {
            let mut total = 0_i64;
            for j in 0..self.inner {
                let (x, y) = pair(j);
                let term = int(x)?.checked_mul(int(y)?).ok_or(Error::Arithmetic)?;
                total = total.checked_add(term).ok_or(Error::Arithmetic)?;
            }
            return Ok(Value::Int(total));
        }
        Ok(Value::Float(tree_sum_indexed(self.inner, |j| {
            let (Value::Float(x), Value::Float(y)) = pair(j) else {
                unreachable!("checked float inputs")
            };
            x * y
        })))
    }
}

pub(super) fn build(
    name: &str,
    args: &[Value],
    line: usize,
    mut charge: impl FnMut(usize) -> Result<(), Control>,
) -> Result<Value, Control> {
    let fail = |e| fault(e, line);
    let a = View::read(&args[0]).map_err(fail)?;
    let b = View::read(&args[1]).map_err(fail)?;
    let p = Product::plan(a, b, name == "dot").map_err(fail)?;
    charge(p.layout.count())?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(p.layout.count())
        .map_err(|_| fail(Error::Capacity))?;
    for k in 0..p.layout.count() {
        values.push(p.cell(k).map_err(fail)?);
    }
    Ok(View {
        data: values.into(),
        layout: p.layout,
    }
    .record(true))
}

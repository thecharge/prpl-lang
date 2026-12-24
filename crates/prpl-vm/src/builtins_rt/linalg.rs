//! Dense linear algebra on bounded private copies of lists.
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{code, native};
use prpl_stdlib::linalg::{self, Error, Matrix};

fn list(v: &V) -> Result<&[V], Error> {
    match v {
        V::List(values) => Ok(values),
        V::InputList(values) => Ok(values),
        _ => Err(Error::Input),
    }
}
fn number(v: &V) -> Result<f64, Error> {
    match v {
        V::Float(x) if x.is_finite() => Ok(*x),
        _ => Err(Error::Input),
    }
}
fn vector(items: &[V]) -> Result<Vec<f64>, Error> {
    items.iter().map(number).collect()
}
fn floats(values: impl IntoIterator<Item = f64>) -> V {
    V::List(values.into_iter().map(V::Float).collect())
}
fn rows(value: &Matrix) -> V {
    V::List(
        value
            .rows()
            .map(|row| floats(row.iter().copied()))
            .collect(),
    )
}

fn dimensions(input: &[V], op: &str, args: &[V]) -> Result<(usize, usize), Error> {
    let n = input.len();
    if op == "norm" {
        return if n <= 1 << 20 {
            Ok((n, 1))
        } else {
            Err(Error::Input)
        };
    }
    let m = list(input.first().ok_or(Error::Input)?)?.len();
    if !linalg::allowed(n, m) || (!matches!(op, "qr" | "svd" | "lstsq") && n != m) {
        return Err(Error::Input);
    }
    if matches!(op, "solve" | "lstsq") && list(&args[1])?.len() != n {
        return Err(Error::Input);
    }
    for row in input {
        if list(row)?.len() != m {
            return Err(Error::Input);
        }
    }
    Ok((n, m))
}

fn count(n: usize) -> V {
    V::Int(i64::try_from(n).expect("bounded linear algebra count"))
}

fn record<const N: usize>(pairs: [(&str, V); N]) -> V {
    V::Record(
        pairs
            .into_iter()
            .map(|(name, v)| (name.to_owned(), v))
            .collect(),
    )
}

fn compute(input: &[V], op: &str, args: &[V], n: usize, m: usize) -> Result<V, Error> {
    if op == "norm" {
        return linalg::norm(vector(input)?).map(V::Float);
    }
    let mut data = Vec::with_capacity(n * m);
    for row in input {
        for item in list(row)? {
            data.push(number(item)?);
        }
    }
    evaluate(Matrix::new(n, m, data)?, op, args)
}

fn evaluate(matrix: Matrix, op: &str, args: &[V]) -> Result<V, Error> {
    match op {
        "solve" => matrix.solve(vector(list(&args[1])?)?).map(floats),
        "det" => matrix.determinant().map(V::Float),
        "cholesky" => Ok(rows(&matrix.cholesky()?)),
        "qr" => {
            let (q, r) = matrix.qr()?;
            Ok(record([("q", rows(&q)), ("r", rows(&r))]))
        }
        _ => spectral(matrix, op, args),
    }
}

fn spectral(matrix: Matrix, op: &str, args: &[V]) -> Result<V, Error> {
    match op {
        "svd" => {
            let svd = matrix.svd()?;
            Ok(record([
                ("u", rows(&svd.u)),
                ("s", floats(svd.s)),
                ("vt", rows(&svd.vt)),
                ("rank", count(svd.rank)),
                ("sweeps", count(svd.sweeps)),
            ]))
        }
        "eigh" => {
            let eig = matrix.eigh()?;
            Ok(record([
                ("values", floats(eig.values)),
                ("vectors", rows(&eig.vectors)),
                ("sweeps", count(eig.sweeps)),
            ]))
        }
        "lstsq" => {
            let fit = matrix.lstsq(&vector(list(&args[1])?)?)?;
            Ok(record([
                ("solution", floats(fit.solution)),
                ("residual", V::Float(fit.residual)),
                ("rank", count(fit.rank)),
                ("sweeps", count(fit.sweeps)),
            ]))
        }
        _ => Err(Error::Input),
    }
}

fn workspace(n: usize, m: usize, op: &str) -> usize {
    let k = n.min(m);
    let extra = match op {
        "eigh" => 2 * n * n + 2 * n,
        "svd" => n * m + k * k + k * (n + m + 2),
        "lstsq" => 2 * n * m + k * k + k + n + 2 * m,
        "qr" => n + n.min(m) * (1 + 2 * n + m),
        "cholesky" => n * m,
        "solve" => 2 * n,
        _ => 0,
    };
    n * m + extra
}

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fault = |err| {
        let (code, msg) = match err {
            Error::Input => (code::F009, native::LINEAR_INPUT),
            Error::Positive => (code::F002, native::LINEAR_POSITIVE),
            Error::Singular => (code::F002, native::LINEAR_SINGULAR),
            Error::Symmetry => (code::F002, native::LINEAR_SYMMETRY),
            Error::Convergence => (code::F002, native::LINEAR_CONVERGENCE),
            Error::Range => (code::F002, native::LINEAR_RANGE),
        };
        Control::Fault(VmFault::new(code, line, msg))
    };
    if linalg::arity(op) != Some(args.len()) {
        return Err(fault(Error::Input));
    }
    let input = list(&args[0]).map_err(fault)?;
    let (n, m) = dimensions(input, op, args).map_err(fault)?;
    vm.charge_alloc(128 + 8 * workspace(n, m, op) as u64, line)?;
    compute(input, op, args, n, m).map_err(fault)
}

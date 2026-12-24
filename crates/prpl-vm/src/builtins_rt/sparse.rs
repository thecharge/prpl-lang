//! Validate all mutable CSR descriptors before executing a sparse kernel.
use super::{Control, Value as V, Vm, VmFault};
use prpl_diag::{code, native};
use prpl_stdlib::sparse::{self, Error, LIMIT, Matrix};

fn get<'a>(v: &'a V, name: &str) -> Result<&'a V, Error> {
    let V::Record(fields) = v else {
        return Err(Error::Input);
    };
    fields.get(name).ok_or(Error::Input)
}
fn items(v: &V) -> Result<&[V], Error> {
    match v {
        V::List(l) => Ok(l),
        V::InputList(l) => Ok(l),
        _ => Err(Error::Input),
    }
}
fn number(v: &V) -> Result<f64, Error> {
    match v {
        V::Float(x) if x.is_finite() => Ok(*x),
        _ => Err(Error::Input),
    }
}
fn index(v: &V) -> Result<usize, Error> {
    let V::Int(n) = v else {
        return Err(Error::Input);
    };
    usize::try_from(*n).map_err(|_| Error::Input)
}
fn integer(n: usize) -> V {
    V::Int(i64::try_from(n).expect("bounded sparse index"))
}
fn vector(v: &V) -> Result<Vec<f64>, Error> {
    items(v)?.iter().map(number).collect()
}
fn floats(data: Vec<f64>) -> V {
    V::List(data.into_iter().map(V::Float).collect())
}
fn ints(data: Vec<usize>) -> V {
    V::List(data.into_iter().map(integer).collect())
}
fn record<const N: usize>(fields: [(&str, V); N]) -> V {
    V::Record(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn fields<'a>(op: &str, args: &'a [V]) -> Result<[&'a V; 5], Error> {
    if op == "csr" {
        return Ok([&args[0], &args[1], &args[2], &args[3], &args[4]]);
    }
    let a = &args[0];
    Ok([
        get(a, "rows")?,
        get(a, "cols")?,
        get(a, "indptr")?,
        get(a, "indices")?,
        get(a, "data")?,
    ])
}

fn dimensions(n: usize, m: usize, count: usize) -> bool {
    (1..=LIMIT).contains(&n) && (1..=LIMIT).contains(&m) && count <= LIMIT
}

fn plan(op: &str, args: &[V]) -> Result<(usize, usize, usize), Error> {
    let [rows, cols, pointers, indices, data] = fields(op, args)?;
    let (n, m, count) = (index(rows)?, index(cols)?, items(data)?.len());
    if !dimensions(n, m, count) || items(indices)?.len() != count {
        return Err(Error::Input);
    }
    let expected = if op == "csr" { count } else { n + 1 };
    if items(pointers)?.len() != expected {
        return Err(Error::Input);
    }
    if op != "csr" && items(&args[1])?.len() != m {
        return Err(Error::Input);
    }
    Ok((n, m, count))
}

fn coordinates(n: usize, m: usize, args: &[V]) -> Result<V, Error> {
    let rows = items(&args[2])?;
    let cols = items(&args[3])?;
    let data = items(&args[4])?;
    let mut entries = Vec::with_capacity(rows.len());
    for i in 0..rows.len() {
        entries.push((index(&rows[i])?, index(&cols[i])?, number(&data[i])?));
    }
    let (pointers, indices, values) = Matrix::from_coordinates(n, m, entries)?.parts();
    Ok(record([
        ("rows", integer(n)),
        ("cols", integer(m)),
        ("indptr", ints(pointers)),
        ("indices", ints(indices)),
        ("data", floats(values)),
    ]))
}
fn matrix(n: usize, m: usize, a: &V) -> Result<Matrix, Error> {
    let indices = |name| {
        items(get(a, name)?)?
            .iter()
            .map(index)
            .collect::<Result<Vec<_>, _>>()
    };
    Matrix::from_parts(
        n,
        m,
        indices("indptr")?,
        indices("indices")?,
        vector(get(a, "data")?)?,
    )
}
fn compute(n: usize, m: usize, op: &str, args: &[V]) -> Result<V, Error> {
    if op == "csr" {
        return coordinates(n, m, args);
    }
    let a = matrix(n, m, &args[0])?;
    let b = vector(&args[1])?;
    if op == "matvec" {
        return a.matvec(&b).map(floats);
    }
    let limit = index(&args[3]).map_err(|_| Error::Control)?;
    let result = a.cg(&b, number(&args[2])?, limit)?;
    Ok(record([
        ("solution", floats(result.solution)),
        ("iterations", integer(result.iterations)),
        ("residual", V::Float(result.residual)),
    ]))
}
pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fault = |error| {
        let (code, message) = match error {
            Error::Input => (code::F009, native::SPARSE_INPUT),
            Error::Control => (code::F009, native::SPARSE_CONTROL),
            Error::Breakdown => (code::F002, native::SPARSE_BREAKDOWN),
            Error::Convergence => (code::F002, native::SPARSE_CONVERGENCE),
            Error::Range => (code::F002, native::SPARSE_RANGE),
        };
        Control::Fault(VmFault::new(code, line, message))
    };
    if sparse::arity(op) != Some(args.len()) {
        return Err(fault(Error::Input));
    }
    let (n, m, count) = plan(op, args).map_err(fault)?;
    let size = match op {
        "csr" => n + 1 + 8 * count,
        "cg" => 7 * n + 1 + 2 * count + m,
        _ => 2 * n + 1 + 2 * count + m,
    };
    vm.charge_alloc(128 + 8 * size as u64, line)?;
    compute(n, m, op, args).map_err(fault)
}

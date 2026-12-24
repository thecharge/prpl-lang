//! Hosted distance matrices and nearest neighbor queries.
use super::{Control, Value as V, Vm, grid};
use prpl_diag::native;
use prpl_stdlib::spatial::{self, Error};

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fail = |e| match e {
        Error::Range => grid::range(line, native::SPATIAL_RANGE),
        Error::Shape => grid::invalid(line, native::SPATIAL_SIZE),
    };
    let [a, b] = args else {
        return Err(fail(Error::Shape));
    };
    let left = grid::Input::shape(a, line)?;
    let right = grid::Input::shape(b, line)?;
    let (n, m) = (left.rows, right.rows);
    let tree = op == "kdtree";
    if !spatial::allowed(n, m, left.cols, right.cols, tree) {
        return Err(fail(Error::Shape));
    }
    let work = if tree { n + 2 * m } else { n * m };
    vm.charge_alloc(128 + 8 * work as u64, line)?;
    let points = left.read(vm, line)?;
    let queries = right.read(vm, line)?;
    if !tree {
        let out = spatial::cdist(&points, &queries).map_err(fail)?;
        return Ok(grid::matrix(&out, m, V::Float));
    }
    let (idx, dist) = spatial::kdtree(&points, &queries).map_err(fail)?;
    Ok(grid::result(
        (
            "indices",
            V::List(idx.into_iter().map(grid::integer).collect()),
        ),
        (
            "distances",
            V::List(dist.into_iter().map(V::Float).collect()),
        ),
    ))
}

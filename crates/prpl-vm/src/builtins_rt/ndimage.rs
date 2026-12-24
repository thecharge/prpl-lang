//! Hosted smoothing and component labeling.
use super::{Control, Value as V, Vm, grid};
use prpl_diag::native;
use prpl_stdlib::ndimage::{self, Error};

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fail = |e| match e {
        Error::Range => grid::range(line, native::IMAGE_RANGE),
        Error::Connectivity => grid::invalid(line, native::IMAGE_CONNECTIVITY),
        Error::Mode => grid::invalid(line, native::IMAGE_MODE),
    };
    let first = args
        .first()
        .ok_or_else(|| grid::invalid(line, native::GRID_INPUT))?;
    let input = grid::Input::shape(first, line)?;
    let kernel = if op == "label" { 0 } else { 513 };
    vm.charge_alloc(
        128 + 8 * (kernel + 2 * input.rows * input.cols) as u64,
        line,
    )?;
    let image = input.read(vm, line)?;
    if op == "label" {
        let [_, V::Int(k)] = args else {
            return Err(fail(Error::Connectivity));
        };
        let (labels, count) = ndimage::label(&image, *k).map_err(fail)?;
        return Ok(grid::result(
            ("labels", grid::matrix(&labels, input.cols, grid::integer)),
            ("count", grid::integer(count)),
        ));
    }
    let [_, V::Float(sigma), V::Text(mode) | V::JsonText(mode)] = args else {
        return Err(fail(Error::Mode));
    };
    let values = ndimage::gaussian_filter(&image, *sigma, mode).map_err(fail)?;
    Ok(grid::matrix(&values, input.cols, V::Float))
}

//! In-memory Parquet interchange. Storage permissions stay with the caller.
mod compact;
mod read;
mod write;
use super::{
    Checked, Column, Control, Frame, V, Vm, checked_frame, frame_error, list, names, number,
};
use prpl_diag::native::{FRAME_PARQUET as BAD, FRAME_PARQUET_LIMIT as LIMIT};

const MAX_BYTES: usize = 64 * 1024 * 1024;
fn capacity(rows: usize, width: usize) -> Checked<()> {
    if width == 0 {
        return Err(BAD);
    }
    if width > 65536 || rows > 4_194_304 / width {
        return Err(LIMIT);
    }
    Ok(())
}
fn input(v: &V) -> Checked<Vec<u8>> {
    let bytes = list(v)?;
    if bytes.len() > MAX_BYTES {
        return Err(LIMIT);
    }
    bytes
        .iter()
        .map(|b| u8::try_from(number(b)?).map_err(|_| BAD))
        .collect()
}

pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let fail = |err| frame_error(line, err);
    if op == "read_parquet" {
        let bytes = input(&args[0]).map_err(fail)?;
        let projection = names(&args[1]).map_err(fail)?;
        let file = read::File::open(&bytes, &projection).map_err(fail)?;
        vm.charge_alloc(file.bytes().map_err(fail)?, line)?;
        file.read().map_err(fail)
    } else {
        let table = checked_frame(&args[0]).map_err(fail)?;
        let bytes = write::write(&table).map_err(fail)?;
        let size = bytes
            .len()
            .checked_mul(size_of::<V>())
            .ok_or_else(|| fail(LIMIT))?;
        vm.charge_alloc(u64::try_from(size).map_err(|_| fail(LIMIT))?, line)?;
        Ok(V::List(
            bytes.into_iter().map(|v| V::Int(i64::from(v))).collect(),
        ))
    }
}

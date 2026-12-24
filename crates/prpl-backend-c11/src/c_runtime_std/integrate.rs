//! Write coefficients only when the program imports the integration library.
use prpl_stdlib::integrate::weights::{ERRORS, GAUSS, KRONROD, NODES, STAGES, TIMES};
use std::fmt::Write as _;

pub(super) fn emit(out: &mut String) {
    out.push_str("\n#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)\n");
    for (name, data) in [
        ("gauss", GAUSS.as_slice()),
        ("nodes", &NODES),
        ("kronrod", &KRONROD),
        ("stages", &STAGES),
        ("times", &TIMES),
        ("errors", &ERRORS),
    ] {
        write!(out, "static const double pv_integrate_{name}[]={{").unwrap();
        for value in data {
            write!(out, "{value:e},").unwrap();
        }
        out.push_str("};\n");
    }
    out.push_str(include_str!("../../c_src/std_integrate.c"));
    out.push_str("\n#endif\n");
}

//! C induction variables shared by the scalar, unboxed and tagged loops.

/// Evaluate both bounds once, in source order, before introducing the loop
/// binding. The last update of a closed range advances by zero, even on skip.
pub(crate) fn header(
    var: &str,
    start: &str,
    end: &str,
    inclusive: bool,
    qualifier: &str,
) -> String {
    let first = format!("prpl_first_{var}");
    let last = format!("prpl_last_{var}");
    let init = format!("{qualifier}int64_t {first} = {start}, {last} = {end}, {var} = {first}");
    if inclusive {
        let more = format!("prpl_more_{var}");
        format!(
            "for ({init}, {more} = {var} <= {last}; {more}; {more} = {var} < {last}, {var} += {more}) {{"
        )
    } else {
        format!("for ({init}; {var} < {last}; ++{var}) {{")
    }
}

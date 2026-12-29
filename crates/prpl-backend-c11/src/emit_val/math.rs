//! Resolve one math call while generating C. No method-name switch survives in the binary.
pub(super) fn scalar(method: &str, count: &str, args: &str, line: usize) -> String {
    let Some((op, single)) = prpl_stdlib::math::lookup(method) else {
        return format!("pv_std_math_ext(\"{method}\", {count}, {args})");
    };
    let cast = if single { "(float)" } else { "" };
    let operand = |i: usize| format!("{cast}pv_as_quantity({args}[{i}]).val");
    let value = match op.name {
        "frexp" => format!("pv_math_split({}, {single})", operand(0)),
        "round_even" => format!("pv_float(pv_math_even({}))", operand(0)),
        "gamma" if !single => format!("pv_float(pv_math_gamma({}))", operand(0)),
        _ => {
            let mut values: Vec<_> = (0..op.arity()).map(operand).collect();
            if op.name == "ldexp" {
                values[1] = format!("pv_math_exponent({args}[1].as.i)");
            }
            let symbol = op.symbols[usize::from(single)];
            format!("pv_float((double){symbol}({}))", values.join(", "))
        }
    };
    let scale = op.name == "ldexp";
    let angle = matches!(op.name, "cos" | "sin" | "tan");
    let arity = op.arity();
    format!("(pv_math_check({count},{args},{arity},{scale},{angle},{line}), {value})")
}

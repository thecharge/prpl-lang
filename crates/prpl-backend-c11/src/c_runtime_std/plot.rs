//! Embed the shared viewer only for programs that import plotting.
use std::fmt::Write;

pub(super) fn emit(out: &mut String) {
    let (head, middle, tail) = prpl_stdlib::plot::viewer();
    out.push_str("\n#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)\n");
    for (name, part) in [("head", head), ("middle", middle), ("tail", tail)] {
        let _ = writeln!(out, "static const char pv_view_{name}[] =");
        for line in part.split_inclusive('\n') {
            let _ = writeln!(out, "\"{}\"", crate::escape_c_str(line));
        }
        out.push_str(";\n");
    }
    out.push_str("static const struct { uint32_t code; uint8_t rows[7]; } pv_glyphs[] = {\n");
    for &(code, [a, b, c, d, e, f, g]) in prpl_stdlib::plot::GLYPHS {
        let _ = writeln!(out, "{{{code},{{{a},{b},{c},{d},{e},{f},{g}}}}},");
    }
    out.push_str("};\n");
    out.push_str("#endif\n");
    out.push_str(concat!(
        include_str!("../../c_src/std_plot.c"),
        "\n",
        include_str!("../../c_src/std_plot_raster.c"),
        "\n",
        include_str!("../../c_src/std_plot_svg.c"),
        "\n",
        include_str!("../../c_src/std_plot_marks.c"),
        "\n",
        include_str!("../../c_src/std_plot_view.c"),
        "\n",
        include_str!("../../c_src/std_plot_png.c"),
        "\n",
    ));
}

//! Public contracts for portable figures.
mod font;
mod png;
mod raster;
pub use font::GLYPHS;
pub use raster::Raster;

/// Shared standalone viewer, split before and after the drawing and its source data.
pub fn viewer() -> (&'static str, &'static str, &'static str) {
    let template = include_str!("plot/viewer.html");
    let (before, tail) = template
        .split_once("<!--chart-->")
        .expect("drawing placeholder");
    let (middle, after) = tail.split_once("<!--data-->").expect("layer placeholder");
    (before, middle, after)
}
macro_rules! members {
    ($(($name:ident, $arity:literal, $signature:literal, $help:literal)),* $(,)?) => {
        /// Entry points for the native emitter.
        pub const NAMES: &[&str] = &[$(stringify!($name)),*];
        pub(crate) const MEMBERS: &[crate::catalog::StdMemberSpec] = &[
            $(crate::catalog::std_m(stringify!($name), concat!("plot.", stringify!($name), $signature), $help)),*
        ];
        /// Exact operand count checked before execution.
        pub fn arity(method: &str) -> Option<usize> {
            match method {
                $(stringify!($name) => Some($arity),)*
                _ => None,
            }
        }
    };
}

members! {
    (figure,4, "(width: float, height: float, dpi: int, background: text): record", "Convert inches to pixels at the requested resolution. Supply a background such as #ffffff."),
    (subplots,3, "(scene: record, rows: int, columns: int): record", "Divide a blank canvas into panels in row order."),
    (axes,2, "(scene: record, index: int): record", "Select a panel by zero-based position. Subsequent marks use its viewport."),
    (axis,2, "(scene: record, mode: text): record", "Choose equal for square data units or auto for independent scales."),
    (xlim,3, "(scene: record, start: float, end: float): record", "Set the x domain. Reverse limits to flip it. A constant expands symmetrically."),
    (xticks,3, "(scene: record, positions: float[], labels: text[]): record", "Give one label for each x tick in display order."),
    (xlabel,2, "(scene: record, label: text): record", "Name the x axis and include its units."),
    (ylim,3, "(scene: record, start: float, end: float): record", "Set the y domain. Reverse limits to flip it. A constant expands symmetrically."),
    (yticks,3, "(scene: record, positions: float[], labels: text[]): record", "Give one label for each y tick in display order."),
    (ylabel,2, "(scene: record, label: text): record", "Name the y axis and include its units."),
    (title,2, "(scene: record, label: text): record", "Give the current panel a heading and accessible name."),
    (text,4, "(scene: record, x: float, y: float, label: text): record", "Center a note at a data coordinate."),
    (legend,1, "(scene: record): record", "List named series in drawing order."),
    (tight_layout,1, "(scene: record): record", "Reserve margins for adjacent panel labels."),
    (plot,5, "(scene: record, x: float[], y: float?[], name: text, color: text): record", "Connect samples in order. A null value breaks the line."),
    (scatter,5, "(scene: record, x: float[], y: float[], name: text, colors: text[]): record", "Color each point individually."),
    (bar,5, "(scene: record, x: float[], y: float[], name: text, color: text): record", "Draw bars from zero to signed heights."),
    (hist,5, "(scene: record, samples: float[], edges: float[], name: text, color: text): record", "Count samples between consecutive edges. Include the last endpoint."),
    (boxplot,4, "(scene: record, samples: float[], name: text, color: text): record", "Show linear quartiles and points beyond the 1.5 IQR fences."),
    (imshow,4, "(scene: record, grid: float[][], low: float, high: float): record", "Paint a rectangular grid from its top row down."),
    (contour,5, "(scene: record, grid: float[][], level: float, name: text, color: text): record", "Trace one level through a rectangular grid with linear edge interpolation."),
    (errorbar,6, "(scene: record, x: float[], y: float[], error: float[], name: text, color: text): record", "Draw symmetric vertical errors. Supply a nonnegative amount per point."),
    (fill_between,6, "(scene: record, x: float[], lower: float?[], upper: float?[], name: text, color: text): record", "Fill consecutive valid intervals. A missing bound starts a gap."),
    (scatter_matrix,3, "(scene: record, table: record, names: text[]): record", "Compare numeric columns in the requested order. Skip missing pairs."),
    (linear_scale,6, "(value: float, low: float, high: float, start: float, end: float, inverse: bool): float", "Map between data and screen coordinates linearly. Pass true to invert."),
    (log_scale,6, "(value: float, low: float, high: float, start: float, end: float, inverse: bool): float", "Map between data and screen coordinates using positive logarithmic domains. Pass true to invert."),
    (colorbar,1, "(scene: record): record", "Label the image color scale at both endpoints."),
    (save_svg,1, "(scene: record): text", "Return a standalone accessible vector drawing as text."),
    (save_png,1, "(scene: record): int[]", "Return a lossless RGBA image as PNG bytes."),
    (show,1, "(scene: record): text", "Prepare an interactive HTML viewer with a keyboard control and data table."),
}

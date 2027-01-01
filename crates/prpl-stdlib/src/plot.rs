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
pub use prpl_stdlib_meta::plot::*;

//! Use the same coordinates for visual marks and their accessible descriptions.
use super::{BAD, Figure, Layer, ResultOf, SCALE, V, domain, list, number, text};
use prpl_stdlib::plot::Raster;
use std::fmt::Write;
mod marks;

#[derive(Default)]
struct Surface {
    svg: String,
    raster: Option<Raster>,
}
impl Write for Surface {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.push_str(s);
        Ok(())
    }
    fn write_fmt(&mut self, args: std::fmt::Arguments<'_>) -> std::fmt::Result {
        if self.raster.is_none() {
            self.svg.write_fmt(args)?;
        }
        Ok(())
    }
}
impl Surface {
    fn push_str(&mut self, s: &str) {
        if self.raster.is_none() {
            self.svg.push_str(s);
        }
    }
    fn len(&self) -> usize {
        self.svg.len()
    }
    fn style(&mut self, panel: Option<&Panel>, ink: &str) {
        if let Some(r) = &mut self.raster {
            r.style(panel.map(|p| [p.left, p.top, p.w, p.h]), ink);
        }
    }
    fn dot(&mut self, x: f64, y: f64, radius: f64, ink: &str) {
        if let Some(r) = &mut self.raster {
            r.dot(x, y, radius, ink);
        }
    }
}

pub(super) use marks::check;

// Counts are bounded by the scene validator before layout.
fn units<T: TryInto<u32>>(n: T) -> f64 {
    n.try_into().map_or(f64::NAN, f64::from)
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn label(out: &mut Surface, kind: &str, x: f64, y: f64, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(r) = &mut out.raster {
        return r.label(x, y, s, kind == "ylabel");
    }
    let rotation = if kind == "ylabel" {
        format!(r#" transform="rotate(-90 {x:.3} {y:.3})""#)
    } else {
        String::new()
    };
    let _ = write!(
        out,
        r#"<text class="{kind}" x="{x:.3}" y="{y:.3}"{rotation}>{}</text>"#,
        escape(s)
    );
}
struct Panel<'a> {
    x: [f64; 2],
    y: [f64; 2],
    left: f64,
    top: f64,
    w: f64,
    h: f64,
    title: &'a str,
    xlabel: &'a str,
    ylabel: &'a str,
    legend: bool,
    xt: f64,
    yt: usize,
    equal: bool,
    tight: bool,
    ramp: f64,
}
impl<'a> Panel<'a> {
    fn read(figure: &Figure<'a>, panel: i64) -> ResultOf<Self> {
        let w = units(figure.width) / units(figure.columns);
        let h = units(figure.height) / units(figure.rows);
        let mut v = Self {
            x: [0., 1.],
            y: [0., 1.],
            left: units(panel % figure.columns) * w,
            top: units(panel / figure.columns) * h,
            w,
            h,
            title: "",
            xlabel: "",
            ylabel: "",
            legend: false,
            xt: 0.0,
            yt: 0,
            equal: false,
            tight: false,
            ramp: 0.0,
        };
        for layer in figure.layers.iter().filter(|l| l.panel == panel) {
            v.option(layer)?;
        }
        v.layout()?;
        Ok(v)
    }
    fn option(&mut self, l: &Layer<'a>) -> ResultOf<()> {
        let a = l.a;
        match l.op {
            "axis" => self.equal = text(&a[0])? == "equal",
            "xlim" => self.x = domain(a)?,
            "ylim" => self.y = domain(a)?,
            "title" => self.title = text(&a[0])?,
            "xlabel" => self.xlabel = text(&a[0])?,
            "ylabel" => self.ylabel = text(&a[0])?,
            _ => return self.decorations(l),
        }
        Ok(())
    }
    fn decorations(&mut self, l: &Layer) -> ResultOf<()> {
        let a = l.a;
        match l.op {
            "legend" => self.legend = true,
            "xticks" => self.xt = 20.0,
            "yticks" => {
                for item in list(&a[1])? {
                    self.yt = self.yt.max(text(item)?.chars().count());
                }
            }
            "tight_layout" => self.tight = true,
            "colorbar" => self.ramp = 56.0,
            _ => {}
        }
        Ok(())
    }
    fn layout(&mut self) -> ResultOf<()> {
        let pad = if self.tight { 12.0 } else { 0.0 };
        let left = pad
            + if self.ylabel.is_empty() { 0.0 } else { 20.0 }
            + if self.yt == 0 {
                0.0
            } else {
                units(self.yt) * 8.0 + 10.0
            };
        let top = pad + if self.title.is_empty() { 0.0 } else { 22.0 };
        self.left += left;
        self.top += top;
        self.w -= left + pad + self.ramp;
        self.h -= top + pad + if self.xlabel.is_empty() { 0.0 } else { 20.0 } + self.xt;
        if self.equal {
            let dx = (self.x[1] - self.x[0]).abs();
            let dy = (self.y[1] - self.y[0]).abs();
            let scale = (self.w / dx).min(self.h / dy);
            self.left += (self.w - scale * dx) * 0.5;
            self.top += (self.h - scale * dy) * 0.5;
            self.w = scale * dx;
            self.h = scale * dy;
        }
        if !(self.w >= 1.0 && self.h >= 1.0) {
            return Err(BAD);
        }
        Ok(())
    }
    fn map(&self, x: f64, y: f64) -> ResultOf<(f64, f64)> {
        let u = self.left + (x - self.x[0]) / (self.x[1] - self.x[0]) * self.w;
        let v = self.top + self.h - (y - self.y[0]) / (self.y[1] - self.y[0]) * self.h;
        if u.abs() > 1e10 || v.abs() > 1e10 || !u.is_finite() || !v.is_finite() {
            return Err(SCALE);
        }
        Ok((u, v))
    }
    fn labels(&self, out: &mut Surface) {
        let cx = self.left + self.w * 0.5;
        label(out, "title", cx, self.top - 11., self.title);
        label(
            out,
            "xlabel",
            cx,
            self.top + self.h + self.xt + 10.0,
            self.xlabel,
        );
        label(
            out,
            "ylabel",
            self.left
                - if self.yt > 0 {
                    units(self.yt) * 8. + 20.
                } else {
                    10.
                },
            self.top + self.h * 0.5,
            self.ylabel,
        );
    }
    fn ticks(&self, out: &mut Surface, l: &Layer) -> ResultOf<()> {
        out.style(None, "#dbe3eb");
        for (v, s) in list(&l.a[0])?.iter().zip(list(&l.a[1])?) {
            let t = number(v)?;
            let (x, y) = if l.op == "xticks" {
                (self.map(t, self.y[0])?.0, self.top + self.h + 10.)
            } else {
                (
                    self.left - 5. - units(self.yt) * 4.0,
                    self.map(self.x[0], t)?.1,
                )
            };
            out.push_str(r##"<g aria-hidden="true" stroke="#dbe3eb">"##);
            if l.op == "xticks" {
                segment(out, x, self.top, x, self.top + self.h);
            } else {
                segment(out, self.left, y, self.left + self.w, y);
            }
            out.push_str("</g>");
            label(out, l.op, x, y, text(s)?);
            if out.len() > 67_108_864 {
                return Err(BAD);
            }
        }
        Ok(())
    }
    fn series(&self, out: &mut Surface, layer: &Layer, index: usize) -> ResultOf<()> {
        let args = layer.a;
        let name = text(&args[args.len() - 2])?;
        let scatter = layer.op == "scatter";
        let ink = if scatter {
            text(&list(&args[3])?[0])?
        } else {
            text(&args[args.len() - 1])?
        };
        let _ = write!(
            out,
            r#"<g class="{}" aria-label="{}" stroke="{ink}" stroke-width="2" fill="none">"#,
            layer.op,
            escape(name)
        );
        out.style(Some(self), ink);
        self.samples(out, layer, ink)?;
        out.style(None, ink);
        out.push_str("</g>");
        self.key(out, index, ink, name);
        Ok(())
    }
    fn samples(&self, out: &mut Surface, layer: &Layer, ink: &str) -> ResultOf<()> {
        let args = layer.a;
        let scatter = layer.op == "scatter";
        let mut prev = None;
        for (index_in_series, (x, y)) in list(&args[0])?.iter().zip(list(&args[1])?).enumerate() {
            if matches!(y, V::Null) {
                prev = None;
                continue;
            }
            let (x, y) = (number(x)?, number(y)?);
            let (cx, cy) = self.map(x, y)?;
            let paint = if scatter {
                text(&list(&args[3])?[index_in_series])?
            } else {
                ink
            };
            self.mark(out, layer, (x, y), (cx, cy), prev, index_in_series)?;
            out.dot(cx, cy, 3., paint);
            let _ = write!(
                out,
                r#"<circle cx="{cx:.3}" cy="{cy:.3}" r="3" fill="{paint}" stroke="none" data-x="{x:.16e}" data-y="{y:.16e}"/>"#
            );
            prev = Some((cx, cy));
            if out.len() > 67_108_864 {
                return Err(BAD);
            }
        }
        Ok(())
    }
    fn mark(
        &self,
        out: &mut Surface,
        layer: &Layer,
        (x, y): (f64, f64),
        (cx, cy): (f64, f64),
        prev: Option<(f64, f64)>,
        index_in_series: usize,
    ) -> ResultOf<()> {
        let args = layer.a;
        match layer.op {
            "bar" => {
                let ink = text(&args[3])?;
                let zero = self.map(x, 0.)?.1;
                let width = self.w / (self.x[1] - self.x[0]).abs() * 0.8;
                if width > 1e10 {
                    return Err(SCALE);
                }
                if let Some(r) = &mut out.raster {
                    r.rect(
                        cx - width * 0.5,
                        zero.min(cy),
                        width,
                        (zero - cy).abs(),
                        ink,
                    );
                }
                let _ = write!(
                    out,
                    r#"<rect x="{:.3}" y="{:.3}" width="{width:.3}" height="{:.3}" fill="{ink}"/>"#,
                    cx - width * 0.5,
                    zero.min(cy),
                    (zero - cy).abs()
                );
            }
            "errorbar" => {
                let error = number(&list(&args[2])?[index_in_series])?;
                segment(
                    out,
                    cx,
                    self.map(x, y - error)?.1,
                    cx,
                    self.map(x, y + error)?.1,
                );
            }
            "plot" => {
                if let Some((px, py)) = prev {
                    segment(out, px, py, cx, cy);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn key(&self, out: &mut Surface, index: usize, ink: &str, name: &str) {
        if self.legend {
            let x = self.left + 14.;
            let y = self.top + 12. + units(index) * 18.;
            out.dot(x, y, 4., ink);
            let _ = write!(
                out,
                r#"<circle class="key" cx="{x:.3}" cy="{y:.3}" r="4" fill="{ink}"/>"#
            );
            label(
                out,
                "legend",
                x + 10. + units(name.chars().count()) * 4.,
                y,
                name,
            );
        }
    }
    fn decorations_at(&self, out: &mut Surface, figure: &Figure, panel: i64) -> ResultOf<()> {
        self.labels(out);
        for ticks in figure
            .layers
            .iter()
            .filter(|l| l.panel == panel && matches!(l.op, "xticks" | "yticks"))
        {
            self.ticks(out, ticks)?;
        }
        Ok(())
    }
    fn draw(&self, out: &mut Surface, figure: &Figure, panel: i64) -> ResultOf<()> {
        let (x, y, w, h) = (self.left, self.top, self.w, self.h);
        let _ = write!(
            out,
            r#"<g role="group" data-panel="{panel}" aria-label="{} {} {}"><clipPath id="view{panel}"><rect x="{x:.3}" y="{y:.3}" width="{w:.3}" height="{h:.3}"/></clipPath>"#,
            escape(self.title),
            escape(self.xlabel),
            escape(self.ylabel)
        );
        self.decorations_at(out, figure, panel)?;
        let mut index = 0;
        for layer in figure.layers.iter().filter(|layer| layer.panel == panel) {
            match layer.op {
                "text" => {
                    let (anchor_x, anchor_y) =
                        self.map(number(&layer.a[0])?, number(&layer.a[1])?)?;
                    label(out, "note", anchor_x, anchor_y, text(&layer.a[2])?);
                }
                "plot" | "bar" | "errorbar" | "scatter" => {
                    let _ = write!(out, r#"<g clip-path="url(#view{panel})">"#);
                    self.series(out, layer, index)?;
                    out.push_str("</g>");
                    index += 1;
                }
                "hist" | "boxplot" | "fill_between" | "imshow" | "contour" => {
                    self.extra(out, layer, index)?;
                    index += 1;
                }
                "colorbar" => self.colorbar(out, figure, panel)?,
                _ => {}
            }
        }
        out.push_str("</g>");
        Ok(())
    }
}
fn segment(out: &mut Surface, x: f64, y: f64, u: f64, v: f64) {
    if let Some(r) = &mut out.raster {
        return r.line(x, y, u, v);
    }
    let _ = write!(
        out,
        r#"<line x1="{x:.3}" y1="{y:.3}" x2="{u:.3}" y2="{v:.3}"/>"#
    );
}
pub(super) fn draw(f: &Figure) -> ResultOf<String> {
    let (w, h) = (f.width, f.height);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img" font-family="sans-serif" font-size="12" text-anchor="middle" dominant-baseline="central" fill="#16293a"><rect width="{w}" height="{h}" fill="{}"/>"##,
        f.bg
    );
    let mut out = Surface { svg, raster: None };
    paint(&mut out, f)?;
    out.push_str("</svg>");
    Ok(out.svg)
}
pub(super) fn png(f: &Figure) -> ResultOf<Vec<u8>> {
    let raster = Raster::new(f.width, f.height, f.bg).ok_or(BAD)?;
    let mut out = Surface {
        svg: String::new(),
        raster: Some(raster),
    };
    paint(&mut out, f)?;
    out.raster.and_then(Raster::png).ok_or(BAD)
}
fn paint(out: &mut Surface, f: &Figure) -> ResultOf<()> {
    for p in 0..f.rows * f.columns {
        Panel::read(f, p)?.draw(out, f, p)?;
        if out.len() > 67_108_864 {
            return Err(BAD);
        }
    }
    Ok(())
}

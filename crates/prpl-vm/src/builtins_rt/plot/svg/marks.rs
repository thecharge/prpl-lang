//! Statistical marks share the frame quartile policy and the panel transform.
use super::super::{DATA, color, series};
use super::{
    BAD, Figure, Layer, Panel, ResultOf, SCALE, Surface, V, escape, label, list, number, segment,
    text, units,
};
use crate::builtins_rt::frame::quartile;
use std::fmt::Write;

fn samples(v: &V) -> ResultOf<Vec<f64>> {
    list(v)?.iter().map(number).collect()
}
fn image(a: &[V], contour: bool) -> ResultOf<usize> {
    let rows = list(&a[0])?;
    let width = list(rows.first().ok_or(DATA)?)?.len();
    let min = if contour { 2 } else { 1 };
    if rows.len() < min || width < min || rows.len() > 1_048_576 / width {
        return Err(DATA);
    }
    for row in rows {
        series(row, width, false)?;
    }
    let level = number(&a[1])?;
    if !contour {
        let span = number(&a[2])? - level;
        if span <= 0.0 || !span.is_finite() {
            return Err(DATA);
        }
    }
    Ok(width * rows.len())
}
pub(in crate::builtins_rt::plot) fn check(op: &str, a: &[V]) -> ResultOf<usize> {
    if op == "imshow" {
        return image(a, false);
    }
    text(&a[a.len() - 2])?;
    color(&a[a.len() - 1])?;
    if op == "contour" {
        return image(a, true);
    }
    let n = list(&a[0])?.len();
    series(&a[0], n, false)?;
    match op {
        "hist" => edges(&a[1]).map(|e| e.len() + n),
        "fill_between" => {
            series(&a[1], n, true)?;
            series(&a[2], n, true)?;
            Ok(n)
        }
        "boxplot" => Ok(n),
        _ => Err(BAD),
    }
}
fn edges(v: &V) -> ResultOf<Vec<f64>> {
    if !(2..=1_048_576).contains(&list(v)?.len()) {
        return Err(DATA);
    }
    let bins = samples(v)?;
    if bins.windows(2).any(|p| p[0] >= p[1]) {
        return Err(DATA);
    }
    Ok(bins)
}
fn rect(out: &mut Surface, x: f64, y: f64, w: f64, h: f64, fill: &str) {
    if let Some(r) = &mut out.raster {
        return r.rect(x, y, w, h, fill);
    }
    let _ = write!(
        out,
        r#"<rect x="{x:.3}" y="{y:.3}" width="{w:.3}" height="{h:.3}" fill="{fill}"/>"#
    );
}
impl Panel<'_> {
    pub(super) fn extra(&self, out: &mut Surface, l: &Layer, index: usize) -> ResultOf<()> {
        let a = l.a;
        let (name, ink) = if l.op == "imshow" {
            ("image", "none")
        } else {
            (text(&a[a.len() - 2])?, color(&a[a.len() - 1])?)
        };
        let _ = write!(
            out,
            r#"<g clip-path="url(#view{})" class="{}" aria-label="{}" fill="none" stroke="{ink}">"#,
            l.panel,
            l.op,
            escape(name)
        );
        out.style(Some(self), ink);
        match l.op {
            "hist" => self.hist(out, a, ink)?,
            "boxplot" => self.box_plot(out, &a[0], ink)?,
            "fill_between" => self.bands(out, a, ink)?,
            "imshow" => self.image(out, a)?,
            "contour" => self.contour(out, a)?,
            _ => return Err(BAD),
        }
        out.push_str("</g>");
        out.style(None, ink);
        if l.op != "imshow" {
            self.key(out, index, ink, name);
        }
        Ok(())
    }
    fn hist(&self, out: &mut Surface, a: &[V], ink: &str) -> ResultOf<()> {
        let bins = edges(&a[1])?;
        let mut counts = vec![0usize; bins.len() - 1];
        for x in samples(&a[0])? {
            if x >= bins[0] && x <= bins[counts.len()] {
                let i = bins.partition_point(|edge| *edge <= x).min(counts.len()) - 1;
                counts[i] += 1;
            }
        }
        for (pair, n) in bins.windows(2).zip(counts) {
            let (left, base) = self.map(pair[0], 0.)?;
            let (right, top) = self.map(pair[1], units(n))?;
            let _ = write!(out, r#"<g data-count="{n}">"#);
            rect(
                out,
                left.min(right),
                top.min(base),
                (right - left).abs(),
                (top - base).abs(),
                ink,
            );
            out.push_str("</g>");
        }
        Ok(())
    }
    fn box_plot(&self, out: &mut Surface, input: &V, ink: &str) -> ResultOf<()> {
        let mut data = samples(input)?;
        data.sort_unstable_by(f64::total_cmp);
        let q1 = quartile(&data, 1);
        let q3 = quartile(&data, 3);
        let margin = 1.5 * (q3 - q1);
        let lo = data.partition_point(|v| *v < q1 - margin);
        let hi = data.partition_point(|v| *v <= q3 + margin);
        if hi <= lo {
            return Err(SCALE);
        }
        let center = self.left + self.w * 0.5;
        let radius = self.w * 0.15;
        let y = |v| self.map(self.x[0], v).map(|p| p.1);
        let (bottom, top) = (y(data[lo])?, y(data[hi - 1])?);
        segment(out, center, bottom, center, top);
        for at in [bottom, top, y(quartile(&data, 2))?] {
            segment(out, center - radius, at, center + radius, at);
        }
        rect(
            out,
            center - radius,
            y(q1)?.min(y(q3)?),
            2. * radius,
            (y(q1)? - y(q3)?).abs(),
            "none",
        );
        for x in data[..lo].iter().chain(&data[hi..]) {
            out.dot(center, y(*x)?, 2., ink);
            let _ = write!(
                out,
                r#"<circle cx="{center:.3}" cy="{:.3}" r="2" fill="{ink}" data-y="{x:.16e}"/>"#,
                y(*x)?
            );
        }
        Ok(())
    }
    fn bands(&self, out: &mut Surface, a: &[V], ink: &str) -> ResultOf<()> {
        let xs = samples(&a[0])?;
        let lo = list(&a[1])?;
        let hi = list(&a[2])?;
        let mut first = 0;
        for i in 0..=xs.len() {
            if i < xs.len() && !matches!(lo[i], V::Null) && !matches!(hi[i], V::Null) {
                continue;
            }
            if i > first + 1 {
                self.band_segment(out, &xs[first..i], &lo[first..i], &hi[first..i], ink)?;
            }
            first = i + 1;
        }
        Ok(())
    }
    fn band_segment(
        &self,
        out: &mut Surface,
        xs: &[f64],
        lo: &[V],
        hi: &[V],
        ink: &str,
    ) -> ResultOf<()> {
        if let Some(r) = &mut out.raster {
            let point = |j: usize| -> ResultOf<[f64; 3]> {
                let (x, y) = self.map(xs[j], number(&lo[j])?)?;
                Ok([x, y, self.map(xs[j], number(&hi[j])?)?.1])
            };
            let mut last = point(0)?;
            for j in 1..xs.len() {
                let current = point(j)?;
                r.band(last, current, ink);
                last = current;
            }
        } else {
            let _ = write!(out, r#"<polygon fill="{ink}" points=""#);
            self.boundary(out, xs, lo, 0..xs.len())?;
            self.boundary(out, xs, hi, (0..xs.len()).rev())?;
            out.push_str("\"/>");
        }
        Ok(())
    }
    fn boundary(
        &self,
        out: &mut Surface,
        xs: &[f64],
        ys: &[V],
        indices: impl Iterator<Item = usize>,
    ) -> ResultOf<()> {
        for i in indices {
            let (x, y) = self.map(xs[i], number(&ys[i])?)?;
            let _ = write!(out, "{x:.3},{y:.3} ");
        }
        Ok(())
    }
    fn image(&self, out: &mut Surface, a: &[V]) -> ResultOf<()> {
        let (low, high) = (number(&a[1])?, number(&a[2])?);
        let rows = list(&a[0])?;
        let h = self.h / units(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let values = samples(row)?;
            let w = self.w / units(values.len());
            for (j, value) in values.iter().enumerate() {
                let fill = ramp((*value - low) / (high - low));
                rect(
                    out,
                    self.left + units(j) * w,
                    self.top + units(i) * h,
                    w,
                    h,
                    &fill,
                );
            }
            if out.len() > 67_108_864 {
                return Err(BAD);
            }
        }
        Ok(())
    }
    pub(super) fn colorbar(&self, out: &mut Surface, f: &Figure, panel: i64) -> ResultOf<()> {
        let l = f
            .layers
            .iter()
            .rev()
            .find(|l| l.panel == panel && l.op == "imshow")
            .ok_or(DATA)?;
        let left = self.left + self.w + 4.;
        out.push_str(r#"<g class="colorbar">"#);
        for i in 0..32 {
            rect(
                out,
                left,
                self.top + units(i) * self.h / 32.,
                8.,
                self.h / 32.,
                &ramp(1. - units(i) / 31.),
            );
        }
        for (v, y) in [(&l.a[2], self.top + 7.), (&l.a[1], self.top + self.h - 7.)] {
            label(out, "limit", left + 29., y, &format!("{:.3}", number(v)?));
        }
        out.push_str("</g>");
        Ok(())
    }
    fn contour(&self, out: &mut Surface, a: &[V]) -> ResultOf<()> {
        let rows = list(&a[0])?;
        let level = number(&a[1])?;
        let h = self.h / units(rows.len() - 1);
        let mut upper = samples(&rows[0])?;
        let w = self.w / units(upper.len() - 1);
        for (i, row) in rows[1..].iter().enumerate() {
            let lower = samples(row)?;
            for j in 0..upper.len() - 1 {
                let values = [upper[j], upper[j + 1], lower[j + 1], lower[j]];
                let origin = (self.left + units(j) * w, self.top + units(i) * h);
                cell(out, values, level, origin, (w, h));
            }
            upper = lower;
            if out.len() > 67_108_864 {
                return Err(BAD);
            }
        }
        Ok(())
    }
}
fn ramp(t: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped and rounded to one byte"
    )]
    let red = (255. * t.clamp(0., 1.)).round() as u8;
    format!("#{red:02x}00{:02x}", 255 - red)
}
fn cell(
    out: &mut Surface,
    values: [f64; 4],
    level: f64,
    (left, top): (f64, f64),
    (width, height): (f64, f64),
) {
    let scale = values.iter().map(|x| x.abs()).fold(level.abs(), f64::max);
    if scale == 0.0 {
        return;
    }
    let delta = values.map(|v| v / scale - level / scale);
    let mut cross = [(0., 0.); 4];
    let mut count = 0;
    for edge in 0..4 {
        let other = (edge + 1) % 4;
        if (values[edge] < level) == (values[other] < level) {
            continue;
        }
        let t = delta[edge] / (delta[edge] - delta[other]);
        cross[count] = match edge {
            0 => (left + t * width, top),
            1 => (left + width, top + t * height),
            2 => (left + (1. - t) * width, top + height),
            _ => (left, top + (1. - t) * height),
        };
        count += 1;
    }
    if count == 4 && delta[0] * delta[2] < delta[1] * delta[3] {
        cross.rotate_left(1);
    }
    for pair in cross[..count].chunks_exact(2) {
        segment(out, pair[0].0, pair[0].1, pair[1].0, pair[1].1);
    }
}

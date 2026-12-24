//! Deterministic pixel coverage for the portable renderer.
use super::{font::GLYPHS, png};
pub(super) type Rgb = [u8; 4];

fn paint(s: &str) -> Rgb {
    let n = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or_default();
    let [_, red, green, blue] = n.to_be_bytes();
    [red, green, blue, 255]
}
fn pixel(x: f64) -> i32 {
    // Geometry is clipped before iteration. The cast saturates off-screen coordinates.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "choose the pixel containing the position"
    )]
    let i = x.floor() as i32;
    i
}
fn boundary(x: f64) -> i32 {
    pixel(x + 0.5)
}
/// Bounded RGBA canvas. All coordinates arrive in output pixels.
pub struct Raster {
    width: i32,
    height: i32,
    pixels: Vec<Rgb>,
    clip: [i32; 4],
    stroke: Rgb,
    budget: i64,
}
impl Raster {
    /// Initialize an opaque background for at most four megapixels.
    pub fn new(width: i64, height: i64, bg: &str) -> Option<Self> {
        if !(1..=4096).contains(&width)
            || !(1..=4096).contains(&height)
            || width * height > 4_194_304
        {
            return None;
        }
        let n = usize::try_from(width * height).ok()?;
        let (width, height) = (i32::try_from(width).ok()?, i32::try_from(height).ok()?);
        Some(Self {
            width,
            height,
            pixels: vec![paint(bg); n],
            clip: [0, 0, width, height],
            stroke: [0; 4],
            budget: 67_108_864,
        })
    }
    /// Restrict subsequent primitives to a viewport and select their stroke.
    pub fn style(&mut self, window: Option<[f64; 4]>, ink: &str) {
        self.stroke = paint(ink);
        self.clip = window.map_or([0, 0, self.width, self.height], |[x, y, w, h]| {
            [
                boundary(x).clamp(0, self.width),
                boundary(y).clamp(0, self.height),
                boundary(x + w).clamp(0, self.width),
                boundary(y + h).clamp(0, self.height),
            ]
        });
    }
    fn spend(&mut self, n: i64) -> bool {
        self.budget = self.budget.saturating_sub(n);
        self.budget >= 0
    }
    fn put(&mut self, x: i32, y: i32, ink: Rgb) {
        let [left, top, right, bottom] = self.clip;
        if x >= left
            && x < right
            && y >= top
            && y < bottom
            && let Ok(i) = usize::try_from(y * self.width + x)
        {
            self.pixels[i] = ink;
        }
    }
    /// Sample along the dominant axis after clipping it to the viewport.
    pub fn line(&mut self, x: f64, y: f64, u: f64, v: f64) {
        let vertical = (v - y).abs() > (u - x).abs();
        let [left, top, right, bottom] = self.clip;
        let (mut start, mut end, mut low, mut high, lo, hi) = if vertical {
            (y, v, x, u, top, bottom)
        } else {
            (x, u, y, v, left, right)
        };
        if start > end {
            std::mem::swap(&mut start, &mut end);
            std::mem::swap(&mut low, &mut high);
        }
        let first = lo.max(pixel(start));
        let last = hi.min(pixel(end).saturating_add(1));
        if first >= last || !self.spend(i64::from(last - first)) {
            return;
        }
        for pos in first..last {
            let at = sample(start, end, pos, low, high);
            if vertical {
                self.put(at, pos, self.stroke);
            } else {
                self.put(pos, at, self.stroke);
            }
        }
    }
    /// Draw a filled rectangle or an outline in the current stroke.
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: &str) {
        if color == "none" {
            self.line(x, y, x + w, y);
            self.line(x, y + h, x + w, y + h);
            self.line(x, y, x, y + h);
            self.line(x + w, y, x + w, y + h);
            return;
        }
        let [left, top, right, bottom] = self.clip;
        let (x0, x1) = (boundary(x).max(left), boundary(x + w).min(right));
        let (y0, y1) = (boundary(y).max(top), boundary(y + h).min(bottom));
        if x1 <= x0 || y1 <= y0 || !self.spend(i64::from(x1 - x0) * i64::from(y1 - y0)) {
            return;
        }
        let ink = paint(color);
        for row in y0..y1 {
            for col in x0..x1 {
                self.put(col, row, ink);
            }
        }
    }
    /// Fill the disk centered on the sample coordinate.
    pub fn dot(&mut self, x: f64, y: f64, radius: f64, color: &str) {
        let ink = paint(color);
        let [left, top, right, bottom] = self.clip;
        if !self.spend(100) {
            return;
        }
        for row in pixel(y - radius).max(top)..boundary(y + radius).min(bottom) {
            for col in pixel(x - radius).max(left)..boundary(x + radius).min(right) {
                let dx = f64::from(col) + 0.5 - x;
                let dy = f64::from(row) + 0.5 - y;
                if dx * dx + dy * dy <= radius * radius {
                    self.put(col, row, ink);
                }
            }
        }
    }
    /// Fill one trapezoid between adjacent valid readings.
    pub fn band(&mut self, mut first: [f64; 3], mut last: [f64; 3], color: &str) {
        if first[0] > last[0] {
            std::mem::swap(&mut first, &mut last);
        }
        let [left, top, right, bottom] = self.clip;
        let (start, end) = (boundary(first[0]).max(left), boundary(last[0]).min(right));
        let ink = paint(color);
        for col in start..end {
            let lo = sample(first[0], last[0], col, first[1], last[1]);
            let hi = sample(first[0], last[0], col, first[2], last[2]);
            let (a, b) = (top.max(lo.min(hi)), bottom.min(lo.max(hi)));
            if !self.spend(1 + (i64::from(b) - i64::from(a)).max(0)) {
                return;
            }
            for row in a..b {
                self.put(col, row, ink);
            }
        }
    }
    /// Position a five by seven label around its center, optionally rotated.
    pub fn label(&mut self, x: f64, y: f64, label: &str, vertical: bool) {
        let count = i32::try_from(label.chars().count()).unwrap_or_default();
        if !self.spend(i64::from(count) * 35) {
            return;
        }
        let (cx, cy) = (pixel(x).clamp(-10000, 10000), pixel(y).clamp(-10000, 10000));
        let mut offset = -3 * count;
        for ch in label.chars() {
            let index = GLYPHS
                .binary_search_by_key(&u32::from(ch), |g| g.0)
                .unwrap_or(GLYPHS.len() - 1);
            for (dy, bits) in (-3..=3).zip(GLYPHS[index].1) {
                for dx in 0..5 {
                    if bits & (16 >> dx) == 0 {
                        continue;
                    }
                    let (u, v) = if vertical {
                        (cx + dy, cy - offset - dx)
                    } else {
                        (cx + offset + dx, cy + dy)
                    };
                    self.put(u, v, [22, 41, 58, 255]);
                }
            }
            offset += 6;
        }
    }
    /// Encode the completed surface unless the work or output bounds were exceeded.
    pub fn png(self) -> Option<Vec<u8>> {
        if self.budget < 0 {
            return None;
        }
        png::encode(
            u32::try_from(self.width).ok()?,
            u32::try_from(self.height).ok()?,
            &self.pixels,
        )
    }
}
fn sample(start: f64, end: f64, pos: i32, low: f64, high: f64) -> i32 {
    if end <= start {
        return pixel(low);
    }
    let t = ((f64::from(pos) + 0.5 - start) / (end - start)).clamp(0., 1.);
    pixel(low + (high - low) * t)
}

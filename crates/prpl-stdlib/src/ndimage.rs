//! Separable Gaussian filters and connected components on rectangular images.
use crate::catalog::{StdMemberSpec, std_m};
use crate::grid::{Grid, WORK};

/// Public image operations.
pub const NAMES: &[&str] = &["gaussian_filter", "label"];
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "gaussian_filter",
        "ndimage.gaussian_filter(image: float[][], sigma: float, mode: text): float[][]",
        "Smooth rows and columns. Use reflect, mirror, nearest, wrap or constant zero edges. Sigma ranges from 0 to 64.",
    ),
    std_m(
        "label",
        "ndimage.label(image: float[][], connectivity: int): record",
        "Group nonzero pixels by four or eight neighbors. Read labels and count. Background pixels have label zero.",
    ),
];

/// Image operation diagnostics.
#[derive(Debug)]
pub enum Error {
    /// Invalid kernel or boundary.
    Mode,
    /// Invalid neighborhood.
    Connectivity,
    /// Nonfinite arithmetic.
    Range,
}

#[derive(Clone, Copy)]
enum Edge {
    Reflect,
    Mirror,
    Nearest,
    Wrap,
    Constant,
}

impl Edge {
    fn parse(name: &str) -> Result<Self, Error> {
        match name {
            "reflect" => Ok(Self::Reflect),
            "mirror" => Ok(Self::Mirror),
            "nearest" => Ok(Self::Nearest),
            "wrap" => Ok(Self::Wrap),
            "constant" => Ok(Self::Constant),
            _ => Err(Error::Mode),
        }
    }

    fn index(self, i: i64, len: usize) -> Option<usize> {
        let n = i64::try_from(len).ok()?;
        let mapped = match self {
            Self::Constant => {
                if (0..n).contains(&i) {
                    i
                } else {
                    return None;
                }
            }
            Self::Nearest => i.clamp(0, n - 1),
            Self::Wrap => i.rem_euclid(n),
            Self::Reflect => {
                let k = i.rem_euclid(2 * n);
                k.min(2 * n - 1 - k)
            }
            Self::Mirror if n == 1 => 0,
            Self::Mirror => {
                let k = i.rem_euclid(2 * n - 2);
                k.min(2 * n - 2 - k)
            }
        };
        usize::try_from(mapped).ok()
    }
}

fn kernel(sigma: f64, size: usize) -> Result<Vec<f64>, Error> {
    if !(0.0..=64.0).contains(&sigma) {
        return Err(Error::Mode);
    }
    let mut radius = 0;
    while f64::from(radius + 1) <= 4.0 * sigma + 0.5 {
        radius += 1;
    }
    if radius == 0 {
        return Ok(vec![1.0]);
    }
    let mut weights = Vec::new();
    for i in -radius..=radius {
        let t = f64::from(i) / sigma;
        weights.push(libm::exp(-0.5 * t * t));
    }
    if size > WORK / 2 / weights.len() {
        return Err(Error::Mode);
    }
    let total: f64 = weights.iter().sum();
    for w in &mut weights {
        *w /= total;
    }
    Ok(weights)
}

fn pass(
    src: &[f64],
    dst: &mut [f64],
    len: usize,
    stride: usize,
    weights: &[f64],
    edge: Edge,
) -> Result<(), Error> {
    let radius = i64::try_from(weights.len() / 2).expect("bounded radius");
    for (index, out) in dst.iter_mut().enumerate() {
        let pos = (index / stride) % len;
        let base = index - pos * stride;
        let start = i64::try_from(pos).expect("bounded pixel index") - radius;
        let mut value = 0.0;
        for (i, w) in (start..).zip(weights) {
            if let Some(k) = edge.index(i, len) {
                value += src[base + k * stride] * w;
            }
        }
        if !value.is_finite() {
            return Err(Error::Range);
        }
        *out = value;
    }
    Ok(())
}

/// Use one intermediate image for the vertical pass.
pub fn gaussian_filter(image: &Grid, sigma: f64, mode: &str) -> Result<Vec<f64>, Error> {
    let edge = Edge::parse(mode)?;
    let weights = kernel(sigma, image.data.len())?;
    if weights.len() == 1 {
        return Ok(image.data.clone());
    }
    let mut temp = vec![0.0; image.data.len()];
    let mut out = vec![0.0; image.data.len()];
    pass(
        &image.data,
        &mut temp,
        image.rows,
        image.cols,
        &weights,
        edge,
    )?;
    pass(&temp, &mut out, image.cols, 1, &weights, edge)?;
    Ok(out)
}

fn visit(image: &Grid, labels: &mut [usize], queue: &mut Vec<usize>, p: usize, diagonal: bool) {
    let (row, col) = (p / image.cols, p % image.cols);
    for y in row.saturating_sub(1)..=(row + 1).min(image.rows - 1) {
        for x in col.saturating_sub(1)..=(col + 1).min(image.cols - 1) {
            if !diagonal && y != row && x != col {
                continue;
            }
            let i = y * image.cols + x;
            if labels[i] == 0 && image.data[i] != 0.0 {
                labels[i] = labels[p];
                queue.push(i);
            }
        }
    }
}

/// Number the components by the first nonzero cell in row order.
pub fn label(image: &Grid, connectivity: i64) -> Result<(Vec<usize>, usize), Error> {
    if !matches!(connectivity, 4 | 8) {
        return Err(Error::Connectivity);
    }
    let mut labels = vec![0; image.data.len()];
    let mut queue = Vec::with_capacity(image.data.len());
    let mut count = 0;
    for (i, &sample) in image.data.iter().enumerate() {
        if sample == 0.0 || labels[i] != 0 {
            continue;
        }
        count += 1;
        labels[i] = count;
        queue.clear();
        queue.push(i);
        let mut head = 0;
        while head < queue.len() {
            let p = queue[head];
            visit(image, &mut labels, &mut queue, p, connectivity == 8);
            head += 1;
        }
    }
    Ok((labels, count))
}

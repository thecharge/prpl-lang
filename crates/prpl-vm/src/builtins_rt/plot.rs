//! Persistent plot layers. Revalidate structural values before drawing or indexing.
mod matrix;
mod svg;

use super::{Control, Value as V, Vm, grid};
use prpl_diag::native::{PLOT_DATA as DATA, PLOT_SCALE as SCALE, PLOT_SCENE as BAD};
use prpl_stdlib::plot::arity;
type ResultOf<T> = Result<T, &'static str>;

fn field<'a>(v: &'a V, key: &str) -> ResultOf<&'a V> {
    let V::Record(fields) = v else {
        return Err(BAD);
    };
    fields.get(key).ok_or(BAD)
}
fn record<const N: usize>(items: [(&str, V); N]) -> V {
    V::Record(items.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}
fn integer(v: &V, low: i64, high: i64) -> ResultOf<i64> {
    match v {
        V::Int(n) if (low..=high).contains(n) => Ok(*n),
        _ => Err(BAD),
    }
}
fn number(v: &V) -> ResultOf<f64> {
    match v {
        V::Float(x) if x.is_finite() => Ok(*x),
        V::Int(n) => Ok(prpl_stdlib::array::exact_float(*n).map_err(|_| DATA)?),
        _ => Err(DATA),
    }
}
fn text(v: &V) -> ResultOf<&str> {
    match v {
        V::Text(s) | V::JsonText(s) if s.len() <= 1024 && !s.chars().any(char::is_control) => Ok(s),
        _ => Err(DATA),
    }
}
fn color(v: &V) -> ResultOf<&str> {
    let s = text(v)?;
    if s.len() != 7 || !s.starts_with('#') || !s[1..].bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(DATA);
    }
    Ok(s)
}
fn list(v: &V) -> ResultOf<&[V]> {
    match v {
        V::List(l) => Ok(l),
        V::InputList(l) => Ok(l),
        _ => Err(DATA),
    }
}
fn scale_input(log: bool, inv: bool, a: &[V]) -> ResultOf<(f64, f64, f64, f64, f64)> {
    let value = number(&a[0])?;
    let (mut low, mut high) = (number(&a[1])?, number(&a[2])?);
    let (start, end) = (number(&a[3])?, number(&a[4])?);
    if log {
        if low <= 0.0 || high <= 0.0 || (!inv && value <= 0.0) {
            return Err(SCALE);
        }
        low = low.log10();
        high = high.log10();
    }
    let valid = |delta: f64| delta != 0.0 && delta.is_finite();
    if !valid(high - low) || !valid(end - start) {
        return Err(SCALE);
    }
    Ok((value, low, high, start, end))
}
fn scale(log: bool, a: &[V]) -> ResultOf<V> {
    let V::Bool(inv) = a[5] else {
        return Err(SCALE);
    };
    let (value, low, high, start, end) = scale_input(log, inv, a)?;
    let result = if inv {
        let x = low + (value - start) / (end - start) * (high - low);
        if log { 10f64.powf(x) } else { x }
    } else {
        let x = if log { value.log10() } else { value };
        start + (x - low) / (high - low) * (end - start)
    };
    if !result.is_finite() || (inv && log && result == 0.0) {
        return Err(SCALE);
    }
    Ok(V::Float(result))
}
fn dimension(v: &V, dpi: f64) -> ResultOf<i64> {
    let pixels = (number(v)? * dpi).round();
    if !(1.0..=4096.0).contains(&pixels) {
        return Err(BAD);
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "rounded integer in 1..=4096"
    )]
    let dimension = pixels as i64;
    Ok(dimension)
}
fn domain(a: &[V]) -> ResultOf<[f64; 2]> {
    let (mut lo, mut hi) = (number(&a[0])?, number(&a[1])?);
    if hi - lo == 0.0 {
        let d = (lo.abs() * 0.05).max(1.0);
        lo -= d;
        hi += d;
    }
    if !(hi - lo).is_finite() {
        return Err(SCALE);
    }
    Ok([lo, hi])
}
fn series(v: &V, n: usize, optional: bool) -> ResultOf<()> {
    let values = list(v)?;
    if values.len() != n || n == 0 || n > 1_048_576 {
        return Err(DATA);
    }
    for x in values {
        if !(optional && matches!(x, V::Null)) {
            number(x)?;
        }
    }
    Ok(())
}
fn points(op: &str, a: &[V]) -> ResultOf<usize> {
    let n = list(&a[0])?.len();
    series(&a[0], n, false)?;
    series(&a[1], n, op == "plot")?;
    text(&a[a.len() - 2])?;
    if op == "scatter" {
        let colors = list(&a[3])?;
        if colors.len() != n {
            return Err(DATA);
        }
        for value in colors {
            color(value)?;
        }
    } else {
        color(&a[a.len() - 1])?;
    }
    if op == "errorbar" {
        errors(a, n)?;
    }
    Ok(n)
}
fn errors(a: &[V], n: usize) -> ResultOf<()> {
    series(&a[2], n, false)?;
    for (v, e) in list(&a[1])?.iter().zip(list(&a[2])?) {
        if number(e)? < 0.0 || !(number(v)?.abs() + number(e)?).is_finite() {
            return Err(DATA);
        }
    }
    Ok(())
}
fn validate(op: &str, a: &[V]) -> ResultOf<usize> {
    if arity(op) != Some(a.len() + 1) {
        return Err(BAD);
    }
    match op {
        "xlim" | "ylim" => {
            domain(a)?;
        }
        "axis" if matches!(text(&a[0])?, "auto" | "equal") => {}
        "title" | "xlabel" | "ylabel" => {
            text(&a[0])?;
        }
        "text" => {
            number(&a[0])?;
            number(&a[1])?;
            text(&a[2])?;
        }
        _ => return validate_series(op, a),
    }
    Ok(1)
}
fn validate_series(op: &str, a: &[V]) -> ResultOf<usize> {
    match op {
        "xticks" | "yticks" => {
            let labels = list(&a[1])?;
            series(&a[0], labels.len(), false)?;
            for item in labels {
                text(item)?;
            }
            return Ok(labels.len());
        }
        "plot" | "bar" | "errorbar" | "scatter" => return points(op, a),
        "legend" | "tight_layout" | "colorbar" => {}
        "hist" | "boxplot" | "fill_between" | "imshow" | "contour" => return svg::check(op, a),
        _ => return Err(BAD),
    }
    Ok(1)
}
struct Layer<'a> {
    panel: i64,
    op: &'a str,
    a: &'a [V],
}
struct Figure<'a> {
    width: i64,
    height: i64,
    rows: i64,
    columns: i64,
    panel: i64,
    bg: &'a str,
    layers: Vec<Layer<'a>>,
    count: usize,
}
impl<'a> Figure<'a> {
    fn blank(a: &'a [V]) -> ResultOf<Self> {
        let dpi = f64::from(u32::try_from(integer(&a[2], 1, 65_536)?).map_err(|_| BAD)?);
        Ok(Self {
            width: dimension(&a[0], dpi)?,
            height: dimension(&a[1], dpi)?,
            bg: color(&a[3])?,
            rows: 1,
            columns: 1,
            panel: 0,
            layers: Vec::new(),
            count: 0,
        })
    }
    fn read(value: &'a V) -> ResultOf<Self> {
        let at = |key, limit| integer(field(value, key)?, 1, limit);
        let rows = at("rows", 64)?;
        let columns = at("columns", 64 / rows)?;
        let mut f = Self {
            width: at("width", 4096)?,
            height: at("height", 4096)?,
            bg: color(field(value, "background")?)?,
            rows,
            columns,
            panel: integer(field(value, "panel")?, 0, rows * columns - 1)?,
            layers: Vec::new(),
            count: 0,
        };
        for item in list(field(value, "layers")?)? {
            f.restore(item)?;
        }
        Ok(f)
    }
    fn restore(&mut self, item: &'a V) -> ResultOf<()> {
        let panel = integer(field(item, "panel")?, 0, self.rows * self.columns - 1)?;
        self.add(
            panel,
            text(field(item, "kind")?)?,
            list(field(item, "args")?)?,
        )
    }
    fn add(&mut self, panel: i64, op: &'a str, a: &'a [V]) -> ResultOf<()> {
        self.count += validate(op, a)?;
        if self.count > 1_048_576 || self.layers.len() >= 1024 {
            return Err(BAD);
        }
        self.layers.push(Layer { panel, op, a });
        Ok(())
    }
    fn result(self) -> V {
        let layers = self
            .layers
            .iter()
            .map(|l| layer(l.panel, l.op, l.a.to_vec()))
            .collect();
        self.finish(layers)
    }
    fn finish(&self, layers: Vec<V>) -> V {
        record([
            ("width", V::Int(self.width)),
            ("height", V::Int(self.height)),
            ("rows", V::Int(self.rows)),
            ("columns", V::Int(self.columns)),
            ("panel", V::Int(self.panel)),
            ("background", V::Text(self.bg.into())),
            ("layers", V::List(layers)),
        ])
    }
}
fn layer(panel: i64, op: &str, args: Vec<V>) -> V {
    record([
        ("panel", V::Int(panel)),
        ("kind", V::Text(op.into())),
        ("args", V::List(args)),
    ])
}
fn show(f: &Figure) -> ResultOf<V> {
    let (head, middle, tail) = prpl_stdlib::plot::viewer();
    let drawing = svg::draw(f)?;
    let mut rows = Vec::new();
    for l in &f.layers {
        let args =
            l.a.iter()
                .map(super::pure_calls::vm_val_to_raw_json)
                .collect::<Vec<_>>();
        rows.push(serde_json::json!({"panel":l.panel,"kind":l.op,"args":args}));
    }
    let data = serde_json::Value::Array(rows)
        .to_string()
        .replace('<', "\\u003c");
    if data.len() + drawing.len() > 67_108_864 {
        return Err(BAD);
    }
    Ok(V::Text(format!("{head}{drawing}{middle}{data}{tail}")))
}
fn run(op: &str, a: &[V]) -> ResultOf<V> {
    if arity(op) != Some(a.len()) {
        return Err(BAD);
    }
    match op {
        "linear_scale" | "log_scale" => return scale(op == "log_scale", a),
        "figure" => return Figure::blank(a).map(Figure::result),
        _ => {}
    }
    let mut f = Figure::read(&a[0])?;
    match op {
        "subplots" => {
            if !f.layers.is_empty() {
                return Err(BAD);
            }
            f.rows = integer(&a[1], 1, 64)?;
            f.columns = integer(&a[2], 1, 64 / f.rows)?;
            f.panel = 0;
        }
        "axes" => f.panel = integer(&a[1], 0, f.rows * f.columns - 1)?,
        "save_svg" => return svg::draw(&f).map(V::Text),
        "show" => return show(&f),
        "scatter_matrix" => return matrix::draw(f, &a[1], &a[2]),
        _ => f.add(f.panel, op, &a[1..])?,
    }
    Ok(f.result())
}
pub(super) fn call(vm: &mut Vm<'_>, op: &str, args: &[V], line: usize) -> Result<V, Control> {
    let bytes = args
        .iter()
        .map(crate::value::size_deep_value)
        .fold(256u64, u64::saturating_add);
    vm.charge_alloc(bytes, line)?;
    if let ("save_png", [scene]) = (op, args) {
        let fault = |message| grid::invalid(line, message);
        let f = Figure::read(scene).map_err(fault)?;
        let area = u64::try_from(f.width * f.height).map_err(|_| fault(BAD))?;
        if area > 4_194_304 {
            return Err(fault(BAD));
        }
        vm.charge_alloc(4 * area, line)?;
        let encoded = svg::png(&f).map_err(fault)?;
        vm.charge_alloc((encoded.len() * size_of::<V>()) as u64, line)?;
        return Ok(V::List(
            encoded.into_iter().map(|b| V::Int(i64::from(b))).collect(),
        ));
    }
    let value = run(op, args).map_err(|msg| grid::invalid(line, msg))?;
    if let V::Text(s) | V::JsonText(s) = &value {
        vm.charge_alloc(s.len() as u64, line)?;
    }
    Ok(value)
}

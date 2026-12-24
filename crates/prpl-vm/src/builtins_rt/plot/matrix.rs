//! Compose a scatter matrix from ordinary axis and scatter layers.
use super::{BAD, DATA, Figure, ResultOf, V, domain, layer, text};
use crate::builtins_rt::frame::numeric_columns;

struct Variable<'a> {
    label: &'a str,
    limits: [f64; 2],
    values: Vec<Option<f64>>,
}

impl<'a> Variable<'a> {
    fn new((label, values): (&'a str, Vec<Option<f64>>)) -> ResultOf<Self> {
        text(&V::Text(label.to_owned()))?;
        let low = values
            .iter()
            .flatten()
            .copied()
            .reduce(f64::min)
            .ok_or(DATA)?;
        let high = values
            .iter()
            .flatten()
            .copied()
            .reduce(f64::max)
            .ok_or(DATA)?;
        let limits = domain(&[V::Float(low), V::Float(high)])?;
        Ok(Self {
            label,
            limits,
            values,
        })
    }
    fn axis(&self, panel: i64, horizontal: bool, out: &mut Vec<V>) {
        let (lim, name) = if horizontal {
            ("xlim", "xlabel")
        } else {
            ("ylim", "ylabel")
        };
        out.push(layer(panel, lim, self.limits.map(V::Float).to_vec()));
        out.push(layer(panel, name, vec![V::Text(self.label.to_owned())]));
    }
}
fn pair(panel: i64, x: &Variable, y: &Variable, out: &mut Vec<V>) -> ResultOf<()> {
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for (a, b) in x.values.iter().zip(&y.values) {
        if let (Some(a), Some(b)) = (a, b) {
            xs.push(V::Float(*a));
            ys.push(V::Float(*b));
        }
    }
    if xs.is_empty() {
        return Err(DATA);
    }
    let colors = vec![V::Text("#1857be".into()); xs.len()];
    x.axis(panel, true, out);
    y.axis(panel, false, out);
    out.push(layer(panel, "tight_layout", Vec::new()));
    out.push(layer(
        panel,
        "scatter",
        vec![
            V::List(xs),
            V::List(ys),
            V::Text(y.label.to_owned()),
            V::List(colors),
        ],
    ));
    Ok(())
}
pub(super) fn draw(mut f: Figure, table: &V, names: &V) -> ResultOf<V> {
    if !f.layers.is_empty() {
        return Err(BAD);
    }
    let cols = numeric_columns(table, names)
        .map_err(|_| DATA)?
        .into_iter()
        .map(Variable::new)
        .collect::<ResultOf<Vec<_>>>()?;
    let width = i64::try_from(cols.len()).map_err(|_| BAD)?;
    f.rows = width;
    f.columns = width;
    f.panel = 0;
    let mut out = Vec::new();
    let mut panel = 0;
    for y in &cols {
        for x in &cols {
            pair(panel, x, y, &mut out)?;
            panel += 1;
        }
    }
    Ok(f.finish(out))
}

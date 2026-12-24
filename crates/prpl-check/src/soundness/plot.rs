//! Types of portable scenes and coordinate transforms.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

fn vector(t: Ty) -> Ty {
    Ty::List(Box::new(t))
}
fn int() -> Ty {
    Ty::Int(None, None)
}
fn record<const N: usize>(fields: [(&str, Ty); N]) -> Ty {
    Ty::Record {
        name: None,
        nominal: false,
        fields: fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    }
}

fn float() -> Ty {
    Ty::Float(crate::units::UnitDim::default())
}
fn scene() -> Ty {
    let layer = record([
        ("panel", int()),
        ("kind", Ty::Text),
        ("args", vector(Ty::Unknown)),
    ]);
    record([
        ("width", int()),
        ("height", int()),
        ("background", Ty::Text),
        ("rows", int()),
        ("columns", int()),
        ("panel", int()),
        ("layers", vector(layer)),
    ])
}

fn signature(method: &str) -> (Vec<Ty>, Ty) {
    match method {
        "figure" => (vec![float(), float(), int(), Ty::Text], scene()),
        "subplots" => (vec![scene(), int(), int()], scene()),
        "axes" => (vec![scene(), int()], scene()),
        "axis" | "xlabel" | "ylabel" | "title" => (vec![scene(), Ty::Text], scene()),
        "xlim" | "ylim" => (vec![scene(), float(), float()], scene()),
        "xticks" | "yticks" => (vec![scene(), vector(float()), vector(Ty::Text)], scene()),
        "text" => (vec![scene(), float(), float(), Ty::Text], scene()),
        "legend" | "tight_layout" | "colorbar" => (vec![scene()], scene()),
        _ => mark_signature(method),
    }
}
fn mark_signature(method: &str) -> (Vec<Ty>, Ty) {
    match method {
        "plot" => (
            vec![
                scene(),
                vector(float()),
                vector(Ty::Optional(Box::new(float()))),
                Ty::Text,
                Ty::Text,
            ],
            scene(),
        ),
        "scatter" => (
            vec![
                scene(),
                vector(float()),
                vector(float()),
                Ty::Text,
                vector(Ty::Text),
            ],
            scene(),
        ),
        "bar" | "hist" => (
            vec![
                scene(),
                vector(float()),
                vector(float()),
                Ty::Text,
                Ty::Text,
            ],
            scene(),
        ),
        "boxplot" => (vec![scene(), vector(float()), Ty::Text, Ty::Text], scene()),
        "imshow" => (
            vec![scene(), vector(vector(float())), float(), float()],
            scene(),
        ),
        "contour" => (
            vec![
                scene(),
                vector(vector(float())),
                float(),
                Ty::Text,
                Ty::Text,
            ],
            scene(),
        ),
        "errorbar" => (
            vec![
                scene(),
                vector(float()),
                vector(float()),
                vector(float()),
                Ty::Text,
                Ty::Text,
            ],
            scene(),
        ),
        "fill_between" => (
            vec![
                scene(),
                vector(float()),
                vector(Ty::Optional(Box::new(float()))),
                vector(Ty::Optional(Box::new(float()))),
                Ty::Text,
                Ty::Text,
            ],
            scene(),
        ),
        "scatter_matrix" => (
            vec![scene(), super::frame::table(), vector(Ty::Text)],
            scene(),
        ),
        "linear_scale" | "log_scale" => (
            vec![float(), float(), float(), float(), float(), Ty::Bool],
            float(),
        ),
        "save_svg" | "show" => (vec![scene()], Ty::Text),
        "save_png" => (vec![scene()], vector(int())),
        _ => (vec![], Ty::Unknown),
    }
}
impl SoundnessCtx<'_> {
    pub(super) fn infer_plot(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("plot.{field}");
        if prpl_stdlib::plot::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let (expected, result) = signature(field);
        for (arg, ty) in args.iter().zip(expected) {
            self.check_argument_type(&call, line, arg, &ty, false);
        }

        result
    }
}

//! Type the public array record without erasing the logical element type.
use super::{SoundTy, SoundnessCtx, describe_sound_ty};
use prpl_diag::expressions;

fn vector(ty: SoundTy) -> SoundTy {
    SoundTy::List(Box::new(ty))
}

fn element(ty: &SoundTy) -> Option<SoundTy> {
    let item = match ty {
        SoundTy::Array(elem, shape) if shape.dims.len() <= 2 => elem.as_ref(),
        SoundTy::List(elem) => match elem.as_ref() {
            SoundTy::List(inner) => inner,
            other => other,
        },
        SoundTy::Unknown => return Some(SoundTy::Unknown),
        _ => return None,
    };
    match item {
        SoundTy::Int(..) => Some(SoundTy::Int(None, None)),
        SoundTy::Float(unit) if unit.is_dimensionless() => Some(item.clone()),
        SoundTy::Unknown => Some(SoundTy::Unknown),
        _ => None,
    }
}

fn data_type(ty: &SoundTy) -> Option<SoundTy> {
    match ty {
        SoundTy::Record { fields, .. } => element(fields.get("data")?),
        SoundTy::Unknown => Some(SoundTy::Unknown),
        _ => None,
    }
}

impl SoundnessCtx<'_> {
    fn operand(&mut self, call: &str, arg: &SoundTy, line: usize, allow_scalar: bool) -> SoundTy {
        if let Some(elem) = data_type(arg) {
            return elem;
        }
        if allow_scalar {
            match arg {
                SoundTy::Int(..) => return SoundTy::Int(None, None),
                SoundTy::Float(u) if u.is_dimensionless() => return arg.clone(),
                _ => {}
            }
        }
        self.diags.push(expressions::array_operands(
            self.file,
            line,
            call,
            &describe_sound_ty(arg),
        ));
        SoundTy::Unknown
    }

    fn infer_arithmetic(
        &mut self,
        op: prpl_stdlib::array::ElementOp,
        call: &str,
        args: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        use prpl_stdlib::array::ElementOp as Op;
        let operands = if op == Op::Where {
            self.check_argument_type(call, line, &args[0], &vector(SoundTy::Bool), false);
            &args[1..]
        } else {
            args
        };
        let left = self.operand(call, &operands[0], line, op.binary());
        match op {
            Op::IsNan | Op::IsFinite => return vector(SoundTy::Bool),
            Op::Clip => {
                for arg in &operands[1..] {
                    self.check_argument_type(call, line, arg, &left, false);
                }
            }
            Op::Concatenate | Op::Stack => {
                self.check_argument_type(
                    call,
                    line,
                    &operands[2],
                    &SoundTy::Int(None, None),
                    false,
                );
                let right = self.operand(call, &operands[1], line, false);
                self.check_argument_type(call, line, &right, &left, false);
            }
            Op::Divide => {
                self.operand(call, &operands[1], line, true);
                return descriptor(SoundTy::Float(crate::units::UnitDim::default()));
            }
            Op::Sqrt | Op::Sin | Op::Cos | Op::Exp | Op::Log => {
                return descriptor(SoundTy::Float(crate::units::UnitDim::default()));
            }
            Op::Abs => {}
            _ => {
                let right = self.operand(call, &operands[1], line, true);
                self.check_argument_type(call, line, &right, &left, false);
            }
        }
        descriptor(left)
    }

    fn infer_fill(&mut self, call: &str, args: &[SoundTy], line: usize) -> SoundTy {
        let int = SoundTy::Int(None, None);
        self.check_argument_type(call, line, &args[0], &vector(int.clone()), false);
        let kind = &args[args.len() - 1];
        self.check_argument_type(call, line, kind, &SoundTy::Text, false);
        let elem = if args.len() == 3 {
            match &args[1] {
                SoundTy::Int(..) => int,
                SoundTy::Float(u) if u.is_dimensionless() => args[1].clone(),
                SoundTy::Unknown => SoundTy::Unknown,
                other => {
                    self.diags.push(expressions::array_operands(
                        self.file,
                        line,
                        call,
                        &describe_sound_ty(other),
                    ));
                    return SoundTy::Unknown;
                }
            }
        } else if let SoundTy::TextValue(name) = kind {
            if matches!(name.as_str(), "f32" | "f64") {
                SoundTy::Float(crate::units::UnitDim::default())
            } else {
                int
            }
        } else {
            SoundTy::Unknown
        };
        descriptor(elem)
    }

    fn infer_sample(&mut self, field: &str, call: &str, args: &[SoundTy], line: usize) -> SoundTy {
        let int = SoundTy::Int(None, None);
        let rng = SoundTy::Record {
            name: None,
            nominal: false,
            fields: [("seed".to_owned(), int.clone())].into(),
        };
        if field == "default_rng" {
            self.check_argument_type(call, line, &args[0], &int, false);
            return rng;
        }
        self.check_argument_type(call, line, &args[0], &rng, false);
        for arg in &args[1..] {
            self.check_argument_type(call, line, arg, &int, false);
        }
        if field == "words" {
            vector(int)
        } else {
            vector(SoundTy::Float(crate::units::UnitDim::default()))
        }
    }

    fn infer_constructor(
        &mut self,
        field: &str,
        call: &str,
        args: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        let int = SoundTy::Int(None, None);
        let float = SoundTy::Float(crate::units::UnitDim::default());
        let (expected, result) = match field {
            "arange" => (vec![int.clone(); 3], int),
            "eye" => (vec![int; 2], float),
            "zeros" => (vec![vector(int)], float),
            _ => (
                vec![float.clone(), float.clone(), int, SoundTy::Bool],
                float,
            ),
        };
        for (arg, ty) in args.iter().zip(&expected) {
            self.check_argument_type(call, line, arg, ty, false);
        }
        descriptor(result)
    }

    fn infer_grid(&mut self, call: &str, args: &[SoundTy], line: usize) -> SoundTy {
        self.check_argument_type(call, line, &args[2], &SoundTy::Text, false);
        for arg in &args[..2] {
            if data_type(arg).is_none() {
                self.diags.push(expressions::array_operands(
                    self.file,
                    line,
                    call,
                    &describe_sound_ty(arg),
                ));
                return SoundTy::Unknown;
            }
        }
        SoundTy::Record {
            name: None,
            nominal: false,
            fields: [
                ("x".to_owned(), args[0].clone()),
                ("y".to_owned(), args[1].clone()),
            ]
            .into(),
        }
    }

    pub(super) fn infer_num(&mut self, field: &str, args: &[SoundTy], line: usize) -> SoundTy {
        let call = format!("array.{field}");
        if prpl_stdlib::array::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return SoundTy::Unknown;
        }
        if field == "quantize_sq8" {
            let float = SoundTy::Float(crate::units::UnitDim::default());
            self.check_argument_type(&call, line, &args[0], &vector(float.clone()), false);
            for bound in &args[1..] {
                self.check_argument_type(&call, line, bound, &float, false);
            }
            return vector(SoundTy::Int(None, None));
        }
        if field == "load" {
            self.check_argument_type(
                &call,
                line,
                &args[0],
                &vector(SoundTy::Int(None, None)),
                false,
            );
            return descriptor(SoundTy::Unknown);
        }
        if field == "save" {
            self.operand(&call, &args[0], line, false);
            return vector(SoundTy::Int(None, None));
        }
        if matches!(field, "default_rng" | "words" | "uniform" | "normal") {
            return self.infer_sample(field, &call, args, line);
        }
        if let Some(op) = prpl_stdlib::array::ElementOp::from_method(field) {
            return self.infer_arithmetic(op, &call, args, line);
        }
        if matches!(field, "zeros" | "eye" | "arange" | "linspace") {
            return self.infer_constructor(field, &call, args, line);
        }
        if field == "meshgrid" {
            return self.infer_grid(&call, args, line);
        }
        if matches!(field, "ones" | "full") {
            return self.infer_fill(&call, args, line);
        }
        if let Some(op) = prpl_stdlib::array::Reduction::from_method(field) {
            return self.infer_reduction(op, &call, args, line);
        }
        if matches!(
            field,
            "quantile" | "argsort" | "sort" | "unique" | "dot" | "matmul"
        ) {
            return self.infer_order_or_product(field, &call, args, line);
        }
        self.infer_view(field, &call, args, line)
    }

    fn infer_order_or_product(
        &mut self,
        field: &str,
        call: &str,
        args: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        let elem = self.operand(call, &args[0], line, false);
        let int = SoundTy::Int(None, None);
        match field {
            "unique" => SoundTy::Record {
                name: None,
                nominal: false,
                fields: [
                    ("values".to_owned(), descriptor(elem)),
                    ("counts".to_owned(), descriptor(int)),
                ]
                .into(),
            },
            "dot" | "matmul" => {
                let rhs = self.operand(call, &args[1], line, false);
                self.check_argument_type(call, line, &rhs, &elem, false);
                descriptor(elem)
            }
            "quantile" => {
                let float = SoundTy::Float(crate::units::UnitDim::default());
                self.check_argument_type(call, line, &args[1], &float, false);
                self.check_argument_type(call, line, &args[2], &int, false);
                descriptor(float)
            }
            _ => {
                self.check_argument_type(call, line, &args[1], &int, false);
                descriptor(if field == "argsort" { int } else { elem })
            }
        }
    }

    fn infer_reduction(
        &mut self,
        op: prpl_stdlib::array::Reduction,
        call: &str,
        args: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        use prpl_stdlib::array::Reduction as R;
        let elem = self.operand(call, &args[0], line, false);
        let int = SoundTy::Int(None, None);
        for arg in &args[1..] {
            self.check_argument_type(call, line, arg, &int, false);
        }
        descriptor(match op {
            R::Argmin | R::Argmax => int,
            R::Mean | R::Var | R::Std => SoundTy::Float(crate::units::UnitDim::default()),
            _ => elem,
        })
    }

    fn infer_view(&mut self, field: &str, call: &str, args: &[SoundTy], line: usize) -> SoundTy {
        let input = &args[0];
        let elem = if field == "array" {
            element(input)
        } else {
            data_type(input)
        };
        let Some(elem) = elem else {
            self.diags.push(expressions::array_operands(
                self.file,
                line,
                call,
                &describe_sound_ty(input),
            ));
            return SoundTy::Unknown;
        };
        let int = SoundTy::Int(None, None);
        for (i, arg) in args.iter().enumerate().skip(1) {
            let expected = match (field, i) {
                ("reverse" | "view" | "diag", 1) | ("slice", _) => int.clone(),
                ("mask", _) => vector(SoundTy::Bool),
                ("astype", _) => SoundTy::Text,
                ("assign", _) => vector(elem.clone()),
                _ => vector(int.clone()),
            };
            self.check_argument_type(call, line, arg, &expected, false);
        }
        if field == "values" {
            return vector(elem);
        }
        descriptor(elem)
    }
}

fn descriptor(elem: SoundTy) -> SoundTy {
    let int = SoundTy::Int(None, None);
    SoundTy::Record {
        name: None,
        nominal: false,
        fields: [
            ("data".to_owned(), vector(elem)),
            ("dtype".to_owned(), SoundTy::Text),
            ("shape".to_owned(), vector(int.clone())),
            ("strides".to_owned(), vector(int.clone())),
            ("offset".to_owned(), int),
            ("transfer".to_owned(), SoundTy::Text),
        ]
        .into(),
    }
}

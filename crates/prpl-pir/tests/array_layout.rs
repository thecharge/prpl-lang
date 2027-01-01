//! An empty outer axis cannot supply the inner dimensions by inspection.
use prpl_check::{Ty, check_program};
use prpl_pir::array::{MemorySpace, PirArray};
use prpl_pir::{PirBound, PirExpr, PirModule, PirStmt, lower_program};
use prpl_stdlib_meta::array::DType;
use prpl_syntax::{ast::ArrayDim, parse};

fn lower(source: &str) -> PirModule {
    let parsed = parse(source, "layout.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "layout.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    lower_program(&parsed.program, &checked)
}

fn binding(stmt: &PirStmt) -> Option<&PirArray> {
    let PirStmt::Let { array, .. } = stmt else {
        panic!("expected binding")
    };
    array.as_deref()
}

#[test]
fn nested_array_schemas_retain_the_axes_and_element_bounds() {
    let m = lower("type Request = { values: int(1,5)[2,3]?, plain: int[][] }\n");
    let record = &m.type_checks["Request"];
    let matrix = &m.type_checks[record.fields[0].base.strip_suffix('?').unwrap()];
    assert_eq!(matrix.axes, [ArrayDim::Fixed(2), ArrayDim::Fixed(3)]);
    let elem = &m.type_checks[matrix.base.strip_suffix("[][]").unwrap()];
    assert_eq!(elem.base, "int");
    assert_eq!(
        elem.limits,
        Some((Some(PirBound::Int(1)), Some(PirBound::Int(5)), None))
    );
    assert!(elem.axes.is_empty());
    assert_eq!(record.fields[1].base, "int[][]");
}

#[test]
fn host_array_calls_keep_receiver_arguments_and_sample_types() {
    let m = lower(
        "use `std/array`\nlet a = array.array([[1,2],[3,4]])\nlet rng = array.default_rng(17)\nlet w = array.words(rng, 0, 64)\nlet u = array.uniform(rng, 0, 9)\nlet n = array.normal(rng, 1, 3)",
    );
    let expected = [
        ("array", 1, Ty::Unknown),
        ("default_rng", 1, Ty::Unknown),
        ("words", 3, Ty::List(Box::new(Ty::Int))),
        ("uniform", 3, Ty::List(Box::new(Ty::Float))),
        ("normal", 3, Ty::List(Box::new(Ty::Float))),
    ];
    assert_eq!(m.main_stmts.len(), expected.len());
    for (i, (name, arity, ty)) in expected.into_iter().enumerate() {
        let PirStmt::Let {
            value:
                PirExpr::MethodCall {
                    receiver,
                    method,
                    args,
                    ret_ty,
                    line,
                },
            ..
        } = &m.main_stmts[i]
        else {
            panic!("expected module call at {i}")
        };
        assert!(matches!(receiver.as_ref(), PirExpr::Var(id, _) if id=="array"));
        assert_eq!(
            (*line, method.as_str(), args.len(), ret_ty),
            (i + 2, name, arity, &ty)
        );
    }
}

#[test]
fn selection_calls_keep_their_shapes_and_arguments_at_lowering() {
    let checks = [
        ("reshape", "[2,-1]", 2),
        ("ravel", "", 1),
        ("slice", "1,1,-1,-1", 5),
        ("take", "[1,0]", 2),
        ("mask", "[true,false,false,true]", 2),
        ("broadcast_to", "[3,2,2]", 2),
        ("transpose", "", 1),
        ("asarray", "", 1),
        ("sum", "0", 2),
        ("mean", "0", 2),
        ("var", "0,0", 3),
        ("std", "0,0", 3),
        ("min", "0", 2),
        ("max", "0", 2),
        ("argmin", "0", 2),
        ("argmax", "0", 2),
        ("cumsum", "0", 2),
        ("quantile", "0.5,0", 3),
        ("sort", "0", 2),
        ("argsort", "0", 2),
        ("unique", "", 1),
        ("dot", "a", 2),
        ("matmul", "a", 2),
        ("astype", "`i32`", 2),
        ("zeros_like", "", 1),
    ];
    for (name, operands, arity) in checks {
        let sep = if operands.is_empty() { "" } else { "," };
        let m = lower(&format!(
            "use `std/array`\nlet a = array.array([[1,2],[3,4]])\nlet x = array.{name}(a{sep}{operands})"
        ));
        let PirStmt::Let {
            value: PirExpr::MethodCall {
                method, args, line, ..
            },
            ..
        } = &m.main_stmts[1]
        else {
            panic!("missing {name}")
        };
        assert_eq!((*line, method.as_str(), args.len()), (3, name, arity));
        assert!(matches!(&args[0],PirExpr::Var(id,_) if id=="a"));
    }
}

#[test]
fn numerical_constructors_keep_arguments_and_source_positions() {
    let m = lower(
        "use `std/array`\nlet a = array.arange(1, 5, 2)\nlet b = array.linspace(0.0,1.0,3,true)\nlet c = array.meshgrid(a,b,`xy`)\nlet d = array.diag(a,1)\nlet e = array.eye(2,3)\nlet f = array.zeros([2,0])\nlet g = array.full([2],-128,`i8`)\nlet h = array.ones([2],`u8`)",
    );
    let expected = [
        ("arange", 3),
        ("linspace", 4),
        ("meshgrid", 3),
        ("diag", 2),
        ("eye", 2),
        ("zeros", 1),
        ("full", 3),
        ("ones", 2),
    ];
    assert_eq!(m.main_stmts.len(), expected.len());
    for (i, (name, n)) in expected.into_iter().enumerate() {
        let PirStmt::Let {
            value: PirExpr::MethodCall {
                method, args, line, ..
            },
            ..
        } = &m.main_stmts[i]
        else {
            panic!("missing {name}")
        };
        assert_eq!((*line, method.as_str(), args.len()), (i + 2, name, n));
    }
}

#[test]
fn numerical_operations_preserve_all_operands_and_classification_results() {
    let pairs = [
        ("quantize_sq8", "[0.0],-1.0,1.0", 3),
        ("save", "a", 1),
        ("load", "array.save(a)", 1),
        ("where", "[true,false],a,0", 3),
        ("stack", "a,a,1", 3),
        ("concatenate", "a,a,0", 3),
        ("clip", "a,0,2", 3),
        ("add", "a,1", 2),
        ("subtract", "a,1", 2),
        ("multiply", "a,1", 2),
        ("divide", "a,1", 2),
        ("power", "a,1", 2),
        ("abs", "a", 1),
        ("sqrt", "a", 1),
        ("sin", "a", 1),
        ("cos", "a", 1),
        ("exp", "a", 1),
        ("log", "a", 1),
        ("isnan", "a", 1),
        ("isfinite", "a", 1),
    ];
    for (name, operands, n) in pairs {
        let m = lower(&format!(
            "use `std/array`\nlet a = array.array([1,2])\nlet b = array.{name}({operands})"
        ));
        let PirStmt::Let {
            value:
                PirExpr::MethodCall {
                    method,
                    args,
                    ret_ty,
                    line,
                    ..
                },
            ..
        } = &m.main_stmts[1]
        else {
            panic!("missing {name}")
        };
        assert_eq!((*line, method.as_str(), args.len()), (3, name, n));
        if matches!(name, "save" | "quantize_sq8") {
            assert_eq!(ret_ty, &Ty::List(Box::new(Ty::Int)));
        }
        if matches!(name, "isnan" | "isfinite") {
            assert_eq!(ret_ty, &Ty::List(Box::new(Ty::Bool)));
        }
    }
}

#[test]
fn empty_axes_keep_dtype_and_strides_without_changing_plain_lists() {
    let module =
        lower("let plain = []\nlet empty: float[0,3] = []\nlet mut rows: int[2,0] = [[],[]]");
    assert!(binding(&module.main_stmts[0]).is_none());
    let empty = binding(&module.main_stmts[1]).unwrap();
    assert_eq!(
        empty,
        &PirArray {
            line: 2,
            shape: vec![ArrayDim::Fixed(0), ArrayDim::Fixed(3)],
            dense_strides: Some(vec![Some(24), Some(8)]),
            dtype: Some(DType::F64),
            space: MemorySpace::Host,
            mutable: false,
        }
    );
    let rows = binding(&module.main_stmts[2]).unwrap();
    assert_eq!(rows.dtype, Some(DType::I64));
    assert_eq!(rows.dense_strides, Some(vec![Some(0), Some(8)]));
    assert!(rows.mutable);
}

#[test]
fn symbol_and_device_are_scoped_to_the_function() {
    let module = lower(
        "@gpu\nfn sample(x: float[2,N]): float[2,N] { let y: float[2,N] = x\nreturn y }\nlet host: int[1] = [1]",
    );
    let f = &module.functions[0];
    let (index, input) = &f.arrays.params[0];
    assert_eq!(*index, 0);
    assert_eq!(input.space, MemorySpace::Device);
    assert_eq!(
        input.shape,
        [ArrayDim::Fixed(2), ArrayDim::Named("N".to_owned())]
    );
    assert_eq!(input.dense_strides, Some(vec![None, Some(8)]));
    assert_eq!(f.arrays.result.as_ref().unwrap().shape, input.shape);
    assert_eq!(binding(&f.body[0]).unwrap().space, MemorySpace::Device);
    assert_eq!(
        binding(&module.main_stmts[0]).unwrap().space,
        MemorySpace::Host
    );
}

#[test]
fn negative_or_unrepresentable_extents_fail_before_addressing() {
    assert_eq!(DType::U16.strides(&[Some(-1)]), None);
    assert_eq!(DType::F32.strides(&[Some(i64::MAX)]), None);
    assert_eq!(
        DType::U8.strides(&[Some(12), Some(0), None]),
        Some(vec![Some(0), None, Some(1)])
    );
}

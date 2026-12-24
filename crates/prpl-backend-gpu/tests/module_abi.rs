//! Expected offsets come from the driver ABI, independently of the emitter's parameter list.
use prpl_backend_gpu::{
    GpuBinOp, GpuKernelKind, GpuKernelSpec, LaunchArguments, emit_hip, emit_ptx,
};

const X: u64 = 0x0102_0304_0506_0708;
const Y: u64 = 0x1112_1314_1516_1718;

#[test]
fn explicit_arguments_use_natural_alignment_and_zero_padding() {
    assert_eq!(align_of::<LaunchArguments>(), 8);
    let affine = GpuKernelSpec::affine_i64("step", 3, 5, 64);
    let a = affine.kind.bind(65, None, X, Y).unwrap();
    let mut expected = [0; 24];
    expected[..8].copy_from_slice(&X.to_le_bytes());
    expected[8..16].copy_from_slice(&Y.to_le_bytes());
    expected[16] = 65;
    assert_eq!(a.bytes(), &expected[..20]);
    assert_eq!(a.bytes().as_ptr().align_offset(8), 0);
    assert!(
        emit_ptx(&affine)
            .unwrap()
            .contains(".param .u64 in_ptr, .param .u64 out_ptr, .param .u32 n")
    );
    let binary = GpuKernelKind::BinaryArrayF32 { op: GpuBinOp::Sub };
    expected = [0; 24];
    expected[0] = 65;
    expected[8..16].copy_from_slice(&X.to_le_bytes());
    expected[16..].copy_from_slice(&Y.to_le_bytes());
    assert_eq!(binary.bind(65, None, X, Y).unwrap().bytes(), &expected);
    expected[4..8].copy_from_slice(&(-2.5_f32).to_le_bytes());
    assert_eq!(
        GpuKernelKind::SaxpyF32
            .bind(65, Some(-2.5), X, Y)
            .unwrap()
            .bytes(),
        &expected
    );
}

#[test]
fn malformed_ranges_cannot_reach_a_launch() {
    let saxpy = GpuKernelKind::SaxpyF32;
    assert!(saxpy.bind(0, Some(0.0), 0, 0).is_ok());
    assert!(saxpy.bind(3, None, X, Y).is_err());
    assert!(saxpy.bind(3, Some(1.0), X, 0).is_err());
    assert!(saxpy.bind(3, Some(1.0), X + 1, Y).is_err());
    assert!(saxpy.bind(3, Some(1.0), X, u64::MAX - 3).is_err());
    assert!(saxpy.bind(3, Some(1.0), X + 8, X).is_err());
    assert!(saxpy.bind(3, Some(1.0), X, X + 12).is_ok());
    let affine = GpuKernelSpec::affine_i64("int", 1, 0, 64);
    assert!(affine.kind.bind(1, None, X + 4, Y).is_err());
    assert!(affine.kind.bind(1, Some(2.0), X, Y).is_err());
    assert!(affine.kind.bind(1, None, X, X + 8).is_ok());
}

#[test]
fn hip_handles_cpp_names_and_checked_arithmetic() {
    let affine = GpuKernelSpec::affine_i64("class", i64::MIN, i64::MAX, 64);
    let text = emit_hip(&affine).unwrap();
    assert!(text.contains("void prpl_class("));
    assert!(text.contains("__builtin_mul_overflow(x[i], (-9223372036854775807LL - 1LL)"));
    assert!(text.contains("__builtin_add_overflow(product, 9223372036854775807LL"));
    assert!(text.contains("__builtin_trap()"));
    for (op, symbol) in [
        (GpuBinOp::Add, "+"),
        (GpuBinOp::Sub, "-"),
        (GpuBinOp::Mul, "*"),
    ] {
        let mut kernel = GpuKernelSpec::saxpy_f32("test", 64);
        kernel.kind = GpuKernelKind::BinaryArrayF32 { op };
        let code = emit_hip(&kernel).unwrap();
        assert!(code.contains(&format!("y[i] = y[i] {symbol} x[i];")));
        assert!(code.contains("if (i >= n) return;"));
    }
    for width in [0, 1025] {
        assert!(emit_hip(&GpuKernelSpec::saxpy_f32("test", width)).is_err());
    }
    assert!(emit_hip(&GpuKernelSpec::saxpy_f32("", 64)).is_err());
}

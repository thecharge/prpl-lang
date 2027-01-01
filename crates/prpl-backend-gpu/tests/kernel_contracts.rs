//! Test the frontend, generated operations, and host error paths together.
use prpl_backend_gpu::{
    GpuBinOp, GpuKernelKind, GpuKernelSpec, HostStagingBuffer, emit_ptx, emit_spirv_words,
    emit_wgsl, execute_affine_software, execute_saxpy_f32_software, extract_gpu_kernels,
    validate_spirv_words,
};
use rspirv::spirv::Op;

fn lower_assignment(body: &str) -> Result<GpuKernelSpec, String> {
    let source = format!(
        r"@gpu
@allow_mutation(`in-place update`)
fn combine(i: int, j: int, x: float[], mut y: float[]) {{
    {body}
}}"
    );
    let parsed = prpl_syntax::parse(&source, "arrays.prpl");
    assert!(parsed.diags.is_empty(), "{body}: {:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "arrays.prpl");
    let module = prpl_pir::lower_program(&parsed.program, &checked);
    let kernels = extract_gpu_kernels(&module)?;
    assert_eq!(kernels.len(), 1);
    Ok(kernels[0].clone())
}

#[test]
fn binary_kernels_keep_the_operator_and_operand_order() {
    for (symbol, op, ptx, spirv) in [
        ("+", GpuBinOp::Add, "add", Op::FAdd),
        ("-", GpuBinOp::Sub, "sub", Op::FSub),
        ("*", GpuBinOp::Mul, "mul", Op::FMul),
    ] {
        for body in [
            format!("y[i] {symbol}= x[i]"),
            format!("y[i] = y[i] {symbol} x[i]"),
        ] {
            let kernel = lower_assignment(&body).unwrap();
            assert_eq!(kernel.kind, GpuKernelKind::BinaryArrayF32 { op });
            let shader = emit_wgsl(&kernel).unwrap();
            assert!(shader.contains(&format!("y[i] = y[i] {symbol} x[i];")));
            assert!(
                emit_ptx(&kernel)
                    .unwrap()
                    .contains(&format!("{ptx}.f32 %res, %yv, %xv;"))
            );
            let words = emit_spirv_words(&kernel).unwrap();
            validate_spirv_words(&words).unwrap();
            let module = rspirv::dr::load_words(words).unwrap();
            assert!(
                module
                    .all_inst_iter()
                    .any(|inst| inst.class.opcode == spirv)
            );
        }
    }
}

#[test]
fn web_math_is_explicit_and_target_specific() {
    let mut matched = 0;
    for operation in prpl_stdlib_meta::math::OPERATIONS {
        assert!(operation.web_math(false).is_none());
        let Some(op) = operation.web_math(true) else {
            continue;
        };
        let kernel = GpuKernelSpec {
            name: "prpl_root".to_owned(),
            kind: GpuKernelKind::WebMath(op),
            local_size_x: 64,
        };
        assert_eq!(kernel.safe_entry_name(), "prpl_k_prpl_root");
        let shader = emit_wgsl(&kernel).unwrap();
        assert!(shader.contains("fn prpl_k_prpl_root("));
        assert!(!shader.contains("PRPL_OPERATION"));
        let mut partial = String::from("earlier");
        assert!(prpl_backend_gpu::emit_ptx_entry(&mut partial, &kernel).is_err());
        assert_eq!(partial, "earlier");
        assert!(prpl_backend_gpu::emit_hip(&kernel).is_err());
        assert!(emit_spirv_words(&kernel).is_err());
        assert!(kernel.kind.bind(3, None, 64, 128).is_err());
        matched += 1;
    }
    assert_eq!(matched, 8);
}

#[test]
fn reject_cross_lane_and_wrong_array_inputs() {
    for body in [
        "y[i] += x[j]",
        "y[i] -= y[i]",
        "y[i] *= x[j]",
        "y[i] = y[j] + x[i]",
        "y[i] = x[i] - x[i]",
        "y[i] = y[i] * y[i]",
        "y[i] = y[i] - x[j]",
    ] {
        assert_eq!(
            lower_assignment(body).unwrap_err(),
            "unsupported @gpu kernel 'combine': v1.0 GPU codegen supports elementwise affine i64, f32 saxpy, and flat-array f32 binary kernels"
        );
    }
}

#[test]
fn invalid_launch_metadata_fails_before_emission() {
    for bad in [
        GpuKernelSpec::saxpy_f32("", 1),
        GpuKernelSpec::saxpy_f32("update", 0),
    ] {
        for error in [
            emit_wgsl(&bad).unwrap_err(),
            emit_ptx(&bad).unwrap_err(),
            emit_spirv_words(&bad).unwrap_err(),
        ] {
            assert_eq!(error, "invalid GPU kernel specification");
        }
    }
    let wgsl = emit_wgsl(&GpuKernelSpec::saxpy_f32("update", 1)).unwrap();
    assert!(wgsl.contains("let prod = u.a * x[i];") && wgsl.contains("y[i] = prod + y[i];"));
    let mangled = emit_wgsl(&GpuKernelSpec::saxpy_f32("filter", 1)).unwrap();
    assert!(mangled.contains("fn prpl_k_filter("));
    assert!(
        emit_wgsl(&GpuKernelSpec::affine_i64("step", 1, 1, 1))
            .unwrap_err()
            .contains("64-bit integer")
    );
}

#[test]
fn software_dispatch_checks_each_arithmetic_step_and_buffer_length() {
    let input = HostStagingBuffer::from_vec(vec![i64::MAX]);
    let saxpy = GpuKernelSpec::saxpy_f32("scale", 1);
    assert_eq!(
        execute_affine_software(&saxpy, &input).unwrap_err(),
        "kernel 'scale' is not AffineI64"
    );
    for (scale, bias) in [(2, 0), (1, 1)] {
        let kernel = GpuKernelSpec::affine_i64("step", scale, bias, 1);
        assert_eq!(
            execute_affine_software(&kernel, &input).unwrap_err(),
            "F002: kernel overflow"
        );
    }
    let identity = GpuKernelSpec::affine_i64("step", 1, 0, 1);
    assert_eq!(
        execute_affine_software(&identity, &input)
            .unwrap()
            .as_slice(),
        &[i64::MAX]
    );
    let mut y = HostStagingBuffer::from_vec(vec![5.0]);
    let short = HostStagingBuffer::from_vec(vec![]);
    assert_eq!(
        execute_saxpy_f32_software(2.0, &short, &mut y).unwrap_err(),
        "saxpy buffer length mismatch"
    );
    execute_saxpy_f32_software(2.0, &HostStagingBuffer::from_vec(vec![3.0]), &mut y).unwrap();
    assert_eq!(y.as_slice(), &[11.0]);
}

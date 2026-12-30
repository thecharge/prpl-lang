//! Mutation-killing integration tests for `prpl-backend-gpu`.
//!
//! Covers PTX, HIP, WGSL, software fallback, and SPIR-V 1.3 codegen (including
//! `AffineI64`, `ReduceSumF32`, and `WarpReduceSumF32`).

use prpl_backend_gpu::{
    GpuKernelKind, GpuKernelSpec, HostStagingBuffer, PtxTarget, emit_hip, emit_ptx,
    emit_spirv_bytes, emit_spirv_words, emit_wgsl, execute_reduce_sum_f32_software,
    validate_spirv_words,
};
use rspirv::binary::Disassemble;
use rspirv::dr::{Loader, Module, Operand};
use rspirv::spirv::{BuiltIn, Capability, Decoration, ExecutionMode, Op, StorageClass};

fn load_spirv(spec: &GpuKernelSpec) -> (Vec<u32>, Module, String) {
    let words = emit_spirv_words(spec).expect("emit spirv words");
    validate_spirv_words(&words).expect("valid spirv");
    let mut loader = Loader::new();
    rspirv::binary::parse_words(&words, &mut loader).expect("parse spirv words");
    let module = loader.module();
    let disasm = module.disassemble();
    (words, module, disasm)
}

fn count_op(module: &Module, op: Op) -> usize {
    module
        .all_inst_iter()
        .filter(|inst| inst.class.opcode == op)
        .count()
}

fn has_u32_constant(module: &Module, value: u32) -> bool {
    module.types_global_values.iter().any(|inst| {
        inst.class.opcode == Op::Constant
            && matches!(inst.operands.as_slice(), [Operand::LiteralBit32(v)] if *v == value)
    })
}

fn has_u64_constant(module: &Module, value: u64) -> bool {
    module.types_global_values.iter().any(|inst| {
        inst.class.opcode == Op::Constant
            && matches!(inst.operands.as_slice(), [Operand::LiteralBit64(v)] if *v == value)
    })
}

fn builtin_var_id(module: &Module, builtin: BuiltIn) -> Option<u32> {
    module.annotations.iter().find_map(|inst| {
        if inst.class.opcode == Op::Decorate {
            match inst.operands.as_slice() {
                [
                    Operand::IdRef(id),
                    Operand::Decoration(Decoration::BuiltIn),
                    Operand::BuiltIn(b),
                ] if *b == builtin => Some(*id),
                _ => None,
            }
        } else {
            None
        }
    })
}

fn has_capability(module: &Module, cap: Capability) -> bool {
    module
        .capabilities
        .iter()
        .any(|inst| matches!(inst.operands.as_slice(), [Operand::Capability(c)] if *c == cap))
}

fn has_array_stride(module: &Module, stride: u32) -> bool {
    module.annotations.iter().any(|inst| {
        inst.class.opcode == Op::Decorate
            && matches!(
                inst.operands.as_slice(),
                [
                    _,
                    Operand::Decoration(Decoration::ArrayStride),
                    Operand::LiteralBit32(s)
                ] if *s == stride
            )
    })
}

fn has_composite_extract_index(module: &Module, index: u32) -> bool {
    module.all_inst_iter().any(|inst| {
        inst.class.opcode == Op::CompositeExtract
            && matches!(
                inst.operands.as_slice(),
                [_, Operand::LiteralBit32(idx)] if *idx == index
            )
    })
}

fn assert_entry_interface_builtins(module: &Module, builtins: &[BuiltIn]) {
    let ep = module.entry_points.first().expect("entry point");
    let iface_ids: Vec<u32> = ep.operands[3..]
        .iter()
        .map(|op| match op {
            Operand::IdRef(id) => *id,
            other => panic!("expected IdRef in OpEntryPoint interface, got {other:?}"),
        })
        .collect();
    assert_eq!(iface_ids.len(), builtins.len());
    for (&actual_id, &builtin) in iface_ids.iter().zip(builtins) {
        let expected_id = builtin_var_id(module, builtin).expect("builtin decoration");
        assert_ne!(
            actual_id, 0,
            "interface id for {builtin:?} must be non-zero"
        );
        assert_eq!(
            actual_id, expected_id,
            "interface id mismatch for {builtin:?}"
        );
    }
}

fn expected_ptx_reduce(name: &str, wg: u32) -> String {
    let half = wg >> 1;
    let lines = [
        ".version 7.0".to_owned(),
        ".target sm_52".to_owned(),
        ".address_size 64".to_owned(),
        String::new(),
        format!(".visible .entry {name}(.param .u32 n, .param .u64 x_ptr, .param .u64 y_ptr)"),
        format!(".reqntid {wg}, 1, 1"),
        "{".to_owned(),
        format!("    .shared .align 4 .f32 smem[{wg}];"),
        "    .reg .u32 %block, %width, %thread, %gid, %n, %stride, %peer;".to_owned(),
        "    .reg .f32 %val, %other;".to_owned(),
        "    .reg .u64 %xp, %yp, %off, %sbase, %saddr, %paddr;".to_owned(),
        "    .reg .pred %p, %active, %loop, %is0;".to_owned(),
        "    mov.u32 %block, %ctaid.x;".to_owned(),
        "    mov.u32 %width, %ntid.x;".to_owned(),
        "    mov.u32 %thread, %tid.x;".to_owned(),
        "    mad.lo.u32 %gid, %block, %width, %thread;".to_owned(),
        "    ld.param.u32 %n, [n];".to_owned(),
        "    ld.param.u64 %xp, [x_ptr];".to_owned(),
        "    ld.param.u64 %yp, [y_ptr];".to_owned(),
        "    mov.f32 %val, 0f00000000;".to_owned(),
        "    setp.lt.u32 %p, %gid, %n;".to_owned(),
        "    @!%p bra SKIP_LOAD;".to_owned(),
        "    mul.wide.u32 %off, %gid, 4;".to_owned(),
        "    add.u64 %xp, %xp, %off;".to_owned(),
        "    ld.global.f32 %val, [%xp];".to_owned(),
        "SKIP_LOAD:".to_owned(),
        "    mov.u64 %sbase, smem;".to_owned(),
        "    mul.wide.u32 %off, %thread, 4;".to_owned(),
        "    add.u64 %saddr, %sbase, %off;".to_owned(),
        "    st.shared.f32 [%saddr], %val;".to_owned(),
        "    bar.sync 0;".to_owned(),
        format!("    mov.u32 %stride, {half};"),
        "REDUCE_LOOP:".to_owned(),
        "    setp.eq.u32 %loop, %stride, 0;".to_owned(),
        "    @%loop bra REDUCE_DONE;".to_owned(),
        "    setp.lt.u32 %active, %thread, %stride;".to_owned(),
        "    @!%active bra REDUCE_BAR;".to_owned(),
        "    add.u32 %peer, %thread, %stride;".to_owned(),
        "    mul.wide.u32 %off, %peer, 4;".to_owned(),
        "    add.u64 %paddr, %sbase, %off;".to_owned(),
        "    ld.shared.f32 %other, [%paddr];".to_owned(),
        "    add.f32 %val, %val, %other;".to_owned(),
        "    st.shared.f32 [%saddr], %val;".to_owned(),
        "REDUCE_BAR:".to_owned(),
        "    bar.sync 0;".to_owned(),
        "    shr.u32 %stride, %stride, 1;".to_owned(),
        "    bra REDUCE_LOOP;".to_owned(),
        "REDUCE_DONE:".to_owned(),
        "    setp.ne.u32 %is0, %thread, 0;".to_owned(),
        "    @%is0 bra DONE;".to_owned(),
        "    mul.wide.u32 %off, %block, 4;".to_owned(),
        "    add.u64 %yp, %yp, %off;".to_owned(),
        "    st.global.f32 [%yp], %val;".to_owned(),
        "DONE:".to_owned(),
        "    ret;".to_owned(),
        "}".to_owned(),
    ];
    format!("{}\n", lines.join("\n"))
}

fn ptx_butterfly_lines() -> Vec<String> {
    let mut lines = Vec::new();
    for delta in [16_u32, 8, 4, 2, 1] {
        lines.push("    mov.b32 %bits, %val;".to_owned());
        lines.push(format!(
            "    shfl.sync.bfly.b32 %obits, %bits, {delta}, 31, 0xffffffff;"
        ));
        lines.push("    mov.b32 %other, %obits;".to_owned());
        lines.push("    add.f32 %val, %val, %other;".to_owned());
    }
    lines
}

fn ptx_multi_warp_lines(warps: u32) -> Vec<String> {
    let mut lines: Vec<String> = [
        "    and.b32 %lane, %thread, 31;",
        "    shr.u32 %warp, %thread, 5;",
        "    mov.u64 %sbase, wsum;",
        "    setp.ne.u32 %is0, %lane, 0;",
        "    @%is0 bra AFTER_WSTORE;",
        "    mul.wide.u32 %off, %warp, 4;",
        "    add.u64 %saddr, %sbase, %off;",
        "    st.shared.f32 [%saddr], %val;",
        "AFTER_WSTORE:",
        "    bar.sync 0;",
        "    setp.ge.u32 %p, %thread, 32;",
        "    @%p bra DONE;",
        "    mov.f32 %val, 0f00000000;",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    lines.push(format!("    setp.lt.u32 %in_w, %thread, {warps};"));
    lines.extend(
        [
            "    @!%in_w bra SECOND_SHFL;",
            "    mul.wide.u32 %off, %thread, 4;",
            "    add.u64 %saddr, %sbase, %off;",
            "    ld.shared.f32 %val, [%saddr];",
            "SECOND_SHFL:",
        ]
        .into_iter()
        .map(str::to_owned),
    );
    lines.extend(ptx_butterfly_lines());
    lines
}

fn expected_ptx_warp_reduce(target: PtxTarget, name: &str, wg: u32) -> String {
    let warps = wg / 32;
    let mut lines = vec![
        format!(".version {}", target.version()),
        format!(".target {}", target.arch()),
        ".address_size 64".to_owned(),
        String::new(),
        format!(".visible .entry {name}(.param .u32 n, .param .u64 x_ptr, .param .u64 y_ptr)"),
        format!(".reqntid {wg}, 1, 1"),
        "{".to_owned(),
    ];
    if warps > 1 {
        lines.push(format!("    .shared .align 4 .f32 wsum[{warps}];"));
    }
    lines.extend(
        [
            "    .reg .u32 %block, %width, %thread, %gid, %n, %lane, %warp;",
            "    .reg .b32 %bits, %obits;",
            "    .reg .f32 %val, %other;",
            "    .reg .u64 %xp, %yp, %off, %sbase, %saddr;",
            "    .reg .pred %p, %is0, %in_w;",
            "    mov.u32 %block, %ctaid.x;",
            "    mov.u32 %width, %ntid.x;",
            "    mov.u32 %thread, %tid.x;",
            "    mad.lo.u32 %gid, %block, %width, %thread;",
            "    ld.param.u32 %n, [n];",
            "    ld.param.u64 %xp, [x_ptr];",
            "    ld.param.u64 %yp, [y_ptr];",
            "    mov.f32 %val, 0f00000000;",
            "    setp.lt.u32 %p, %gid, %n;",
            "    @!%p bra SKIP_LOAD;",
            "    mul.wide.u32 %off, %gid, 4;",
            "    add.u64 %xp, %xp, %off;",
            "    ld.global.f32 %val, [%xp];",
            "SKIP_LOAD:",
        ]
        .into_iter()
        .map(str::to_owned),
    );
    lines.extend(ptx_butterfly_lines());
    if warps > 1 {
        lines.extend(ptx_multi_warp_lines(warps));
    }
    lines.extend(
        [
            "    setp.ne.u32 %is0, %thread, 0;",
            "    @%is0 bra DONE;",
            "    mul.wide.u32 %off, %block, 4;",
            "    add.u64 %yp, %yp, %off;",
            "    st.global.f32 [%yp], %val;",
            "DONE:",
            "    ret;",
            "}",
        ]
        .into_iter()
        .map(str::to_owned),
    );
    format!("{}\n", lines.join("\n"))
}

#[test]
fn ptx_reduce_sum_exact_and_boundaries() {
    for wg in [1_u32, 2, 64, 1024] {
        let spec = GpuKernelSpec::reduce_sum_f32("sum_k", wg);
        let ptx = emit_ptx(&spec).expect("valid reduce ptx");
        assert_eq!(ptx, expected_ptx_reduce("sum_k", wg));
    }
    for bad_wg in [0_u32, 3, 48, 1025, 2048] {
        let spec = GpuKernelSpec::reduce_sum_f32("bad_k", bad_wg);
        assert!(emit_ptx(&spec).is_err(), "wg={bad_wg} must fail");
    }
}

#[test]
fn ptx_warp_reduce_exact_and_boundaries() {
    for target in [PtxTarget::Sm80, PtxTarget::Sm89, PtxTarget::Sm90] {
        for wg in [32_u32, 64, 1024] {
            let spec = GpuKernelSpec::warp_reduce_sum_f32("wsum_k", wg);
            let ptx = target.emit(std::slice::from_ref(&spec)).expect("warp ptx");
            assert_eq!(ptx, expected_ptx_warp_reduce(target, "wsum_k", wg));
        }
    }
    let sm52_err = PtxTarget::Sm52
        .emit(&[GpuKernelSpec::warp_reduce_sum_f32("wsum_k", 32)])
        .expect_err("sm_52 must reject warp reduce");
    assert!(sm52_err.contains("sm_52"), "{sm52_err}");
    for bad_wg in [0_u32, 16, 31, 48, 1025, 2048] {
        let spec = GpuKernelSpec::warp_reduce_sum_f32("bad_w", bad_wg);
        assert!(
            PtxTarget::Sm80.emit(&[spec]).is_err(),
            "wg={bad_wg} must fail"
        );
    }
}

#[test]
fn hip_reduce_exact_and_boundaries() {
    for (wg, half) in [(1_u32, 0_u32), (64, 32), (1024, 512)] {
        let spec = GpuKernelSpec::reduce_sum_f32("r_hip", wg);
        let hip = emit_hip(&spec).expect("hip reduce");
        assert!(hip.contains(&format!(
            "for (unsigned stride = {half}u; stride > 0u; stride >>= 1)"
        )));
        assert!(hip.contains(&format!("__shared__ float smem[{wg}];")));
        assert!(hip.contains(&format!("amdgpu_flat_work_group_size({wg}, {wg})")));
        assert!(hip.contains(
            "void prpl_r_hip(unsigned n, const float *__restrict__ x, float *__restrict__ y)"
        ));
    }
    for bad_wg in [0_u32, 3, 48, 1025, 2048] {
        assert!(emit_hip(&GpuKernelSpec::reduce_sum_f32("bad", bad_wg)).is_err());
    }
}

#[test]
fn hip_warp_reduce_exact_and_boundaries() {
    for wg in [32_u32, 64, 1024] {
        let spec = GpuKernelSpec::warp_reduce_sum_f32("wr", wg);
        let hip = emit_hip(&spec).expect("hip warp reduce");
        assert!(hip.contains(&format!("amdgpu_flat_work_group_size({wg}, {wg})")));
        assert!(hip.contains(&format!(
            "const unsigned waves = ({wg}u + __AMDGCN_WAVEFRONT_SIZE - 1u) / __AMDGCN_WAVEFRONT_SIZE;"
        )));
        assert!(hip.contains("__builtin_amdgcn_ds_bpermute"));
        assert!(hip.contains("__shared__ float wsum[32];"));
    }
    for bad_wg in [0_u32, 16, 31, 48, 1025, 2048] {
        assert!(emit_hip(&GpuKernelSpec::warp_reduce_sum_f32("bad", bad_wg)).is_err());
    }
}

#[test]
fn wgsl_reduce_exact_and_boundaries() {
    for (wg, half) in [(1_u32, 0_u32), (64, 32), (256, 128)] {
        let spec = GpuKernelSpec::reduce_sum_f32("wred", wg);
        let wgsl = emit_wgsl(&spec).expect("wgsl reduce");
        assert!(wgsl.contains(&format!("var<workgroup> smem: array<f32, {wg}>;")));
        assert!(wgsl.contains(&format!("@compute @workgroup_size({wg})")));
        assert!(wgsl.contains(&format!("var stride: u32 = {half}u;")));
        assert!(wgsl.contains("workgroupBarrier();"));
        assert!(wgsl.contains("if (tid == 0u && wid.x < arrayLength(&y))"));
    }
    for bad_wg in [0_u32, 3, 48, 257, 512] {
        assert!(emit_wgsl(&GpuKernelSpec::reduce_sum_f32("bad", bad_wg)).is_err());
    }
    assert!(emit_wgsl(&GpuKernelSpec::warp_reduce_sum_f32("wr", 64)).is_err());
}

#[test]
fn software_reduce_sum_boundaries_and_constructors() {
    let r = GpuKernelSpec::reduce_sum_f32("rk", 64);
    assert_eq!(r.name, "rk");
    assert_eq!(r.kind, GpuKernelKind::ReduceSumF32);
    assert_eq!(r.local_size_x, 64);

    let wr = GpuKernelSpec::warp_reduce_sum_f32("wrk", 32);
    assert_eq!(wr.name, "wrk");
    assert_eq!(wr.kind, GpuKernelKind::WarpReduceSumF32);
    assert_eq!(wr.local_size_x, 32);

    let input = HostStagingBuffer::from_vec(vec![1.0, 2.0, 3.0, 4.0, 5.0]);
    assert!(execute_reduce_sum_f32_software(&input, 0).is_err());
    assert!(execute_reduce_sum_f32_software(&input, 3).is_err());
    assert!(execute_reduce_sum_f32_software(&input, 6).is_err());

    let unit = execute_reduce_sum_f32_software(&input, 1).expect("wg=1");
    assert_eq!(unit.as_slice(), &[1.0, 2.0, 3.0, 4.0, 5.0]);

    let chunks = execute_reduce_sum_f32_software(&input, 4).expect("wg=4");
    assert_eq!(chunks.as_slice(), &[10.0, 5.0]);

    let empty = HostStagingBuffer::<f32>::from_vec(Vec::new());
    let empty_out = execute_reduce_sum_f32_software(&empty, 4).expect("empty");
    assert!(empty_out.as_slice().is_empty());
}

fn assert_op_counts(module: &Module, expected: &[(Op, usize)]) {
    for &(op, count) in expected {
        assert_eq!(count_op(module, op), count, "unexpected count for {op:?}");
    }
}

fn assert_u32_constants(module: &Module, values: &[u32]) {
    for &value in values {
        assert!(
            has_u32_constant(module, value),
            "missing u32 constant {value}"
        );
    }
}

fn check_affine_i64_spirv(
    spec: &GpuKernelSpec,
    scale: i64,
    bias: i64,
    less_than_ops: usize,
    greater_than_ops: usize,
) {
    let (words, module, disasm) = load_spirv(spec);
    let bytes = emit_spirv_bytes(spec).expect("spirv bytes");
    assert_eq!(bytes.len(), words.len() * 4);
    assert!(has_capability(&module, Capability::Shader));
    assert!(has_capability(&module, Capability::Int64));
    assert_u32_constants(&module, &[63]);
    assert!(has_u64_constant(&module, scale.cast_unsigned()));
    assert!(has_u64_constant(&module, bias.cast_unsigned()));
    assert_op_counts(
        &module,
        &[
            (Op::SMulExtended, 1),
            (Op::CompositeExtract, 2),
            (Op::ShiftRightArithmetic, 1),
            (Op::INotEqual, 1),
            (Op::IAdd, 1),
            (Op::SLessThan, less_than_ops),
            (Op::SGreaterThan, greater_than_ops),
            (Op::LogicalOr, 1),
            (Op::LogicalNot, 1),
            (Op::SelectionMerge, 2),
            (Op::BranchConditional, 2),
            (Op::Store, 1),
        ],
    );
    assert!(has_composite_extract_index(&module, 0));
    assert!(has_composite_extract_index(&module, 1));
    assert!(has_array_stride(&module, 8));
    assert!(disasm.contains("OpExecutionMode %") && disasm.contains("LocalSize 64 1 1"));
}

#[test]
fn spirv_affine_i64_checks_all_bias_signs_and_overflow_ir() {
    check_affine_i64_spirv(&GpuKernelSpec::affine_i64("aff_pos", 3, 5, 64), 3, 5, 1, 0);
    check_affine_i64_spirv(
        &GpuKernelSpec::affine_i64("aff_neg", -7, -9, 64),
        -7,
        -9,
        0,
        1,
    );
    check_affine_i64_spirv(&GpuKernelSpec::affine_i64("aff_zero", 2, 0, 64), 2, 0, 0, 0);
}

fn check_spirv_reduce_case(wg: u32, half: u32) {
    let spec = GpuKernelSpec::reduce_sum_f32("red_spv", wg);
    let (_, module, disasm) = load_spirv(&spec);
    assert!(has_capability(&module, Capability::Shader));
    assert!(!has_capability(&module, Capability::GroupNonUniform));
    assert_entry_interface_builtins(
        &module,
        &[
            BuiltIn::GlobalInvocationId,
            BuiltIn::LocalInvocationId,
            BuiltIn::WorkgroupId,
        ],
    );
    assert_u32_constants(&module, &[wg, half, 2, 264]);
    assert_op_counts(
        &module,
        &[
            (Op::ControlBarrier, 2),
            (Op::LoopMerge, 1),
            (Op::UGreaterThan, 1),
            (Op::ULessThan, 2),
            (Op::ShiftRightLogical, 1),
            (Op::IAdd, 1),
            (Op::FAdd, 1),
            (Op::IEqual, 1),
            (Op::SelectionMerge, 3),
            (Op::Store, 7),
        ],
    );
    assert!(disasm.contains(&format!("LocalSize {wg} 1 1")));
    assert!(has_array_stride(&module, 4));
    assert!(module.all_inst_iter().any(|inst| {
        inst.class.opcode == Op::Variable
            && inst.operands.first() == Some(&Operand::StorageClass(StorageClass::Workgroup))
    }));
    assert!(module.execution_modes.iter().any(|em| {
        em.operands.get(1) == Some(&Operand::ExecutionMode(ExecutionMode::LocalSize))
            && em.operands.get(2) == Some(&Operand::LiteralBit32(wg))
    }));
}

#[test]
fn spirv_reduce_sum_f32_structure_decorations_and_boundaries() {
    for bad_wg in [0_u32, 3, 48] {
        assert!(emit_spirv_words(&GpuKernelSpec::reduce_sum_f32("bad", bad_wg)).is_err());
    }
    for (wg, half) in [(1_u32, 0_u32), (64, 32), (256, 128)] {
        check_spirv_reduce_case(wg, half);
    }
}

fn check_spirv_warp_reduce_case(wg: u32) {
    let spec = GpuKernelSpec::warp_reduce_sum_f32("wred_spv", wg);
    let (_, module, disasm) = load_spirv(&spec);
    assert!(has_capability(&module, Capability::Shader));
    assert!(has_capability(&module, Capability::GroupNonUniform));
    assert!(has_capability(&module, Capability::GroupNonUniformShuffle));
    assert_entry_interface_builtins(
        &module,
        &[
            BuiltIn::GlobalInvocationId,
            BuiltIn::LocalInvocationId,
            BuiltIn::WorkgroupId,
            BuiltIn::SubgroupLocalInvocationId,
            BuiltIn::SubgroupId,
            BuiltIn::SubgroupSize,
        ],
    );
    assert_u32_constants(&module, &[wg, 32, 2, 3, 264]);
    assert_op_counts(
        &module,
        &[
            (Op::GroupNonUniformShuffleXor, 1),
            (Op::ControlBarrier, 1),
            (Op::LoopMerge, 2),
            (Op::SelectionMerge, 3),
            (Op::UGreaterThan, 1),
            (Op::ULessThan, 2),
            (Op::IEqual, 2),
            (Op::ShiftRightLogical, 2),
            (Op::ISub, 1),
            (Op::IAdd, 2),
            (Op::UDiv, 1),
            (Op::FAdd, 2),
            (Op::Store, 10),
        ],
    );
    assert!(disasm.contains(&format!("LocalSize {wg} 1 1")));
    assert!(has_array_stride(&module, 4));
}

#[test]
fn spirv_warp_reduce_sum_f32_structure_decorations_and_boundaries() {
    for bad_wg in [0_u32, 16, 31, 48] {
        assert!(emit_spirv_words(&GpuKernelSpec::warp_reduce_sum_f32("bad", bad_wg)).is_err());
    }
    for wg in [32_u32, 64, 256] {
        check_spirv_warp_reduce_case(wg);
    }
}

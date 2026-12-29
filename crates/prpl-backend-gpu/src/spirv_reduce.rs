//! SPIR-V 1.3 workgroup shared-memory and subgroup butterfly-shuffle reduction emitters.

use crate::GpuKernelSpec;
use crate::spirv::{CommonIds, declare_ssbo_pair, validate_spirv_words};
use rspirv::binary::Assemble;
use rspirv::dr::{Builder, Operand};
use rspirv::spirv::{
    BuiltIn, Decoration, ExecutionMode, ExecutionModel, FunctionControl, LoopControl,
    MemorySemantics, Scope, SelectionControl, StorageClass,
};

fn declare_builtin_v3u32(b: &mut Builder, u32_ty: u32, builtin: BuiltIn) -> u32 {
    let v3 = b.type_vector(u32_ty, 3);
    let ptr = b.type_pointer(None, StorageClass::Input, v3);
    let var = b.variable(ptr, None, StorageClass::Input, None);
    b.decorate(var, Decoration::BuiltIn, [Operand::BuiltIn(builtin)]);
    var
}

fn declare_builtin_u32(b: &mut Builder, u32_ty: u32, builtin: BuiltIn) -> u32 {
    let ptr = b.type_pointer(None, StorageClass::Input, u32_ty);
    let var = b.variable(ptr, None, StorageClass::Input, None);
    b.decorate(var, Decoration::BuiltIn, [Operand::BuiltIn(builtin)]);
    var
}

fn declare_workgroup_f32_array(b: &mut Builder, c: &CommonIds, len: u32) -> (u32, u32) {
    let c_len = b.constant_bit32(c.u32_ty, len);
    let arr_ty = b.type_array(c.f32_ty, c_len);
    let ptr_arr = b.type_pointer(None, StorageClass::Workgroup, arr_ty);
    let ptr_elem = b.type_pointer(None, StorageClass::Workgroup, c.f32_ty);
    let var = b.variable(ptr_arr, None, StorageClass::Workgroup, None);
    (var, ptr_elem)
}

fn emit_conditional_load_x(
    b: &mut Builder,
    c: &CommonIds,
    c0_u32: u32,
    x_buf: u32,
    ptr_elem: u32,
    acc_var: u32,
) -> Result<(), String> {
    let gid_x_ptr = b
        .access_chain(c.ptr_in_u32, None, c.gid_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_access), e))?;
    let gid_x = b
        .load(c.u32_ty, None, gid_x_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    let n_ptr = b
        .access_chain(c.ptr_pc_count, None, c.pc_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_length_access), e))?;
    let n_val = b
        .load(c.u32_ty, None, n_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_length_load), e))?;
    let in_bounds = b
        .u_less_than(c.bool_ty, None, gid_x, n_val)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let (load_lbl, merge_lbl) = (b.id(), b.id());
    b.selection_merge(merge_lbl, SelectionControl::NONE)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(in_bounds, load_lbl, merge_lbl, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(load_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let x_ptr = b
        .access_chain(ptr_elem, None, x_buf, [c0_u32, gid_x])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_access), e))?;
    let x_val = b
        .load(c.f32_ty, None, x_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    b.store(acc_var, x_val, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.branch(merge_lbl)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(merge_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    Ok(())
}

fn finish_spirv_module(
    mut b: Builder,
    func: u32,
    interface: &[u32],
    kernel: &GpuKernelSpec,
) -> Result<Vec<u32>, String> {
    b.ret()
        .map_err(|e| format!(prpl_diag::error_text!(spirv_return), e))?;
    b.end_function()
        .map_err(|e| format!(prpl_diag::error_text!(spirv_end_function), e))?;
    b.entry_point(ExecutionModel::GLCompute, func, &kernel.name, interface);
    b.execution_mode(func, ExecutionMode::LocalSize, [kernel.local_size_x, 1, 1]);
    let words = b.module().assemble();
    validate_spirv_words(&words)?;
    Ok(words)
}

fn emit_loop_header_gt0(
    b: &mut Builder,
    c: &CommonIds,
    c0_u32: u32,
    var: u32,
) -> Result<(u32, u32, u32, u32), String> {
    let (hdr, body, cont, done) = (b.id(), b.id(), b.id(), b.id());
    b.branch(hdr)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(hdr))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let cur = b
        .load(c.u32_ty, None, var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_length_load), e))?;
    let gt_zero = b
        .u_greater_than(c.bool_ty, None, cur, c0_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    b.loop_merge(done, cont, LoopControl::NONE, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(gt_zero, body, done, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(body))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    Ok((hdr, cont, done, cur))
}

fn emit_loop_shr1_tail(
    b: &mut Builder,
    c: &CommonIds,
    c1_u32: u32,
    var: u32,
    cur: u32,
    lbls: [u32; 3],
) -> Result<(), String> {
    let [hdr, cont, done] = lbls;
    b.branch(cont)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(cont))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let next = b
        .shift_right_logical(c.u32_ty, None, cur, c1_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    b.store(var, next, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.branch(hdr)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(done))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    Ok(())
}

fn emit_smem_add_peer(
    b: &mut Builder,
    c: &CommonIds,
    tid: u32,
    stride: u32,
    smem_ids: [u32; 3],
) -> Result<(), String> {
    let [smem, ptr_wg_f32, my_smem] = smem_ids;
    let active = b
        .u_less_than(c.bool_ty, None, tid, stride)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let (add_lbl, after_add) = (b.id(), b.id());
    b.selection_merge(after_add, SelectionControl::NONE)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(active, add_lbl, after_add, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(add_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let peer_idx = b
        .i_add(c.u32_ty, None, tid, stride)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_iadd), e))?;
    let peer_ptr = b
        .access_chain(ptr_wg_f32, None, smem, [peer_idx])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_access), e))?;
    let cur = b
        .load(c.f32_ty, None, my_smem, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let peer = b
        .load(c.f32_ty, None, peer_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let sum = b
        .f_add(c.f32_ty, None, cur, peer)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fadd), e))?;
    b.store(my_smem, sum, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.branch(after_add)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(after_add))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    Ok(())
}

fn emit_workgroup_tree_loop(
    b: &mut Builder,
    c: &CommonIds,
    consts: [u32; 4],
    vars: [u32; 5],
) -> Result<(), String> {
    let [c0_u32, c1_u32, c_scope_wg, c_sem_wg] = consts;
    let [tid, stride_var, smem, ptr_wg_f32, my_smem] = vars;
    let (hdr, cont, done, stride) = emit_loop_header_gt0(b, c, c0_u32, stride_var)?;
    emit_smem_add_peer(b, c, tid, stride, [smem, ptr_wg_f32, my_smem])?;
    b.control_barrier(c_scope_wg, c_scope_wg, c_sem_wg)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    emit_loop_shr1_tail(b, c, c1_u32, stride_var, stride, [hdr, cont, done])
}

fn emit_write_block_sum(
    b: &mut Builder,
    c: &CommonIds,
    c0_u32: u32,
    ids: [u32; 6],
) -> Result<(), String> {
    let [tid, wid_var, smem, ptr_wg_f32, y_buf, ptr_ssbo] = ids;
    let is0 = b
        .i_equal(c.bool_ty, None, tid, c0_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let (wr_lbl, end_lbl) = (b.id(), b.id());
    b.selection_merge(end_lbl, SelectionControl::NONE)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(is0, wr_lbl, end_lbl, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(wr_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let wid_ptr = b
        .access_chain(c.ptr_in_u32, None, wid_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_access), e))?;
    let bid = b
        .load(c.u32_ty, None, wid_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    let s0_ptr = b
        .access_chain(ptr_wg_f32, None, smem, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_access), e))?;
    let final_sum = b
        .load(c.f32_ty, None, s0_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let y_ptr = b
        .access_chain(ptr_ssbo, None, y_buf, [c0_u32, bid])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_access), e))?;
    b.store(y_ptr, final_sum, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_store), e))?;
    b.branch(end_lbl)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(end_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    Ok(())
}

pub(crate) fn emit_reduce_sum_f32_spirv(
    mut b: Builder,
    c: &CommonIds,
    c0_u32: u32,
    c1_u32: u32,
    kernel: &GpuKernelSpec,
) -> Result<Vec<u32>, String> {
    let wg = kernel.local_size_x;
    if !wg.is_power_of_two() {
        return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
    }
    let (x_buf, y_buf, ptr_ssbo) = declare_ssbo_pair(&mut b, c.f32_ty, 4);
    let lid_var = declare_builtin_v3u32(&mut b, c.u32_ty, BuiltIn::LocalInvocationId);
    let wid_var = declare_builtin_v3u32(&mut b, c.u32_ty, BuiltIn::WorkgroupId);
    let (smem, ptr_wg_f32) = declare_workgroup_f32_array(&mut b, c, wg);
    let ptr_fn_f32 = b.type_pointer(None, StorageClass::Function, c.f32_ty);
    let ptr_local_u32 = b.type_pointer(None, StorageClass::Function, c.u32_ty);
    let zero_f32 = b.constant_bit32(c.f32_ty, 0);
    let c_half = b.constant_bit32(c.u32_ty, wg >> 1);
    let c_scope_wg = b.constant_bit32(c.u32_ty, Scope::Workgroup as u32);
    let c_sem_wg = b.constant_bit32(
        c.u32_ty,
        (MemorySemantics::ACQUIRE_RELEASE | MemorySemantics::WORKGROUP_MEMORY).bits(),
    );

    let func = b
        .begin_function(c.void, None, FunctionControl::NONE, c.fn_ty)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_function), e))?;
    b.begin_block(None)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_block), e))?;
    let acc_var = b.variable(ptr_fn_f32, None, StorageClass::Function, None);
    let stride_var = b.variable(ptr_local_u32, None, StorageClass::Function, None);
    b.store(acc_var, zero_f32, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.store(stride_var, c_half, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;

    emit_conditional_load_x(&mut b, c, c0_u32, x_buf, ptr_ssbo, acc_var)?;
    let lid_ptr = b
        .access_chain(c.ptr_in_u32, None, lid_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_access), e))?;
    let tid = b
        .load(c.u32_ty, None, lid_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    let init_val = b
        .load(c.f32_ty, None, acc_var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let my_smem = b
        .access_chain(ptr_wg_f32, None, smem, [tid])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_access), e))?;
    b.store(my_smem, init_val, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.control_barrier(c_scope_wg, c_scope_wg, c_sem_wg)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;

    emit_workgroup_tree_loop(
        &mut b,
        c,
        [c0_u32, c1_u32, c_scope_wg, c_sem_wg],
        [tid, stride_var, smem, ptr_wg_f32, my_smem],
    )?;
    emit_write_block_sum(
        &mut b,
        c,
        c0_u32,
        [tid, wid_var, smem, ptr_wg_f32, y_buf, ptr_ssbo],
    )?;

    finish_spirv_module(b, func, &[c.gid_var, lid_var, wid_var], kernel)
}

fn emit_subgroup_shuffle_loop(
    b: &mut Builder,
    c: &CommonIds,
    consts: [u32; 3],
    vars: [u32; 2],
) -> Result<(), String> {
    let [c0_u32, c1_u32, c_scope_sg] = consts;
    let [acc_var, off_var] = vars;
    let (hdr, cont, done, off) = emit_loop_header_gt0(b, c, c0_u32, off_var)?;
    let cur = b
        .load(c.f32_ty, None, acc_var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let peer = b
        .group_non_uniform_shuffle_xor(c.f32_ty, None, c_scope_sg, cur, off)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    let sum = b
        .f_add(c.f32_ty, None, cur, peer)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fadd), e))?;
    b.store(acc_var, sum, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    emit_loop_shr1_tail(b, c, c1_u32, off_var, off, [hdr, cont, done])
}

fn emit_subgroup_store_partial(
    b: &mut Builder,
    c: &CommonIds,
    consts: [u32; 3],
    vars: [u32; 5],
) -> Result<(), String> {
    let [c0_u32, c_scope_wg, c_sem_wg] = consts;
    let [sg_lane_var, sg_id_var, acc_var, wsum, ptr_wg_f32] = vars;
    let lane = b
        .load(c.u32_ty, None, sg_lane_var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    let is_lane0 = b
        .i_equal(c.bool_ty, None, lane, c0_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let (st_lbl, after_st) = (b.id(), b.id());
    b.selection_merge(after_st, SelectionControl::NONE)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(is_lane0, st_lbl, after_st, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(st_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let sg_id = b
        .load(c.u32_ty, None, sg_id_var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    let w_ptr = b
        .access_chain(ptr_wg_f32, None, wsum, [sg_id])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_access), e))?;
    let sg_sum = b
        .load(c.f32_ty, None, acc_var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    b.store(w_ptr, sg_sum, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.branch(after_st)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(after_st))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    b.control_barrier(c_scope_wg, c_scope_wg, c_sem_wg)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    Ok(())
}

fn emit_loop_inc_tail(
    b: &mut Builder,
    c: &CommonIds,
    c1_u32: u32,
    var: u32,
    cur: u32,
    lbls: [u32; 3],
) -> Result<(), String> {
    let [hdr, cont, done] = lbls;
    b.branch(cont)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(cont))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let next = b
        .i_add(c.u32_ty, None, cur, c1_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_iadd), e))?;
    b.store(var, next, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.branch(hdr)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(done))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    Ok(())
}

fn emit_subgroup_sum_loop(
    b: &mut Builder,
    c: &CommonIds,
    c1_u32: u32,
    num_sg: u32,
    ids: [u32; 4],
) -> Result<(), String> {
    let [idx_var, wsum, ptr_wg_f32, y_ptr] = ids;
    let (w_hdr, w_body, w_cont, w_done) = (b.id(), b.id(), b.id(), b.id());
    b.branch(w_hdr)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(w_hdr))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let w_idx = b
        .load(c.u32_ty, None, idx_var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_length_load), e))?;
    let w_has_more = b
        .u_less_than(c.bool_ty, None, w_idx, num_sg)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    b.loop_merge(w_done, w_cont, LoopControl::NONE, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(w_has_more, w_body, w_done, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(w_body))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let ws_ptr = b
        .access_chain(ptr_wg_f32, None, wsum, [w_idx])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_access), e))?;
    let ws_val = b
        .load(c.f32_ty, None, ws_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_x_load), e))?;
    let cur_tot = b
        .load(c.f32_ty, None, y_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_load), e))?;
    let new_tot = b
        .f_add(c.f32_ty, None, cur_tot, ws_val)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fadd), e))?;
    b.store(y_ptr, new_tot, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_store), e))?;
    emit_loop_inc_tail(b, c, c1_u32, idx_var, w_idx, [w_hdr, w_cont, w_done])
}

fn emit_subgroup_count_and_dest(
    b: &mut Builder,
    c: &CommonIds,
    consts: [u32; 3],
    ids: [u32; 4],
) -> Result<(u32, u32), String> {
    let [c0_u32, c1_u32, c_wg] = consts;
    let [sg_size, wid_var, y_buf, ptr_ssbo] = ids;
    let sg_m1 = b
        .i_sub(c.u32_ty, None, sg_size, c1_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    let wg_num = b
        .i_add(c.u32_ty, None, c_wg, sg_m1)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_iadd), e))?;
    let num_sg = b
        .u_div(c.u32_ty, None, wg_num, sg_size)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    let wid_ptr = b
        .access_chain(c.ptr_in_u32, None, wid_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_access), e))?;
    let bid = b
        .load(c.u32_ty, None, wid_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    let y_ptr = b
        .access_chain(ptr_ssbo, None, y_buf, [c0_u32, bid])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_access), e))?;
    Ok((num_sg, y_ptr))
}

fn emit_subgroup_finalize(
    b: &mut Builder,
    c: &CommonIds,
    consts: [u32; 4],
    ids: [u32; 8],
) -> Result<(), String> {
    let [c0_u32, c1_u32, zero_f32, c_wg] = consts;
    let [
        tid,
        sg_size,
        wid_var,
        wsum,
        ptr_wg_f32,
        y_buf,
        ptr_ssbo,
        idx_var,
    ] = ids;
    let is_t0 = b
        .i_equal(c.bool_ty, None, tid, c0_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_bounds_compare), e))?;
    let (t0_lbl, end_lbl) = (b.id(), b.id());
    b.selection_merge(end_lbl, SelectionControl::NONE)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_selection_merge), e))?;
    b.branch_conditional(is_t0, t0_lbl, end_lbl, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_conditional), e))?;
    b.begin_block(Some(t0_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_body_block), e))?;
    let (num_sg, y_ptr) = emit_subgroup_count_and_dest(
        b,
        c,
        [c0_u32, c1_u32, c_wg],
        [sg_size, wid_var, y_buf, ptr_ssbo],
    )?;
    b.store(idx_var, c0_u32, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;
    b.store(y_ptr, zero_f32, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_y_store), e))?;
    emit_subgroup_sum_loop(b, c, c1_u32, num_sg, [idx_var, wsum, ptr_wg_f32, y_ptr])?;
    b.branch(end_lbl)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_branch_merge), e))?;
    b.begin_block(Some(end_lbl))
        .map_err(|e| format!(prpl_diag::error_text!(spirv_merge_block), e))?;
    Ok(())
}

pub(crate) fn emit_warp_reduce_sum_f32_spirv(
    mut b: Builder,
    c: &CommonIds,
    c0_u32: u32,
    c1_u32: u32,
    kernel: &GpuKernelSpec,
) -> Result<Vec<u32>, String> {
    let wg = kernel.local_size_x;
    if wg < 32 || !wg.is_power_of_two() {
        return Err(prpl_diag::error_text!(invalid_kernel).to_owned());
    }
    let (x_buf, y_buf, ptr_ssbo) = declare_ssbo_pair(&mut b, c.f32_ty, 4);
    let lid_var = declare_builtin_v3u32(&mut b, c.u32_ty, BuiltIn::LocalInvocationId);
    let wid_var = declare_builtin_v3u32(&mut b, c.u32_ty, BuiltIn::WorkgroupId);
    let sg_lane_var = declare_builtin_u32(&mut b, c.u32_ty, BuiltIn::SubgroupLocalInvocationId);
    let sg_id_var = declare_builtin_u32(&mut b, c.u32_ty, BuiltIn::SubgroupId);
    let sg_size_var = declare_builtin_u32(&mut b, c.u32_ty, BuiltIn::SubgroupSize);
    let (wsum, ptr_wg_f32) = declare_workgroup_f32_array(&mut b, c, 32);
    let ptr_fn_f32 = b.type_pointer(None, StorageClass::Function, c.f32_ty);
    let ptr_local_u32 = b.type_pointer(None, StorageClass::Function, c.u32_ty);
    let zero_f32 = b.constant_bit32(c.f32_ty, 0);
    let c_wg = b.constant_bit32(c.u32_ty, wg);
    let c_scope_wg = b.constant_bit32(c.u32_ty, Scope::Workgroup as u32);
    let c_subgroup_scope = b.constant_bit32(c.u32_ty, Scope::Subgroup as u32);
    let c_sem_wg = b.constant_bit32(
        c.u32_ty,
        (MemorySemantics::ACQUIRE_RELEASE | MemorySemantics::WORKGROUP_MEMORY).bits(),
    );

    let func = b
        .begin_function(c.void, None, FunctionControl::NONE, c.fn_ty)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_function), e))?;
    b.begin_block(None)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_begin_block), e))?;
    let acc_var = b.variable(ptr_fn_f32, None, StorageClass::Function, None);
    let off_var = b.variable(ptr_local_u32, None, StorageClass::Function, None);
    let idx_var = b.variable(ptr_local_u32, None, StorageClass::Function, None);
    b.store(acc_var, zero_f32, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;

    emit_conditional_load_x(&mut b, c, c0_u32, x_buf, ptr_ssbo, acc_var)?;
    let sg_size = b
        .load(c.u32_ty, None, sg_size_var, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_length_load), e))?;
    let init_off = b
        .shift_right_logical(c.u32_ty, None, sg_size, c1_u32)
        .map_err(|e| format!(prpl_diag::error_text!(spirv_fbinop), e))?;
    b.store(off_var, init_off, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_store), e))?;

    emit_subgroup_shuffle_loop(
        &mut b,
        c,
        [c0_u32, c1_u32, c_subgroup_scope],
        [acc_var, off_var],
    )?;
    emit_subgroup_store_partial(
        &mut b,
        c,
        [c0_u32, c_scope_wg, c_sem_wg],
        [sg_lane_var, sg_id_var, acc_var, wsum, ptr_wg_f32],
    )?;

    let lid_ptr = b
        .access_chain(c.ptr_in_u32, None, lid_var, [c0_u32])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_access), e))?;
    let tid = b
        .load(c.u32_ty, None, lid_ptr, None, [])
        .map_err(|e| format!(prpl_diag::error_text!(spirv_gid_load), e))?;
    emit_subgroup_finalize(
        &mut b,
        c,
        [c0_u32, c1_u32, zero_f32, c_wg],
        [
            tid, sg_size, wid_var, wsum, ptr_wg_f32, y_buf, ptr_ssbo, idx_var,
        ],
    )?;

    finish_spirv_module(
        b,
        func,
        &[
            c.gid_var,
            lid_var,
            wid_var,
            sg_lane_var,
            sg_id_var,
            sg_size_var,
        ],
        kernel,
    )
}

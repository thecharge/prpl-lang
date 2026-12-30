//! Pure-MIT ISO C11 standard-module runtime (`Task 6.9`):
//! JSON parser, validation limits, physical unit parser, `std/bits`, `std/board`,
//! `std/queue` (`Ring<T>`), `std/http`, `std/db`, and `std/testing` (`-Wall -Wextra -Werror`,
//! ASan/LSan/UBSan/TSan clean).

use super::StdRuntimeFeatures;

// Keep a single copy of the complete public runtime while allowing unused sections to be skipped.
macro_rules! data_runtime {
    (
        $core:expr,
        $sci:expr,
        $frames:expr,
        $gpu:expr,
        $time:expr,
        $profile:expr,
        $tail:expr $(,)?
    ) => {
        /// Full data runtime, including frame operations and their dependencies.
        pub const PRPL_VAL_RUNTIME_PART4A: &str =
            concat!($core, $sci, $frames, $gpu, $time, $profile, $tail);

        const CORE_DATA: &str = $core;
        const SCI_DATA: &str = $sci;
        const GPU_DATA: &str = $gpu;
        const TIME_DATA: &str = $time;
        const TAIL_DATA: &str = $tail;
    };
}

data_runtime!(
    concat!(
        include_str!("../../c_src/range_i64.c"),
        "\n",
        include_str!("../../../../runtime/c11/prpl_board_core.h"),
        include_str!("../../c_src/board_values.c"),
        include_str!("../../c_src/board_storage.c"),
        include_str!("../../c_src/board_map.c"),
        include_str!("../../c_src/arena_scope.c"),
        include_str!("../../c_src/promote.c"),
        include_str!("../../c_src/json_decimal.c"),
        "\n",
        include_str!("../../c_src/std_data.c"),
        include_str!("../../c_src/std_bits.c"),
    ),
    concat!(
        include_str!("../../c_src/std_math.c"),
        include_str!("../../c_src/std_math_ext.c"),
        include_str!("../../c_src/std_num.c"),
        include_str!("../../c_src/std_fft.c"),
        include_str!("../../c_src/std_signal.c"),
        include_str!("../../c_src/std_inference.c"),
        include_str!("../../c_src/std_interpolate.c"),
        include_str!("../../c_src/std_linalg.c"),
        include_str!("../../c_src/std_spectral.c"),
        include_str!("../../c_src/std_sparse.c"),
        include_str!("../../c_src/std_grid.c"),
        include_str!("../../c_src/std_spatial.c"),
        include_str!("../../c_src/std_ndimage.c"),
        include_str!("../../c_src/std_array_ops.c"),
        include_str!("../../c_src/std_array_reduce.c"),
        include_str!("../../c_src/std_array_order.c"),
        include_str!("../../c_src/std_array_product.c"),
        include_str!("../../c_src/std_array_npy.c"),
        include_str!("../../c_src/std_array_sq8.c"),
    ),
    concat!(
        include_str!("../../c_src/std_frame.c"),
        include_str!("../../c_src/std_frame_fixed.c"),
        include_str!("../../c_src/std_frame_order.c"),
        include_str!("../../c_src/std_frame_group.c"),
        include_str!("../../c_src/std_frame_join.c"),
        include_str!("../../c_src/std_frame_csv.c"),
        include_str!("../../c_src/std_frame_convert.c"),
        include_str!("../../c_src/std_frame_reshape.c"),
        include_str!("../../c_src/std_frame_rolling.c"),
        include_str!("../../c_src/std_frame_parquet.c"),
        include_str!("../../c_src/std_frame_parquet_read.c"),
    ),
    concat!(
        include_str!("../../c_src/gpu_stage.c"),
        include_str!("../../c_src/gpu_cuda.c"),
        include_str!("../../c_src/gpu_hip.c"),
        include_str!("../../c_src/gpu_vulkan.c"),
        include_str!("../../c_src/std_gpu.c"),
    ),
    concat!(
        include_str!("../../c_src/std_time.c"),
        include_str!("../../c_src/time_ntp.c"),
        include_str!("../../c_src/time_wall.c"),
        include_str!("../../c_src/time_civil.c"),
        include_str!("../../c_src/time_zones.c"),
        include_str!("../../c_src/time_pattern.c"),
    ),
    include_str!("../../c_src/std_frame_profile.c"),
    concat!(
        include_str!("../../c_src/iso_registry.c"),
        include_str!("../../c_src/std_iso.c"),
        include_str!("../../c_src/iso_parts.c"),
        include_str!("../../c_src/iso_address.c"),
        include_str!("../../c_src/iso_version.c"),
        include_str!("../../c_src/iso_formats.c"),
        include_str!("../../c_src/set_index.c"),
        include_str!("../../c_src/std_collections.c"),
        include_str!("../../c_src/std_bytes_buf.c"),
        include_str!("../../c_src/std_crypto.c"),
        include_str!("../../c_src/std_encoding.c"),
        include_str!("../../c_src/std_aes_gcm.c"),
        include_str!("../../c_src/std_curve25519.c"),
        include_str!("../../c_src/std_crypto_ext.c"),
        include_str!("../../c_src/std_cert.c"),
        include_str!("../../c_src/std_compress.c"),
        include_str!("../../c_src/std_iso_ext.c"),
        include_str!("../../c_src/std_ui.c"),
        include_str!("../../c_src/std_protocols_device.c"),
        include_str!("../../c_src/std_protocols_net.c"),
        include_str!("../../c_src/std_rpc.c"),
        include_str!("../../c_src/std_jwt_paseto.c"),
        include_str!("../../c_src/std_pqc.c"),
        include_str!("../../c_src/std_pqc_slh.c"),
        include_str!("../../c_src/board_dispatch.c"),
        "\n",
        include_str!("../../c_src/table_encode.c"),
        include_str!("../../c_src/table_decode.c"),
        include_str!("../../c_src/host_files.c"),
        include_str!("../../c_src/record_ranges.c")
    ),
);

pub(super) fn emit(out: &mut String, features: StdRuntimeFeatures) {
    // Plot uses frames even when the program does not import std/frame directly.
    if features.has(StdRuntimeFeatures::FRAME) || features.has(StdRuntimeFeatures::PLOT) {
        out.push_str(PRPL_VAL_RUNTIME_PART4A);
    } else if features.has(StdRuntimeFeatures::DATA) {
        out.push_str(CORE_DATA);
        if features.has(StdRuntimeFeatures::SCI)
            || features.has(StdRuntimeFeatures::INTEGRATE)
            || features.has(StdRuntimeFeatures::OPTIMIZE)
        {
            out.push_str(SCI_DATA);
        }
        if features.has(StdRuntimeFeatures::GPU) {
            out.push_str(GPU_DATA);
        }
        out.push_str(TIME_DATA);
        out.push_str(TAIL_DATA);
    }
}

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;

//! Pure-MIT ISO C11 standard-module runtime (`Task 6.9`):
//! JSON parser, validation limits, physical unit parser, `std/bits`, `std/board`,
//! `std/queue` (`Ring<T>`), `std/http`, `std/db`, and `std/testing` (`-Wall -Wextra -Werror`,
//! ASan/LSan/UBSan/TSan clean).

use super::StdRuntimeFeatures;

impl StdRuntimeFeatures {
    /// Include `std/time` wall/civil/NTP/pattern runtime helpers.
    pub const TIME: u32 = 1 << 17;
    /// Include `std/crypto`, `std/encoding`, `std/aes_gcm`, `std/curve25519`, `std/cert`, and `std/jwt`/`std/paseto`.
    pub const CRYPTO: u32 = 1 << 18;
    /// Include `std/pqc` ML-KEM / ML-DSA / SLH-DSA post-quantum cryptography.
    pub const PQC: u32 = 1 << 19;
    /// Include `std/compress` (CRC32, gzip, zstd).
    pub const COMPRESS: u32 = 1 << 20;
    /// Include `std/ui` terminal layout/rendering helpers.
    pub const UI: u32 = 1 << 21;
    /// Include `std/ble`, `std/wifi`, `std/mqtt`, `std/coap`, `std/quic`, `std/grpc`, and `std/rpc`.
    pub const PROTOCOLS: u32 = 1 << 22;
    /// Include `libyaml` YAML codec for `std/data` YAML parsing.
    pub const YAML: u32 = 1 << 23;
    /// Include `std/bits` bitwise/carry/count runtime helpers (`std_bits.c`).
    pub const BITS: u32 = 1 << 24;
    /// Include `std/path` path normalization/join runtime helpers (`std_path.c`).
    pub const PATH: u32 = 1 << 25;
    /// Include async fiber reactor (`async_reactor.c`).
    pub const REACTOR: u32 = 1 << 26;
    /// Include `OTel` runtime types and Part 4B core (`std/os`, `std/net`, `std/probe`, `std/fixed`, `std/system`).
    pub const SYSTEM: u32 = 1 << 27;
    /// Include SHA-256 file/text digest helpers (`file_digest.c`).
    pub const FILE_DIGEST: u32 = 1 << 28;
}

// Keep a single copy of the complete public runtime while allowing unused sections to be skipped.
macro_rules! data_runtime {
    (
        $core:expr,
        $bits:expr,
        $sci:expr,
        $frames:expr,
        $gpu:expr,
        $time:expr,
        $profile:expr,
        $iso_head:expr,
        $collections:expr,
        $crypto_core:expr,
        $compress:expr,
        $iso_ext:expr,
        $ui:expr,
        $protocols:expr,
        $jwt:expr,
        $pqc:expr,
        $tail_core:expr $(,)?
    ) => {
        /// Full data runtime, including frame operations and their dependencies.
        pub const PRPL_VAL_RUNTIME_PART4A: &str = concat!(
            $core,
            $bits,
            $sci,
            $frames,
            $gpu,
            $time,
            $profile,
            $iso_head,
            $collections,
            $crypto_core,
            $compress,
            $iso_ext,
            $ui,
            $protocols,
            $jwt,
            $pqc,
            $tail_core,
        );

        const CORE_DATA: &str = $core;
        const BITS_DATA: &str = $bits;
        const SCI_DATA: &str = $sci;
        const GPU_DATA: &str = $gpu;
        const TIME_DATA: &str = $time;
        const ISO_HEAD_DATA: &str = $iso_head;
        const COLLECTIONS_DATA: &str = $collections;
        const CRYPTO_CORE_DATA: &str = $crypto_core;
        const COMPRESS_DATA: &str = $compress;
        const ISO_EXT_DATA: &str = $iso_ext;
        const UI_DATA: &str = $ui;
        const PROTOCOLS_DATA: &str = $protocols;
        const JWT_DATA: &str = $jwt;
        const PQC_DATA: &str = $pqc;
        const TAIL_CORE_DATA: &str = $tail_core;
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
        include_str!("../../c_src/simd_scan.c"),
        "\n",
        include_str!("../../c_src/std_data.c"),
    ),
    include_str!("../../c_src/std_bits.c"),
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
    ),
    concat!(
        include_str!("../../c_src/set_index.c"),
        include_str!("../../c_src/std_collections.c"),
        include_str!("../../c_src/std_bytes_buf.c"),
    ),
    concat!(
        include_str!("../../c_src/std_crypto.c"),
        include_str!("../../c_src/std_encoding.c"),
        include_str!("../../c_src/std_aes_gcm.c"),
        include_str!("../../c_src/std_curve25519.c"),
        include_str!("../../c_src/std_crypto_ext.c"),
        include_str!("../../c_src/std_cert.c"),
    ),
    include_str!("../../c_src/std_compress.c"),
    include_str!("../../c_src/std_iso_ext.c"),
    include_str!("../../c_src/std_ui.c"),
    concat!(
        include_str!("../../c_src/std_protocols_device.c"),
        include_str!("../../c_src/std_protocols_net.c"),
        include_str!("../../c_src/std_rpc.c"),
    ),
    include_str!("../../c_src/std_jwt_paseto.c"),
    concat!(
        include_str!("../../c_src/std_pqc.c"),
        include_str!("../../c_src/std_pqc_slh.c"),
    ),
    concat!(
        include_str!("../../c_src/board_dispatch.c"),
        "\n",
        include_str!("../../c_src/table_encode.c"),
        include_str!("../../c_src/table_decode.c"),
        include_str!("../../c_src/host_files.c"),
        include_str!("../../c_src/record_ranges.c")
    ),
);

const PV_TEXT_COPY_N_SHIM: &str = "#if !defined(PRPL_EMBEDDED_NO_STD)\n\
static prpl_val_t pv_text_copy_n(const uint8_t *p, size_t n) {\n\
    char *s = (char *)prpl_rt_alloc(n + 1u);\n\
    if (n > 0u && p) { memcpy(s, p, n); }\n\
    s[n] = '\\0';\n\
    return pv_text_n(s, n);\n\
}\n\
#endif\n";

fn emit_tail_sections(out: &mut String, features: StdRuntimeFeatures) {
    let need_iso = features.has(StdRuntimeFeatures::REGISTRY);
    let need_crypto = features.has(StdRuntimeFeatures::CRYPTO)
        || features.has(StdRuntimeFeatures::PQC)
        || features.has(StdRuntimeFeatures::DB)
        || features.has(StdRuntimeFeatures::STAGE_RPC)
        || features.has(StdRuntimeFeatures::HTTP)
        || features.has(StdRuntimeFeatures::PROTOCOLS)
        || features.has(StdRuntimeFeatures::COMPRESS);
    let need_compress = features.has(StdRuntimeFeatures::COMPRESS)
        || features.has(StdRuntimeFeatures::PROTOCOLS)
        || features.has(StdRuntimeFeatures::HTTP);
    let sections = [
        (need_iso, ISO_HEAD_DATA),
        (true, COLLECTIONS_DATA),
        (need_crypto, CRYPTO_CORE_DATA),
        (need_compress, COMPRESS_DATA),
        (need_iso, ISO_EXT_DATA),
        (features.has(StdRuntimeFeatures::UI), UI_DATA),
        (features.has(StdRuntimeFeatures::PROTOCOLS), PROTOCOLS_DATA),
        (
            need_crypto && !features.has(StdRuntimeFeatures::PROTOCOLS),
            PV_TEXT_COPY_N_SHIM,
        ),
        (need_crypto, JWT_DATA),
        (features.has(StdRuntimeFeatures::PQC), PQC_DATA),
        (true, TAIL_CORE_DATA),
    ];
    for (enabled, chunk) in sections {
        if enabled {
            out.push_str(chunk);
        }
    }
}

pub(super) fn emit(out: &mut String, features: StdRuntimeFeatures) {
    // Plot uses frames even when the program does not import std/frame directly.
    if features.has(StdRuntimeFeatures::FRAME) || features.has(StdRuntimeFeatures::PLOT) {
        out.push_str(PRPL_VAL_RUNTIME_PART4A);
        return;
    }
    if !features.has(StdRuntimeFeatures::DATA) {
        if features.has(StdRuntimeFeatures::BITS) {
            out.push_str(BITS_DATA);
        }
        return;
    }
    out.push_str(CORE_DATA);
    out.push_str(BITS_DATA);
    if features.has(StdRuntimeFeatures::SCI)
        || features.has(StdRuntimeFeatures::INTEGRATE)
        || features.has(StdRuntimeFeatures::OPTIMIZE)
    {
        out.push_str(SCI_DATA);
    }
    if features.has(StdRuntimeFeatures::GPU) {
        out.push_str(GPU_DATA);
    }
    if features.has(StdRuntimeFeatures::TIME) || features.has(StdRuntimeFeatures::ZONES) {
        out.push_str(TIME_DATA);
    }
    emit_tail_sections(out, features);
}

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;

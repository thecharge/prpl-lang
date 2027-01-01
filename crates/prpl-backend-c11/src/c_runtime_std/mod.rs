//! Standard-library and telemetry extensions for the pure-MIT ISO C11 runtime.

mod bpe;
mod data;
mod grep_exec;
mod integrate;
mod plot;
mod regex_fs;
mod registry;
mod system;
mod zones;

pub use data::PRPL_VAL_RUNTIME_PART4A;
pub use grep_exec::PRPL_VAL_RUNTIME_PART4D;
pub use regex_fs::{
    PRPL_VAL_RUNTIME_FILE_DIGEST, PRPL_VAL_RUNTIME_PART4C, PRPL_VAL_RUNTIME_REGEX_FS,
};
pub use system::{
    PRPL_VAL_RUNTIME_DB, PRPL_VAL_RUNTIME_OTEL_TYPES, PRPL_VAL_RUNTIME_PART4B,
    PRPL_VAL_RUNTIME_PART4B_CORE, PRPL_VAL_RUNTIME_PART4B_HTTP, PRPL_VAL_RUNTIME_PATH,
    PRPL_VAL_RUNTIME_REACTOR, PRPL_VAL_RUNTIME_STAGE_RPC,
};

/// Bitmask selecting which optional C11 stdlib runtime sections to emit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StdRuntimeFeatures(u32);

impl StdRuntimeFeatures {
    /// Include `std/json`, `std/data`, `std/csv`, `std/board`, and units/range helpers.
    pub const DATA: u32 = 1 << 0;
    /// Include `std/http`, TLS, epoll, and RESP server helpers.
    pub const HTTP: u32 = 1 << 1;
    /// Include checkpoint, `@stage` RPC, and `std/log` helpers.
    pub const STAGE_RPC: u32 = 1 << 2;
    /// Include `std/fs` and `std/regex` helpers.
    pub const REGEX_FS: u32 = 1 << 3;
    /// Include `std/grep` and `pv_std_regex` dispatch helpers.
    pub const GREP: u32 = 1 << 4;
    /// Include the reviewed country and currency tables.
    pub const REGISTRY: u32 = 1 << 5;
    /// Include pinned zone transitions for local time conversion.
    pub const ZONES: u32 = 1 << 6;
    /// Include the `PostgreSQL` and Redis clients for `std/db`.
    pub const DB: u32 = 1 << 7;

    /// Include byte-level tokenization and Unicode tables.
    pub const BPE: u32 = 1 << 8;

    /// Include the embedded quadrature and RK45 rules.
    pub const INTEGRATE: u32 = 1 << 9;

    /// Include the numerical optimizers.
    pub const OPTIMIZE: u32 = 1 << 10;

    /// Include scene builders, renderers and the HTML viewer.
    pub const PLOT: u32 = 1 << 11;

    /// Include native `std/sort` and `std/search` SIMD/radix/B-tree kernels.
    pub const SORT_SEARCH: u32 = 1 << 12;

    /// Include structural frames, grouping, file formats and frame profiling.
    pub const FRAME: u32 = 1 << 13;

    /// Include `std/graph` hypergraph and dual-orientation CSR runtime.
    pub const GRAPH: u32 = 1 << 14;

    /// Include `std/math`, `std/num`, `std/fft`, `std/linalg`, `std/array`, and scientific modules.
    pub const SCI: u32 = 1 << 15;

    /// Include `std/gpu` CUDA/HIP/Vulkan stage dispatch runtime.
    pub const GPU: u32 = 1 << 16;

    /// Construct a feature mask from raw flags.
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub(crate) const fn has(self, bit: u32) -> bool {
        (self.0 & bit) != 0
    }

    pub(crate) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[cfg(test)]
    pub(crate) const fn bits(self) -> u32 {
        self.0
    }
}

/// Append the full standard-library and `OTel` C11 runtime (part 4) to `out`.
pub fn push_c_runtime_std(out: &mut String) {
    out.push_str(PRPL_VAL_RUNTIME_OTEL_TYPES);
    registry::emit(out);
    zones::emit(out);
    out.push_str(PRPL_VAL_RUNTIME_PART4A);
    plot::emit(out);
    out.push_str(include_str!("../../c_src/std_optimize.c"));
    out.push_str(include_str!("../../c_src/std_sort.c"));
    out.push_str(include_str!("../../c_src/std_sort_dispatch.c"));
    out.push_str(include_str!("../../c_src/std_search.c"));
    out.push_str(include_str!("../../c_src/std_graph.c"));
    integrate::emit(out);
    bpe::emit(out);
    out.push_str(PRPL_VAL_RUNTIME_PART4B);
    out.push_str(PRPL_VAL_RUNTIME_PART4C);
    out.push_str(PRPL_VAL_RUNTIME_PART4D);
}

const PRPL_OTEL_STUBS: &str = "#ifndef PRPL_OTEL_STUBS_DEFINED\n\
#define PRPL_OTEL_STUBS_DEFINED 1\n\
typedef struct { bool active; } prpl_otel_span_t;\n\
static inline void prpl_otel_rt_init(void) {\n\
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n\
    (void)prpl_dispatch_depth;\n\
    (void)prpl_request_readers;\n\
    (void)prpl_in_maintenance;\n\
#endif\n\
}\n\
static inline void prpl_otel_rt_flush(void) {}\n\
static inline prpl_otel_span_t prpl_otel_span_enter(const char *name) {\n\
    (void)name;\n\
    prpl_otel_span_t sp = {false};\n\
    return sp;\n\
}\n\
static inline void prpl_otel_span_exit(prpl_otel_span_t *sp) { (void)sp; }\n\
static inline void prpl_otel_unwind_to(int target_depth, bool is_error) {\n\
    (void)target_depth;\n\
    (void)is_error;\n\
}\n\
static inline void prpl_otel_json_esc(const char *src, char *dst, size_t cap) {\n\
    size_t i = 0;\n\
    if (src && cap > 0u) {\n\
        while (src[i] && i + 1u < cap) { dst[i] = src[i]; ++i; }\n\
    }\n\
    if (cap > 0u) dst[i] = '\\0';\n\
}\n\
static inline void prpl_val_rt_reset_all(void) {\n\
#ifdef PRPL_EMBEDDED_NO_STD\n\
    prpl_owners = NULL;\n\
    prpl_owned_bytes = 0;\n\
#ifdef PRPL_HAS_ARENA_SCOPE\n\
    prpl_current_scope = NULL;\n\
    prpl_depth = prpl_read_depth = 0;\n\
    prpl_read_conflict = false;\n\
    prpl_isolated_board = NULL;\n\
#endif\n\
    g_prpl_live_bytes = 0;\n\
#endif\n\
}\n\
#endif\n";

const PRPL_STORAGE_TRACE_STUBS: &str = "#ifndef PRPL_EMBEDDED_NO_STD\n\
static bool prpl_trace_storage;\n\
static _Atomic uint64_t prpl_cow_writes, prpl_intern_writes, prpl_intern_hits;\n\
#endif\n";

const SYSTEM_IMPLIED_MASK: u32 = StdRuntimeFeatures::SYSTEM
    | StdRuntimeFeatures::REACTOR
    | StdRuntimeFeatures::HTTP
    | StdRuntimeFeatures::DB
    | StdRuntimeFeatures::STAGE_RPC
    | StdRuntimeFeatures::PROTOCOLS;

const DATA_IMPLIED_MASK: u32 = StdRuntimeFeatures::DATA
    | StdRuntimeFeatures::FRAME
    | StdRuntimeFeatures::PLOT
    | StdRuntimeFeatures::BPE
    | StdRuntimeFeatures::INTEGRATE
    | StdRuntimeFeatures::OPTIMIZE
    | StdRuntimeFeatures::CRYPTO
    | StdRuntimeFeatures::PQC
    | StdRuntimeFeatures::COMPRESS
    | StdRuntimeFeatures::UI
    | StdRuntimeFeatures::SCI
    | StdRuntimeFeatures::GPU
    | StdRuntimeFeatures::TIME
    | StdRuntimeFeatures::ZONES
    | StdRuntimeFeatures::REGISTRY;

fn needs_system_runtime(features: StdRuntimeFeatures) -> bool {
    (features.0 & SYSTEM_IMPLIED_MASK) != 0
}

fn needs_data_runtime(features: StdRuntimeFeatures, need_system: bool, need_reactor: bool) -> bool {
    (features.0 & DATA_IMPLIED_MASK) != 0 || need_system || need_reactor
}

fn emit_optional_data_modules(out: &mut String, features: StdRuntimeFeatures) {
    if features.has(StdRuntimeFeatures::REGISTRY) {
        registry::emit(out);
    }
    if features.has(StdRuntimeFeatures::ZONES) {
        zones::emit(out);
    }
    data::emit(out, features);
    if features.has(StdRuntimeFeatures::PLOT) {
        plot::emit(out);
    }
    if features.has(StdRuntimeFeatures::OPTIMIZE) {
        out.push_str(include_str!("../../c_src/std_optimize.c"));
    }
    if features.has(StdRuntimeFeatures::SORT_SEARCH) {
        out.push_str(include_str!("../../c_src/std_sort.c"));
        out.push_str(include_str!("../../c_src/std_sort_dispatch.c"));
        out.push_str(include_str!("../../c_src/std_search.c"));
    }
    if features.has(StdRuntimeFeatures::GRAPH) {
        out.push_str(include_str!("../../c_src/std_graph.c"));
    }
    if features.has(StdRuntimeFeatures::INTEGRATE) {
        integrate::emit(out);
    }
    if features.has(StdRuntimeFeatures::BPE) {
        bpe::emit(out);
    }
}

fn emit_system_and_io_modules(out: &mut String, features: StdRuntimeFeatures) {
    let chunks = [
        (
            features.has(StdRuntimeFeatures::PATH),
            PRPL_VAL_RUNTIME_PATH,
        ),
        (
            features.has(StdRuntimeFeatures::REACTOR),
            PRPL_VAL_RUNTIME_REACTOR,
        ),
        (
            features.has(StdRuntimeFeatures::HTTP),
            PRPL_VAL_RUNTIME_PART4B_HTTP,
        ),
        (features.has(StdRuntimeFeatures::DB), PRPL_VAL_RUNTIME_DB),
        (
            features.has(StdRuntimeFeatures::SYSTEM),
            PRPL_VAL_RUNTIME_PART4B_CORE,
        ),
        (
            features.has(StdRuntimeFeatures::STAGE_RPC),
            PRPL_VAL_RUNTIME_STAGE_RPC,
        ),
        (
            features.has(StdRuntimeFeatures::FILE_DIGEST),
            PRPL_VAL_RUNTIME_FILE_DIGEST,
        ),
        (
            features.has(StdRuntimeFeatures::REGEX_FS),
            PRPL_VAL_RUNTIME_REGEX_FS,
        ),
        (
            features.has(StdRuntimeFeatures::GREP),
            PRPL_VAL_RUNTIME_PART4D,
        ),
    ];
    for (enabled, chunk) in chunks {
        if enabled {
            out.push_str(chunk);
        }
    }
}

/// Append only the standard-library C11 runtime sections required by `features`.
pub fn push_c_runtime_std_for(out: &mut String, features: StdRuntimeFeatures) {
    let need_system = needs_system_runtime(features);
    let need_reactor = features.has(StdRuntimeFeatures::REACTOR) || need_system;
    let need_path =
        features.has(StdRuntimeFeatures::PATH) || features.has(StdRuntimeFeatures::HTTP);
    let need_data = needs_data_runtime(features, need_system, need_reactor);
    let need_file_digest = features.has(StdRuntimeFeatures::FILE_DIGEST)
        || need_data
        || features.has(StdRuntimeFeatures::REGEX_FS);
    let mut bits = features.0;
    for (enabled, flag) in [
        (need_system, StdRuntimeFeatures::SYSTEM),
        (need_reactor, StdRuntimeFeatures::REACTOR),
        (need_path, StdRuntimeFeatures::PATH),
        (need_data, StdRuntimeFeatures::DATA),
        (need_file_digest, StdRuntimeFeatures::FILE_DIGEST),
    ] {
        if enabled {
            bits |= flag;
        }
    }
    let effective_features = StdRuntimeFeatures::from_bits(bits);

    if need_system || need_reactor {
        out.push_str(PRPL_VAL_RUNTIME_OTEL_TYPES);
    } else {
        out.push_str(PRPL_OTEL_STUBS);
        if need_data {
            out.push_str(PRPL_STORAGE_TRACE_STUBS);
        }
    }
    emit_optional_data_modules(out, effective_features);
    emit_system_and_io_modules(out, effective_features);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_runtime_preserves_dependencies_and_order_for_each_consumer() {
        use StdRuntimeFeatures as Flags;
        let mut empty = String::new();
        push_c_runtime_std_for(&mut empty, Flags::default());
        assert!(!empty.contains("pv_std_bits("));
        assert!(!empty.contains("pv_std_frame("));
        for mask in [
            Flags::FRAME,
            Flags::PLOT,
            Flags::DATA | Flags::FRAME | Flags::PLOT,
        ] {
            let mut selected = String::new();
            push_c_runtime_std_for(&mut selected, Flags::from_bits(mask));
            assert_eq!(selected.matches(PRPL_VAL_RUNTIME_PART4A).count(), 1);
            assert_eq!(
                selected.matches("static prpl_val_t pv_std_frame(").count(),
                1
            );
            assert_eq!(
                selected.matches("static double pv_frame_quartile(").count(),
                1
            );
        }
    }

    #[test]
    fn push_c_runtime_std_emits_full_runtime_sections() {
        let mut full = String::new();
        push_c_runtime_std(&mut full);
        assert!(full.contains("prpl_sort_radix"));
        assert_eq!(full.matches(PRPL_VAL_RUNTIME_PART4A).count(), 1);
        let search = "static inline int64_t prpl_usearch_lower_bound_i64(";
        assert_eq!(full.matches(search).count(), 1);
        for (flags, enabled) in [(0, false), (StdRuntimeFeatures::SORT_SEARCH, true)] {
            let mut selected = String::new();
            push_c_runtime_std_for(&mut selected, StdRuntimeFeatures::from_bits(flags));
            assert_eq!(selected.contains(search), enabled);
            assert_eq!(selected.contains("prpl_sort_radix"), enabled);
        }
        for (flags, enabled) in [(0, false), (StdRuntimeFeatures::GRAPH, true)] {
            let mut selected = String::new();
            push_c_runtime_std_for(&mut selected, StdRuntimeFeatures::from_bits(flags));
            assert_eq!(selected.contains("pv_std_graph("), enabled);
        }
        assert!(full.contains("prpl_board_"));
    }

    fn track2_c11_program(fpath_s: &str, sock_s: &str, der_hex: &str) -> String {
        let mut lines: Vec<String> = vec![
            "use `std/probe`",
            "use `std/cert`",
            "use `std/compress`",
            "use `std/ui`",
            "use `std/http`",
            "use `std/net`",
            "use `std/ble`",
            "use `std/wifi`",
            "use `std/mqtt`",
            "use `std/coap`",
            "use `std/quic`",
            "use `std/grpc`",
            "use `std/pqc`",
            "let s1 = probe.steps()",
            "let s2 = probe.steps()",
            "print(s2 > s1)",
            "print(probe.bytes() >= 0)",
        ]
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
        lines.push(format!(
            "print(cert.parse_der(`{der_hex}`).subject == `CN=c11.local`)"
        ));
        lines.extend(
            [
                "let z = compress.zstd_compress(`BBBBBBBBBBBBhello c11 zstd`)",
                "print(z.starts_with(`28b52ffd`))",
                "print(compress.zstd_decompress(z))",
                "print(ui.term_width() > 0 && ui.term_height() > 0)",
                "let boxn = ui.box_node(`C11`, [ui.row_node([ui.text_node(`X`), ui.text_node(`Y`)], 1)], true)",
                "print(ui.render(boxn).contains(`C11`) && ui.render(boxn).contains(`X Y`))",
            ]
            .into_iter()
            .map(ToOwned::to_owned),
        );
        lines.push(format!("let hf = http.file(`{fpath_s}`)"));
        lines.extend(
            [
                "print(hf.status)",
                "print(hf.content_type)",
                "let mp = http.parse_multipart(`--b\\r\\nContent-Disposition: form-data; name=\"a\"\\r\\n\\r\\n42\\r\\n--b--\\r\\n`, `b`)",
                "print(mp[0].body)",
            ]
            .into_iter()
            .map(ToOwned::to_owned),
        );
        lines.push(format!("let ul = net.unix_listen(`{sock_s}`)"));
        lines.push(format!("let uc = net.unix_connect(`{sock_s}`)"));
        lines.extend(track2_c11_transport_lines());
        lines.join("\n")
    }

    fn track2_c11_transport_lines() -> Vec<String> {
        [
            "let ua = net.unix_accept(ul)",
            "net.tcp_write(uc, `c11-unix`)",
            "print(net.tcp_read(ua, 64))",
            "net.tcp_close(ua)",
            "net.tcp_close(uc)",
            "net.tcp_close(ul)",
            "let u1 = net.udp_bind(`127.0.0.1:0`)",
            "let u2 = net.udp_bind(`127.0.0.1:0`)",
            "let a2 = net.local_addr(u2)",
            "ble.send_adv(u1, a2, ble.encode_adv(`C11BLE`, `180f`, 6))",
            "print(ble.decode_adv(ble.recv_adv(u2, 256).frame_hex).name)",
            "wifi.send_frame(u1, a2, `cafebabe`)",
            "print(wifi.recv_frame(u2, 256).frame_hex)",
            "coap.send_packet(u1, a2, coap.encode_packet(0, 1, 9, `k`, `v`))",
            "print(coap.decode_packet(coap.recv_packet(u2, 256).packet_hex).payload)",
            "quic.send_datagram(u1, a2, `aabbccdd`)",
            "print(quic.recv_datagram(u2, 256).payload_hex)",
            "net.udp_close(u1)",
            "net.udp_close(u2)",
            "let tl = net.tcp_listen(`127.0.0.1:0`)",
            "let ta = net.local_addr(tl)",
            "let tc = net.tcp_connect(ta)",
            "let ts = net.tcp_accept(tl)",
            "net.tcp_set_nodelay(tc, true)",
            "http.ws_upgrade(ts, `dGhlIHNhbXBsZSBub25jZQ==`)",
            "let hs = net.tcp_read(tc, 512)",
            "print(hs.contains(`101 Switching Protocols`))",
            "http.ws_send(ts, `ws-c11`, 1)",
            "print(http.ws_recv(tc).payload)",
            "mqtt.send_frame(tc, mqtt.encode_publish(`t/c`, `mq-c11`, 0))",
            "print(mqtt.decode_publish(mqtt.recv_frame(ts, 256)).payload)",
            "grpc.send_frame(tc, `7072706c`, false)",
            "print(grpc.recv_frame(ts).payload_hex)",
            "http.ws_close(ts, 1000, `done`)",
            "net.tcp_close(tc)",
            "net.tcp_close(tl)",
            "let kp = pqc.slh_dsa_keygen(`000102030405060708090a0b0c0d0e0f`, `101112131415161718191a1b1c1d1e1f`, `202122232425262728292a2b2c2d2e2f`)",
            "let sig = pqc.slh_dsa_sign(kp.sk, ``)",
            "print(kp.pk)",
            "print(sig.byte_len)",
            "print(pqc.sha3_256(sig))",
            "print(pqc.slh_dsa_verify(kp.pk, ``, sig))",
        ]
        .into_iter()
        .map(ToOwned::to_owned)
        .collect()
    }

    #[test]
    fn track2_c11_native_e2e_parity() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fpath = dir.path().join("sample.json");
        std::fs::write(&fpath, r#"{"ok":1}"#).expect("write");
        let fpath_s = fpath.to_string_lossy().replace('\\', "/");
        let sock_path = dir.path().join("c11_test.sock");
        let sock_s = sock_path.to_string_lossy().replace('\\', "/");
        let (cert_pem, _) =
            prpl_stdlib::pure_modules::cert::generate_self_signed("c11.local", &["c11.local"], 30)
                .expect("gen cert");
        let parsed_cert = prpl_stdlib::pure_modules::cert::parse_pem(&cert_pem).expect("parse pem");
        let der_hex = prpl_stdlib::crypto::to_hex(&parsed_cert.raw_der);
        let src = track2_c11_program(&fpath_s, &sock_s, &der_hex);
        let parsed = prpl_syntax::parse(&src, "track2_c11.prpl");
        assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "track2_c11.prpl");
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        let c_code = crate::emit_c11(&pir, None).expect("emit_c11");
        let bin = dir.path().join("track2_c11_bin");
        crate::compile_c11_to_binary(&c_code, &bin).expect("compile_c11_to_binary");
        let run = std::process::Command::new(&bin)
            .output()
            .expect("run c11 binary");
        assert!(
            run.status.success(),
            "c11 binary failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let stdout: Vec<String> = String::from_utf8_lossy(&run.stdout)
            .lines()
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(
            stdout,
            vec![
                "true",
                "true",
                "true",
                "true",
                "BBBBBBBBBBBBhello c11 zstd",
                "true",
                "true",
                "200",
                "application/json",
                "42",
                "c11-unix",
                "C11BLE",
                "cafebabe",
                "v",
                "aabbccdd",
                "true",
                "ws-c11",
                "mq-c11",
                "7072706c",
                "202122232425262728292a2b2c2d2e2fa90e4715b9a925c332801767fd786371",
                "34176",
                "40e58c9d04dfa76f17feef7f7ec5ae68154b587ec890bf366ea424617af5993b",
                "true",
            ]
        );
    }
}

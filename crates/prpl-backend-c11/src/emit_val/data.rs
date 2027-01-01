//! Include the YAML parser only for modules using typed file codecs.
pub(super) fn append_codecs(out: &mut String) {
    append_libyaml_impl(out);
    out.push_str(include_str!("../../c_src/typed_data.c"));
}

/// Emit the entry function signature (`main` or `prpl_lib_main_init`) and return the startup offset.
pub(super) fn push_entry_prolog(main_buf: &mut String, library_mode: bool) -> usize {
    let entry_sig = if library_mode {
        "static int prpl_lib_main_init(int _c_argc, char **_c_argv) {\n    (void)_c_argc; (void)_c_argv;\n    g_prpl_fault_hook = prpl_unwind_raise;\n    pv_init_global_budget();\n    prpl_otel_rt_init();\n"
    } else {
        "int main(int _c_argc, char **_c_argv) {\n    (void)_c_argc; (void)_c_argv;\n    g_prpl_fault_hook = prpl_unwind_raise;\n    pv_init_global_budget();\n    prpl_otel_rt_init();\n"
    };
    main_buf.push_str(entry_sig);
    main_buf.len()
}

/// Emit CLI argument forwarding into `prpl_fn_main` and the closing OTel/return epilog.
pub(super) fn push_entry_epilog(main_buf: &mut String, call_prpl_main: bool) {
    if call_prpl_main {
        main_buf.push_str(
            "    prpl_val_t _cli_args = pv_list_new();\n    for (int _ai = 1; _ai < _c_argc; ++_ai) pv_list_push_mut(_cli_args.as.list, pv_text(_c_argv[_ai]));\n    prpl_val_t _margv[1] = { _cli_args };\n    prpl_val_t _mret = prpl_fn_main(NULL, 1, _margv);\n    if (_mret.tag == PV_INT) _main_rc = (int)_mret.as.i;\n",
        );
    }
    main_buf.push_str(
        "    prpl_otel_span_exit(&_root_span);\n    prpl_otel_rt_flush();\n    return _main_rc;\n}\n",
    );
}

/// Emit the `cap` thread-pool runtime and startup hook when a module uses concurrency.
pub(super) fn emit_cap_runtime(
    out: &mut String,
    main_buf: &mut String,
    startup: usize,
    cap_width: usize,
    auto_cap: bool,
) {
    if cap_width <= 1 && !auto_cap {
        return;
    }
    out.push_str(include_str!("../../c_src/cap_topology.c"));
    out.push_str(include_str!("../../c_src/cap_pool.c"));
    let auto = if auto_cap {
        "long cpus = sysconf(_SC_NPROCESSORS_ONLN); if (cpus > workers) workers = cpus;"
    } else {
        ""
    };
    main_buf.insert_str(
        startup,
        &format!(
            "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n    int64_t workers = {cap_width}; {auto} prpl_cap_start(workers);\n#endif\n"
        ),
    );
}

/// Emit the appropriate YAML/data codec section for `uses_data`, `uses_yaml`, and `layout`.
pub(super) fn emit_codecs(out: &mut String, uses_data: bool, uses_yaml: bool, separate: bool) {
    if !uses_data {
        return;
    }
    if !uses_yaml {
        append_codecs_no_yaml(out);
    } else if separate {
        append_codecs_decl(out);
    } else {
        append_codecs(out);
    }
}

/// Emit `yaml.h` declarations, minimal no-op stubs (omitting `libyaml`), and PRPL codec wrappers
/// when `std/data` is used only for non-YAML formats (`json`, `jsonl`, `csv`, `psv`, `tsv`).
pub(super) fn append_codecs_no_yaml(out: &mut String) {
    out.push_str("#define YAML_DECLARE_STATIC 1\n");
    out.push_str(include_str!("../../vendor/libyaml/yaml.h"));
    out.push_str(
        "\nint yaml_parser_initialize(yaml_parser_t *p) { (void)p; return 0; }\n\
void yaml_parser_delete(yaml_parser_t *p) { (void)p; }\n\
void yaml_parser_set_input_string(yaml_parser_t *p, const unsigned char *i, size_t s) { (void)p; (void)i; (void)s; }\n\
int yaml_parser_load(yaml_parser_t *p, yaml_document_t *d) { (void)p; (void)d; return 0; }\n\
yaml_node_t *yaml_document_get_node(yaml_document_t *d, int id) { (void)d; (void)id; return NULL; }\n\
yaml_node_t *yaml_document_get_root_node(yaml_document_t *d) { (void)d; return NULL; }\n\
void yaml_document_delete(yaml_document_t *d) { (void)d; }\n",
    );
    out.push_str(include_str!("../../c_src/typed_data.c"));
}

/// Emit only the public `yaml.h` declarations and PRPL codec wrappers when `libyaml`
/// is linked from a separate cached `.o` translation unit.
pub(super) fn append_codecs_decl(out: &mut String) {
    out.push_str("#define YAML_DECLARE_STATIC 1\n");
    out.push_str(include_str!("../../vendor/libyaml/yaml.h"));
    out.push('\n');
    out.push_str(include_str!("../../c_src/typed_data.c"));
}

/// Standalone strict ISO C11 translation unit for `libyaml` (compiled once and cached).
pub(super) fn libyaml_unit_source() -> String {
    let mut out = String::with_capacity(320 * 1024);
    out.push_str(crate::HOSTED_HEADERS);
    append_libyaml_impl(&mut out);
    out
}

fn append_libyaml_impl(out: &mut String) {
    out.push_str("/* libyaml 0.2.5\n");
    out.push_str(include_str!("../../vendor/libyaml/License"));
    out.push_str("*/\n#define YAML_VERSION_STRING \"0.2.5\"\n#define YAML_VERSION_MAJOR 0\n#define YAML_VERSION_MINOR 2\n#define YAML_VERSION_PATCH 5\n#define YAML_DECLARE_STATIC 1\n");
    out.push_str(include_str!("../../vendor/libyaml/yaml.h"));
    out.push_str(
        &include_str!("../../vendor/libyaml/yaml_private.h").replace("#include <yaml.h>", ""),
    );
    // ISO C11 does not provide POSIX strdup.
    out.push_str("\nstatic char *prpl_yaml_strdup(const char *s) { size_t n = strlen(s)+1; char *p = malloc(n); if (p) memcpy(p,s,n); return p; }\n#define strdup prpl_yaml_strdup\n");
    for unit in [
        include_str!("../../vendor/libyaml/api.c"),
        include_str!("../../vendor/libyaml/reader.c"),
        include_str!("../../vendor/libyaml/scanner.c"),
        include_str!("../../vendor/libyaml/parser.c"),
        include_str!("../../vendor/libyaml/loader.c"),
    ] {
        out.push_str(&unit.replace("#include \"yaml_private.h\"", ""));
    }
    out.push_str("\n#undef strdup\n");
}

pub(super) const LINE_ARG_MODS: &[&str] = &[
    "queue",
    "regex",
    "http",
    "testing",
    "array",
    "frame",
    "fft",
    "signal",
    "integrate",
    "optimize",
    "sort",
    "search",
    "plot",
    "linalg",
    "ndimage",
    "spatial",
    "sparse",
    "interpolate",
];

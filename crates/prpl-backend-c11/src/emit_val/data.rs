//! Include the YAML parser only for modules using typed file codecs.
pub(super) fn append_codecs(out: &mut String) {
    append_libyaml_impl(out);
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

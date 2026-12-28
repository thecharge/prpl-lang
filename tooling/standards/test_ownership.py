"""Ownership rules must reject misplaced literals and accept the corresponding consumer."""

import unittest

from check import load_rules, scan
from readers import classify


class OwnershipTests(unittest.TestCase):
    def test_host_settings_also_require_owners(self):
        rules = load_rules()
        for path, snippet, rule in [
            ("crates/prpl-cli/src/run.rs", 'std::env::var("PATH")', "rust-environment-key"),
            ("crates/prpl-cli/src/commands_graph.rs", 'println!("status={}", x);', "rust-cli-stdout-graph"),
            ("crates/prpl-query/src/demo.rs", 'let p = "tooling/standards/ownership.toml";', "rust-graph-hardcoded-path"),
            ("crates/prpl-query/src/demo.rs", 'Err(format!("bad {}", x))', "rust-returned-error"),
            ("ide/web/proxy.py", 'os.environ.get("HOME")', "python-service-environment"),
            ("runtime/c11/run.c", 'void f(void) { getenv("CC"); }', "native-environment-key"),
            ("benchmarks/run.go", 'os.Getenv("PATH")', "go-environment-key"),
        ]:
            self.assertEqual([finding.rule for finding in scan(path, snippet, rules)], [rule])

    def test_inventory_detects_readers_without_recording_values(self):
        for path, snippet in [
            ("a.rs", "std::env::var(key)"), ("b.c", "getenv(key)"),
            ("c.go", "os.LookupEnv(key)"), ("d.py", "os.environ[key]"),
            ("e.js", "process.env[key]"), ("f.ts", "process.env.PATH"),
            ("g.sh", "${PRPL_BIN}"), ("h.prpl", "env(key)"),
        ]:
            self.assertEqual(list(classify(path, snippet)), [f"{path},environment,1\n"])
            self.assertEqual(list(classify(path, "")), [])

    def test_consumers_use_their_owners(self):
        cases = [
            (
                "crates/prpl-vm/src/eval.rs",
                "rust-fault-text",
                'VmFault::new("F007", line, msg)',
                'VmFault::new(prpl_diag::code::F007, line, msg)',
            ),
            (
                "crates/prpl-vm/src/eval.rs",
                "rust-error-value-message",
                'crate::value::Value::Err { fields, message: format!("down: {url}"), kind }',
                'crate::value::Value::Err { fields, message: prpl_diag::runtime::http_down(url), kind }',
            ),
            (
                "crates/prpl-vm/src/validate.rs",
                "rust-validation-message",
                'validation_err(path, &format!("missing {field}"))',
                'validation_err(path, prpl_diag::native::MISSING_REQUIRED_FIELD)',
            ),
            (
                "crates/prpl-backend-c11/c_src/typed_data.c",
                "native-diagnostic",
                'return data_error("expected a list");',
                'return data_error(PRPL_MSG_EXPECTED_LIST);',
            ),
            (
                "crates/prpl-test/src/doc_render.rs",
                "rust-readme-input",
                'out.push_str(include_str!("../../../docs/PRPL-Syntax.md"));',
                "out.push_str(&render_example(entry));",
            ),
            (
                "crates/prpl-check/src/policy.rs",
                "rust-config-owner",
                "struct ComplianceOverrides { max_params: Option<usize> }",
                "use prpl_config::compliance::ComplianceOverrides;",
            ),
            (
                "web/vendor/local.js",
                "web-error",
                'throw new Error("local problem");',
                "throw new Error(messages.localProblem);",
            ),
            (
                "crates/prpl-test/src/docgen.rs",
                "rust-readme-input",
                'out.push_str(include_str!("../../../docs/generated/first-project.md"));',
                "out.push_str(&verified_quickstart()?);",
            ),
            (
                "crates/prpl-backend-c11/c_src/rt_core.c",
                "native-fault-code",
                'prpl_fault("F005", PRPL_MSG_RANGE, line);',
                "prpl_fault(PRPL_CODE_F005, PRPL_MSG_RANGE, line);",
            ),
            (
                "crates/prpl-pkg/src/versioning.rs",
                "rust-version-reason",
                'diff.breaking_reasons.push(format!("Removed exported function {name}."))',
                "diff.breaking_reasons.push(reason::removed_function(name))",
            ),
            (
                "ide/web/proxy.py",
                "python-service-environment",
                'site = os.environ.get("PRPL_SITE_DIR", "/srv/site")',
                "site = proxy_config.SITE_ROOT",
            ),
            (
                "crates/prpl-backend-c11/c_src/example.c",
                "native-environment-key",
                'static void read(void) { const char *x = getenv("PRPL_MEM_BUDGET"); }',
                "static void read(void) { const char *x = getenv(PRPL_ENV_MEM_BUDGET); }",
            ),
            (
                "crates/prpl-diag/src/version.rs",
                "rust-factory-code",
                'Diagnostic::error("E050", file, 1, msg, why, fix)',
                "Diagnostic::error(crate::code::E050, file, 1, msg, why, fix)",
            ),
            (
                "crates/prpl-pkg/src/versioning.rs",
                "rust-changelog-owner",
                'format!("# Changelog\\n\\n{entry}{rest}")',
                "prpl_config::release::prepend_entry(existing, entry)",
            ),
            (
                "crates/prpl-syntax/src/parser_type.rs",
                "rust-numeric-notation",
                'raw.strip_prefix("0B")',
                "prpl_constants::integer::endpoint(raw, negative)",
            ),
            (
                "crates/prpl-backend-llvm/src/object.rs",
                "rust-returned-error",
                'return Err("invalid binary".to_owned())',
                "return Err(prpl_diag::backend::INVALID_BINARY.to_owned())",
            ),
            (
                "crates/prpl-pkg/src/versioning.rs",
                "rust-manifest-text-rewrite",
                "raw.replacen(&needle, &replacement, 1)",
                "prpl_config::manifest::update_package_version(raw, current, next)",
            ),
            (
                "crates/prpl-cli/src/main.rs",
                "rust-cli-stderr",
                'std::eprintln!("Cannot read {path}")',
                "eprintln!(cli_message!(cannot_read), path)",
            ),
            (
                "crates/prpl-cli/tests/package.rs",
                "rust-manifest-literal",
                r'fs::write(path, "[package]\nname = \"demo\"\n")',
                'fs::write(path, prpl_test_support::minimal_manifest("demo", "1.0.0"))',
            ),
            (
                "crates/prpl-check/src/example.rs",
                "rust-diagnostic",
                'Diagnostic::error(code, file, line, format!("bad {x}"), why, fix)',
                "prpl_diag::checking::unknown_name(file, line, x)",
            ),
            (
                "crates/prpl-backend-c11/c_src/example.c",
                "native-diagnostic",
                'prpl_fault(code, "memory exhausted", line)',
                "prpl_fault(code, MSG_OOM, line)",
            ),
            (
                "crates/prpl-cli/src/example.rs",
                "rust-environment-key",
                'std::env::var("PRPL_CACHE_DIR")',
                "std::env::var(CACHE_DIR_ENV)",
            ),
            (
                "crates/prpl-spell/src/example.rs",
                "rust-config-owner",
                "struct SpellConfig { enabled: bool }",
                "pub use prpl_config::spell::SpellConfig;",
            ),
            (
                "web/app.js",
                "web-error",
                "new Error(`bad ${status}`)",
                "new Error(message(status))",
            ),
            (
                "ide/vm-api/server.py",
                "python-runtime-error",
                'raise ValueError(f"bad {path}")',
                "raise ValueError(message(path))",
            ),
            (
                "formal/cbmc/proof.py",
                "proof-source-rewrite",
                "path.write_text(source.replace(old, new))",
                "path.write_text(mutant)",
            ),
            (
                "crates/prpl-check/src/example.rs",
                "rust-fix-template",
                'd.with_patch(line, format!("let {x}"), "let mut x")',
                "d.with_patch(line, from, to)",
            ),
            (
                "crates/prpl-backend-llvm/src/example.rs",
                "generated-entry-rewrite",
                'c.replace("int main(void) {", entry)',
                "push_freestanding_program(out, c)",
            ),
            (
                "crates/prpl-backend-c11/src/example.rs",
                "embedded-c-source",
                'const RT: &str = r"int identity(int x) { return x; }";',
                'const RT: &str = include_str!("../c_src/identity.c");',
            ),
            (
                "benchmarks/demo/load.go",
                "go-environment-key",
                'os.Getenv("PRPL_CACHE_DIR")',
                "os.Getenv(cacheDirEnv)",
            ),
            (
                "editors/demo/app.ts",
                "typescript-error",
                'new Error("request failed")',
                "new Error(requestFailed)",
            ),
            (
                "scripts/verify.sh",
                "shell-toolchain-image",
                'toolchain_image="prpl-ci-toolchain:local"',
                'toolchain_image="$(docker/toolchain-image)"',
            ),
            (
                "crates/sample/src/run.rs",
                "rust-fault-text",
                'VmFault::new("F001", line, "failed")',
                "VmFault::new(code, line, message)",
            ),
        ]
        for path, rule, violation, recovery in cases:
            with self.subTest(rule=rule):
                rules = load_rules()
                self.assertEqual(
                    [item.rule for item in scan(path, violation, rules)], [rule]
                )
                self.assertEqual(scan(path, recovery, rules), [])

    def test_macro_wrapped_diagnostic_retains_its_line(self):
        src = 'fn example() { vec![\nDiagnostic::error(code, file, line, "bad", why, fix),\n]; }'
        found = scan("crates/prpl-check/src/example.rs", src, load_rules())
        self.assertEqual(
            [(item.line, item.rule) for item in found], [(2, "rust-diagnostic")]
        )

    def test_returned_errors_keep_template_and_arguments_distinct(self):
        path = "crates/prpl-backend/src/lib.rs"
        rules = load_rules()
        for expression in (
            'item.ok_or_else(|| format!("unknown {name}"))',
            'item.map_err(|e| format!(r#"cannot read {e}"#))',
            'std::io::Error::other("missing file".to_string())',
        ):
            with self.subTest(expression=expression):
                self.assertEqual(
                    [f.rule for f in scan(path, expression, rules)],
                    ["rust-returned-error"],
                )
        self.assertEqual(
            scan(
                path,
                'Err(format!(error_text!(capability_mismatch), names.join(", ")))',
                rules,
            ),
            [],
        )

    def test_catalog_can_own_diagnostic_wording(self):
        result = scan(
            "crates/prpl-diag/src/io.rs",
            'Diagnostic::error(code, file, line, "missing file", why, fix)',
            load_rules(),
        )
        self.assertEqual(result, [])

    def test_child_process_uses_the_owned_environment_key(self):
        for expression in ('cmd.env(@, value)', 'cmd.env_remove(@)'):
            path = "crates/prpl-cli/src/run.rs"
            rules = load_rules()
            bad = expression.replace("@", '"PRPL_SIGNING_KEY"')
            self.assertEqual([f.rule for f in scan(path, bad, rules)], ["rust-environment-key"])
            self.assertEqual(scan(path, expression.replace("@", "env::SIGNING_KEY"), rules), [])

    def test_module_name_cannot_exempt_production_diagnostics(self):
        path = "crates/prpl-diag/src/version.rs"
        fixture = 'mod tests { fn f() { vec![Diagnostic::error("E050", file, 1, msg, why, fix)]; } }'
        rules = load_rules()
        self.assertEqual([f.rule for f in scan(path, fixture, rules)], ["rust-factory-code"])
        self.assertEqual(scan(path, "#[cfg(test)]\n" + fixture, rules), [])


if __name__ == "__main__":
    unittest.main()

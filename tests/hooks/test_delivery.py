"""Negative controls for the same comparators used at push and release time."""
import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from unittest import mock
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "benchmarks/http_ping"))
sys.path.insert(0, str(ROOT / "formal/cbmc"))
from verify_integer_range import PROPERTY, verify_result
from verify_report import check_repeat_evidence, compare_baseline, compare_repeat
from check_core_coverage import CRATES, artifacts, enforce, instrumented_cli, verify_tests
from conformance_contracts import compare_engines, spans
from conformance_reference import verify_reference
from verify_feature_cases import INVENTORY as FEATURES, render as feature_page
from verify_compatibility import (
    backtick_contract, check_example, check_original, compare_diagnostics, compare_samples,
    extract_baseline, measure, verify_build_timings,
)


def solver_fixture(root):
    """Supply Cargo output independently of the three formal verification scripts."""
    adapter = root / "adapter"
    cargo = root / "scripts/cargo"
    cargo.write_text("#!/bin/sh\ncat artifacts.jsonl\n")
    cargo.chmod(0o700)
    row = {"target": {"name": "arithmetic_queries"}, "executable": str(adapter),
           "features": ["external-cvc5"]}
    record = json.dumps(row) + "\n"
    (root / "artifacts.jsonl").write_text(record)
    adapter.write_text("#!/bin/sh\necho 'arithmetic_faults_are_in_the_standalone_query: test'\n")
    adapter.chmod(0o700)
    return adapter, record


class DeliveryTests(unittest.TestCase):
    def test_feature_reference_rejects_missing_tiers_and_skipped_tests(self):
        features = tomllib.loads(FEATURES.read_text())

        def passing(command):
            return f"test {command[-1]} ... ok"

        for output in ("", "test other ... ok", "test other ... ignored"):
            with self.assertRaisesRegex(ValueError, "Expected one passing"):
                feature_page(features, lambda _: output)
        for key in ("unit", "integration", "e2e"):
            case = features["formatter"].pop(key)
            with self.assertRaisesRegex(ValueError, "tier"):
                feature_page(features, passing)
            features["formatter"][key] = case
        removed = features.pop("optimization")
        with self.assertRaisesRegex(ValueError, "Missing features"):
            feature_page(features, passing)
        features["optimization"] = removed
        self.assertIn("Constant folding", feature_page(features, passing))

    def test_diagnostic_lookup_drift_fails_even_with_matching_catalogs(self):
        baseline = {"--json": b'[{"code":"E017"}]', "--markdown": b"Quality", "E017": b"Quality limit"}
        candidate = baseline.copy()
        for selector in baseline:
            candidate[selector] = b"changed"
            with self.assertRaisesRegex(ValueError, "Diagnostic"):
                compare_diagnostics(baseline, candidate, dict.__getitem__)
            candidate[selector] = baseline[selector]
            self.assertEqual(list(compare_diagnostics(baseline, candidate, dict.__getitem__)), ["E017"])

    def test_cold_build_and_edited_build_have_independent_regression_gates(self):
        def samples(cold, edited):
            return {"cold_ns": [cold] * 10, "edited_ns": [edited] * 10}

        timing = {"baseline": samples(400, 400), "candidate": samples(370, 85), "limit_ns": 150}
        verify_build_timings(timing)
        for candidate in (samples(460, 85), samples(370, 151)):
            with self.assertRaises(ValueError):
                verify_build_timings({**timing, "candidate": candidate})
        with self.assertRaises(ValueError):
            verify_build_timings({**timing, "baseline": samples(400, 75)})


    def test_conformance_reference_requires_passing_cases_and_rejects_drift(self):
        case = dict(file="cases/hello.prpl", command="run", covers=["S-EXPR-1"],
                    comparison="identical", exit=0, **{"pass": True})
        with tempfile.TemporaryDirectory() as temp:
            page = Path(temp) / "reference.md"
            for change in ({"pass": False}, {"covers": []}):
                with self.assertRaises(ValueError):
                    verify_reference([case | change], True, page)
                self.assertFalse(page.exists())
            verify_reference([case], True, page)
            self.assertIn("S-EXPR-1 | 0 | identical", page.read_text())
            page.write_text("stale")
            with self.assertRaisesRegex(ValueError, "drift"):
                verify_reference([case], False, page)
            verify_reference([case], True, page)
            verify_reference([case], False, page)

    def test_formal_gate_propagates_missing_and_failed_suites(self):
        suites = ("formal/smt-alethe/verify.py", "formal/ir-val/validate_refinement.py",
                  "formal/quint/verify_quint.py")
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            scripts = root / "scripts"
            scripts.mkdir()
            runner = scripts / "verify_formal.sh"
            shutil.copyfile(ROOT / "scripts/verify_formal.sh", runner)
            adapter, record = solver_fixture(root)
            for name in ("z3", "cvc5", "carcara"):
                (scripts / name).symlink_to(sys.executable)
            for name in suites:
                file = root / name
                file.parent.mkdir(parents=True)
                file.write_text("raise SystemExit(0)\n")
            env = dict(os.environ, PATH=f"{scripts}:{os.environ['PATH']}")

            def verify():
                return subprocess.run(["bash", runner], env=env, capture_output=True, text=True)

            manifest = root / "artifacts.jsonl"
            for bad in ("", record * 2, json.dumps(dict(json.loads(record), features=[]))):
                manifest.write_text(bad)
                self.assertNotEqual(verify().returncode, 0)
            manifest.write_text(record)
            passing = adapter.read_text()
            adapter.unlink()
            self.assertNotEqual(verify().returncode, 0)
            adapter.write_text("#!/bin/sh\nexit 0\n")
            adapter.chmod(0o700)
            self.assertNotEqual(verify().returncode, 0)
            adapter.write_text(passing + 'if [ "$#" -eq 0 ]; then exit 23; fi\n')
            self.assertEqual(verify().returncode, 23)
            adapter.write_text(passing)
            self.assertEqual(verify().returncode, 0)
            for name in suites:
                with self.subTest(suite=name):
                    file = root / name
                    file.unlink()
                    missing = verify()
                    self.assertNotEqual(missing.returncode, 0)
                    self.assertIn(name, missing.stderr)
                    file.write_text("raise SystemExit(23)\n")
                    self.assertEqual(verify().returncode, 23)
                    file.write_text("raise SystemExit(0)\n")
                    self.assertEqual(verify().returncode, 0)

    def test_uninstrumented_binaries_fail_before_execution(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            source = work / "probe.c"
            source.write_text("int main(void) { return 73; }")
            for mode in ("address,undefined", "thread"):
                with self.subTest(mode=mode):
                    run = subprocess.run(
                        ["bash", ROOT / "scripts/run_c11_sanitizer.sh", mode,
                         work / "probe", "-fno-sanitize=all", source],
                        capture_output=True, text=True,
                    )
                    self.assertEqual(run.returncode, 1)
                    self.assertIn("Missing sanitizer instrumentation", run.stderr)

    def test_integer_range_gate_rejects_missing_or_inconclusive_results(self):
        for code, results in [(0, []), (0, ["UNKNOWN"]), (10, ["FAILURE"]), (1, ["SUCCESS"])]:
            report = [{"result": [{"description": PROPERTY, "status": status} for status in results]}]
            with self.subTest(code=code, results=results), self.assertRaises(ValueError):
                verify_result(report, code, False)

    def test_release_refuses_an_older_or_moved_predecessor(self):
        import verify_compatibility as compatibility
        with tempfile.TemporaryDirectory() as work:
            for tags in (["v1.0.0-alpha.7"], [compatibility.BASE], ["v1.0.0-alpha.8.5.1", compatibility.BASE]):
                with mock.patch.object(compatibility, "git", side_effect=[tags, ["wrong"]]):
                    with self.assertRaisesRegex(ValueError, "previous release"):
                        compatibility.baseline(Path(work), "v1.0.0-alpha.8.6", False)

    def test_substituted_baseline_fails_before_extraction(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            archive = path / "substitute.tar.gz"
            archive.write_bytes(b"substituted archive")
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                extract_baseline(archive, path)
            self.assertEqual(list(path.iterdir()), [archive])

    def test_rust_mutations_rebuild_the_library_used_by_integration_tests(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "src").mkdir()
            (root / "tests").mkdir()
            (root / "Cargo.toml").write_text(
                '[package]\nname = "mutation_probe"\nversion = "0.1.0"\nedition = "2021"\n'
            )
            source = "pub fn flag() -> bool { true }\n"
            (root / "src/lib.rs").write_text(source)
            (root / "tests/flag.rs").write_text(
                '#[test] fn flag() { '
                'assert_ne!(std::path::Path::new(env!("CARGO_MANIFEST_DIR")), '
                'std::path::Path::new(&std::env::var_os("PROBE_ORIGINAL").unwrap())); '
                'let root = std::path::PathBuf::from(std::env::var_os("PROBE_ORIGINAL").unwrap()); '
                'assert_eq!(std::env::var("PRPL_NO_CACHE").unwrap(), "1"); '
                'for (key, name) in [("PRPL_CACHE_DIR", "native-cache"), ("XDG_CACHE_HOME", "xdg-cache")] { '
                'let cache = std::path::PathBuf::from(std::env::var_os(key).unwrap()); '
                'assert_eq!(cache, root.join(name)); assert!(cache.is_dir()); } '
                'let scratch = std::env::temp_dir(); '
                'std::fs::write(root.join("scratch-path"), scratch.to_str().unwrap()).unwrap(); '
                'std::fs::write(scratch.join("abandoned"), b"owned").unwrap(); '
                'assert!(mutation_probe::flag()); '
                'assert!(std::env::var_os("PRPL_BIN").is_none()); }\n'
            )
            (root / "changes.diff").write_text(
                "--- /dev/null\n+++ b/src/lib.rs\n@@ -0,0 +1 @@\n+" + source
            )
            shared = root / "shared"
            shared.write_text("Shared Cargo artifacts must stay untouched.")
            env = dict(os.environ, PRPL_BIN="archive", CARGO_TARGET_DIR=str(shared), PROBE_ORIGINAL=str(root),
                       PRPL_CACHE_DIR=str(shared), PRPL_NO_CACHE="0", XDG_CACHE_HOME=str(shared))
            result = subprocess.run(
                ["bash", ROOT / "scripts/verify_rust_mutations.sh", root, root / "reports"],
                cwd=root, env=env, capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            caught = (root / "reports/mutants.out/caught.txt").read_text()
            self.assertIn("replace flag", caught)
            self.assertFalse(Path((root / "scratch-path").read_text()).exists())
            self.assertEqual(shared.read_text(), "Shared Cargo artifacts must stay untouched.")
            self.assertEqual((root / "src/lib.rs").read_text(), source)

    def test_original_examples_and_diagnostic_contract(self):
        broken = subprocess.CompletedProcess([], 3, "[]", "")
        with self.assertRaises(ValueError):
            check_original("examples/hello.prpl", "3", 0, broken)
        with self.assertRaises(ValueError):
            check_original("examples/prpl_jq/main.prpl", "3", 0, broken)
        check_original("examples/hello.prpl", "2", 0, subprocess.CompletedProcess([], 0))

    def test_alpha7_requires_the_exact_rejection_and_a_working_migration(self):
        source = "examples/01_hello.prpl"
        contract = backtick_contract("v1.0.0-alpha.7", previous="v1.0.0-alpha.6")
        self.assertEqual(len(contract), 222)
        expected = contract[source, "1"]
        self.assertEqual(expected, (source, 4))
        diagnostic = dict(code="E001", severity="error", file=source, line=4, message="unsupported quote delimiter")
        rejected = subprocess.CompletedProcess([], 3, json.dumps([diagnostic]), "")
        self.assertEqual(check_example(source, "1", [0, 0, 0, 3], rejected, expected), diagnostic)
        for field, value in (("code", "E002"), ("severity", "warning"), ("file", "other.prpl"),
                             ("line", 5), ("message", "unrelated lexer failure")):
            wrong = subprocess.CompletedProcess([], 3, json.dumps([{**diagnostic, field: value}]), "")
            with self.subTest(field=field), self.assertRaises(ValueError):
                check_example(source, "1", [0, 0, 0, 3], wrong, expected)
        accepted = subprocess.CompletedProcess([], 0, "[]", "")
        for codes, run in [([0, 0, 0, 0], accepted), ([0, 3, 3, 3], rejected), ([3, 0, 0, 3], rejected)]:
            with self.subTest(codes=codes), self.assertRaises(ValueError):
                check_example(source, "1", codes, run, expected)
        with self.assertRaises(ValueError):
            check_example(source, "1", [0, 0, 0, 3], rejected, None)
        self.assertEqual(backtick_contract("v1.0.0-alpha.8"), {})
        with tempfile.TemporaryDirectory() as work:
            altered = Path(work) / "changed.csv"
            altered.write_text("source,levels,diagnostic_file,line\n")
            with self.assertRaisesRegex(ValueError, "changed backtick"):
                backtick_contract("v1.0.0-alpha.7", altered, previous="v1.0.0-alpha.6")

    def test_failed_coverage_leaves_shared_cargo_outputs_untouched(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            scripts = root / "scripts"
            scripts.mkdir()
            runner = scripts / "verify_core_coverage.sh"
            shutil.copyfile(ROOT / "scripts/verify_core_coverage.sh", runner)
            (scripts / "check_core_coverage.py").write_text("print('probe')\n")
            native = scripts / "native_dependency.py"
            native.write_text("raise SystemExit(29)\n")
            cargo = scripts / "cargo"
            cargo.write_text(
                "#!/bin/sh\n"
                'echo "$*" >> "$PROBE"\n'
                'echo "$CARGO_TARGET_DIR" >> "$PROBE"\n'
                'echo "$CARGO_BUILD_BUILD_DIR" >> "$PROBE"\n'
                'touch "$CARGO_TARGET_DIR" "$CARGO_BUILD_BUILD_DIR"\n'
                "exit 23\n"
            )
            cargo.chmod(0o755)
            shared_target, shared_objects = root / "target-cache", root / "object-cache"
            probe = root / "cargo-calls"
            env = dict(os.environ, PATH=f"{scripts}:{os.environ['PATH']}", PROBE=str(probe),
                       CARGO_TARGET_DIR=str(shared_target), CARGO_BUILD_BUILD_DIR=str(shared_objects))
            env.pop("TMPDIR", None)
            other = root / "crates/another/default_other.profraw"
            other.parent.mkdir(parents=True)
            other.write_bytes(b"other run")
            result = subprocess.run(["bash", runner], env=env, capture_output=True, text=True)
            self.assertEqual(result.returncode, 29)
            self.assertFalse(probe.exists())
            self.assertEqual(other.read_bytes(), b"other run")
            native.write_text("import sys\nassert sys.argv[1:] == ['verify']\nprint('/verified')\n")
            private = root / "private"
            private.mkdir()
            for parent in (root / "target/delivery", private):
                if parent == private:
                    env["TMPDIR"] = str(private)
                result = subprocess.run(["bash", runner], env=env, capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                command, target_path, object_path = probe.read_text().splitlines()
                probe.unlink()
                self.assertIn('z3.rustc-link-search=["native=/verified"]', command)
                self.assertIn('z3.rustc-link-lib=["static=z3","stdc++"]', command)
                target, objects = map(Path, (target_path, object_path))
                self.assertEqual(target, objects)
                self.assertEqual(target.parent.parent, parent)
                self.assertFalse(target.parent.exists())
                self.assertFalse(shared_target.exists())
                self.assertFalse(shared_objects.exists())
                self.assertEqual(other.read_bytes(), b"other run")

    def test_coverage_needs_the_compiled_cli_and_test_harness(self):
        class BuildLog:
            lines = []

            def read_text(self):
                return "\n".join(self.lines)

            def add(self, path, test):
                self.lines.append(json.dumps({
                    "reason": "compiler-artifact", "executable": path,
                    "target": {"name": "prpl"}, "profile": {"test": test},
                }, separators=(",", ":")))

        log = BuildLog()
        log.add("/build/prpl", False)
        with self.assertRaises(ValueError):
            artifacts(log)
        log.add("/build/test-prpl", True)
        self.assertEqual(instrumented_cli(log), "/build/prpl")
        self.assertIn("/build/test-prpl", artifacts(log))
        log.add("/other/prpl", False)
        with self.assertRaises(ValueError):
            artifacts(log)

    def test_coverage_collects_integration_unit_and_documentation_tests(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        scripts = root / "scripts"
        policy = root / "tooling/standards"
        crate = root / "crates/prpl"
        for folder in (scripts, policy, crate / "src", crate / "tests", root / "tests/hooks"):
            folder.mkdir(parents=True)
        for script in ("coverage_rustc.sh", "verify_core_coverage.sh", "check_core_coverage.py"):
            shutil.copy2(ROOT / "scripts" / script, scripts / script)
        (scripts / "native_dependency.py").write_text("print('/verified')\n")
        for path in ("scripts/run_conformance.py", "tests/hooks/test_candidate_cli.py", "tests/hooks/test_language_book.py"):
            (root / path).write_text("from pathlib import Path\nPath(__file__).with_suffix('.ran').touch()\n")
        (root / "tests/hooks/test_candidate_cli.py").write_text(
            "import subprocess, sys\nfrom pathlib import Path\n"
            "subprocess.run([sys.argv[1]], check=True)\nPath(__file__).with_suffix('.ran').touch()\n"
        )
        (policy / "coverage.toml").write_text('crates=["prpl"]\nlines=85\nbranches=80\n')
        (root / "Cargo.toml").write_text('[workspace]\nresolver="2"\nmembers=["crates/prpl"]\n')
        (crate / "Cargo.toml").write_text('[package]\nname="prpl"\nversion="1.0.0"\nedition="2021"\n')
        (crate / "src/main.rs").write_text("fn main() {}\n")
        (crate / "src/lib.rs").write_text(
            "/// ```\n/// assert_eq!(prpl::probe(true), 1);\n/// ```\n"
            "pub fn probe(flag:bool) -> usize { if flag { 1 } else { 2 } }\n"
            "#[test] fn unit() { assert_eq!(probe(true),1); assert_eq!(probe(false),2); }\n"
        )
        (crate / "tests/probe.rs").write_text(
            "#[test] fn integration() { assert_eq!(prpl::probe(false),2); assert_eq!(prpl::probe(true),1); }\n"
        )
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
        result = subprocess.run([scripts / "verify_core_coverage.sh"], cwd=root, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        report = json.loads((root / "target/delivery/coverage-current.json").read_bytes())["prpl_execution"]
        self.assertEqual(report["passed"], [["prpl", "unit"], ["prpl::probe", "integration"]])
        self.assertIn("1 passed", " ".join(report["doctests"]))
        self.assertGreater(report["profiles"], 0)
        self.assertEqual(len(list(root.rglob("*.ran"))), 3)

    def test_coverage_rejects_filtered_missing_repeated_and_failed_tests(self):
        work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (work / "log").write_text('{"reason":"compiler-artifact","executable":"test","profile":{"test":true}}\n')
        junit = work / "nextest/coverage/junit.xml"
        junit.parent.mkdir(parents=True)
        case = {"ignored": False, "filter-match": {"status": "matches"}}
        suite = {"binary-id": "probe", "binary-path": "test", "status": "listed", "testcases": {"run": case}}
        listing = work / "suites.json"
        listing.write_text(json.dumps({"rust-suites": {"probe": suite}}))
        good = '<testcase name="run"/>'
        for body in ("", good + good, '<testcase name="run"><failure/></testcase>', '<testcase name="other"/>'):
            junit.write_text(f'<testsuites tests="1" time="1"><testsuite name="probe">{body}</testsuite></testsuites>')
            with self.assertRaises(ValueError):
                verify_tests(work)
        junit.write_text(f'<testsuites tests="1" time="1"><testsuite name="probe">{good}</testsuite></testsuites>')
        self.assertEqual(verify_tests(work)["passed"], [("probe", "run")])
        for bad in ({"binary-path": "stale"}, {"status": "skipped"}, {"testcases": {}}):
            listing.write_text(json.dumps({"rust-suites": {"probe": {**suite, **bad}}}))
            with self.assertRaises(ValueError):
                verify_tests(work)

    def test_no_best_run_selection_or_missing_samples(self):
        before = [100] * 10
        self.assertTrue(compare_samples(before, [106] * 9 + [1])["regression"])
        self.assertFalse(compare_samples(before, [104] * 10)["regression"])
        self.assertFalse(compare_samples(before, [105] * 10)["regression"])
        for bad in ([100] * 9, [0] * 10, [100] * 11):
            with self.assertRaises(ValueError):
                compare_samples(before, bad)

    def test_host_noise_comes_only_from_baseline(self):
        before = [90, 110] * 5
        row = compare_samples(before, [150] * 10)
        self.assertAlmostEqual(row["threshold"], 0.2)
        self.assertTrue(row["regression"])

    def test_oracle_rejects_bad_exit_or_output(self):
        for code in ("print(0)", "print(1); raise SystemExit(2)",
                     "import sys; print(1); print('oops', file=sys.stderr)"):
            with self.assertRaises(ValueError):
                measure([sys.executable, "-c", code], b"1\n")

    def test_replay_rejects_differences_in_each_channel(self):
        vm = subprocess.CompletedProcess([], 0, "pong", "")
        for values in ((1, "pong", ""), (0, "", ""), (0, "pong", "unexpected")):
            with self.assertRaises(ValueError):
                compare_engines(Path("main.prpl"), vm, subprocess.CompletedProcess([], *values), {})
        self.assertEqual(compare_engines(Path("main.prpl"), vm, vm, {}), "identical")
        with self.assertRaises(ValueError):
            spans([], ["program"], "local")

    def test_http_repeat_cannot_trade_latency_for_pipelining(self):
        def sample(one, pipelined):
            return {"metadata": {"binaries": {"prpl": "same"}}, "summary": {
                f"prpl-ping/{depth}": {"median_rps": rate, "noise_threshold_pct": 5}
                for depth, rate in [(1, one), (32, pipelined)]
            }}
        with contextlib.redirect_stdout(io.StringIO()):
            compare_repeat(sample(100, 100), sample(95, 105))
            with self.assertRaises(ValueError):
                compare_repeat(sample(100, 100), sample(94, 200))
            with self.assertRaises(ValueError):
                compare_repeat(sample(100, 100), sample(200, 94))

    def test_repeat_requires_new_trials_and_soak_from_same_checker(self):
        folder = ROOT / "benchmarks/http_ping"
        review = json.loads((folder / "report.json").read_text())
        recovery = json.loads((folder / "recovery.json").read_text())
        for name in ("baseline.json", "report.json", "failed-repeat.json"):
            previous = json.loads((folder / name).read_text())
            runs = [previous["runs"][0], *recovery["runs"][1:]]
            for part, value in (("runs", runs), ("soak", previous["soak"])):
                with self.subTest(name=name, part=part), self.assertRaisesRegex(ValueError, "reused measurements"):
                    check_repeat_evidence(review, {**recovery, part: value})
        duplicate = {**recovery["runs"][0], "pair": 2}
        with self.assertRaisesRegex(ValueError, "reused measurements"):
            check_repeat_evidence(review, {**recovery, "runs": [*recovery["runs"], duplicate]})
        recovery["metadata"]["checker_sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "different compiler source"):
            check_repeat_evidence(review, recovery)

    def test_coverage_blocks_each_crate_and_empty_branch_sets(self):
        for metric, bad in (("lines", [84, 100]), ("branches", [79, 100]), ("branches", [0, 0])):
            rows = {name: {"lines": [100, 100], "branches": [100, 100]} for name in CRATES}
            rows["prpl-check"][metric] = bad
            with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(ValueError):
                enforce(rows)

    def test_coverage_rejects_missing_crates_and_counters(self):
        for crate in CRATES:
            for missing in ("crate", "lines", "branches"):
                with self.subTest(crate=crate, missing=missing):
                    rows = {name: {"lines": [85, 100], "branches": [80, 100]} for name in CRATES}
                    if missing == "crate":
                        del rows[crate]
                    else:
                        del rows[crate][missing]
                    with contextlib.redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, crate):
                        enforce(rows)

    def test_noisy_candidate_cannot_relax_original_http_baseline(self):
        reviewed = json.loads((ROOT / "benchmarks/http_ping/report.json").read_text())
        with contextlib.redirect_stdout(io.StringIO()):
            compare_baseline(reviewed)
            row = reviewed["summary"]["prpl-ping/32"]
            row.update(median_rps=3_000_000, noise_threshold_pct=99)
            with self.assertRaisesRegex(ValueError, "regression"):
                compare_baseline(reviewed)

    def test_same_host_recovery_without_a_second_machine(self):
        folder = ROOT / "benchmarks/http_ping"
        command = [sys.executable, "-B", folder / "verify_report.py", "--archived-alpha3",
                   "--repeat"]
        result = subprocess.run([*command, folder / "recovery.json"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        for name, reason in [("failed-repeat.json", "regression"), ("report.json", "reused measurements")]:
            result = subprocess.run([*command, folder / name], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(reason, result.stderr)

    def test_recorded_failure_still_exceeds_the_reviewed_limit(self):
        folder = ROOT / "benchmarks/http_ping"
        reviewed = json.loads((folder / "report.json").read_text())
        failed = json.loads((folder / "failed-repeat.json").read_text())
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, "regression"):
            compare_repeat(reviewed, failed)


if __name__ == "__main__":
    unittest.main()

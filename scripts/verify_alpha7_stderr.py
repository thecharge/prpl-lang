"""Compare the original alpha.7 commands with a candidate in separate disposable suites."""

import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

import conformance_inputs as suite
from run_conformance import parse_headers
import verify_compatibility as compat


def original(directory):
    archive = subprocess.check_output([
        "git", "archive", compat.BASE_COMMIT, "tests/language/conformance", "tests/language/modules/iso.prpl",
    ], cwd=compat.ROOT)
    with tarfile.open(fileobj=io.BytesIO(archive)) as bundle:
        bundle.extractall(directory, filter="data")
    return directory / "tests/language"


def invoke(candidate, tree, env, path, command, flags):
    candidate.check_identity()
    result = subprocess.run([candidate.path, command, *flags], cwd=path.parent, env=env,
                            capture_output=True, timeout=100, text=True)
    return result.returncode, result.stderr.replace(str(tree.parent), "<work>"), result.stdout


def run(candidate, language):
    results = {}
    with suite.isolated_suite(candidate, language / "conformance") as (tree, env):
        for name, command in suite.inventory(tree).items():
            path = tree / name
            header = parse_headers(path.read_text())
            flags = ["--vm"] if command in ("run", "test") else []
            if command == "fmt":
                flags.append("--check")
            flags.append(str(path))
            if "level" in header:
                flags.extend(["--level", header["level"]])
            flags.extend(header.get("args", "").split())
            status, stderr, _ = invoke(candidate, tree, env, path, command, flags)
            results[name] = (status, stderr)
        path = tree / "iso.prpl"
        path.write_bytes((language / "modules/iso.prpl").read_bytes())
        for flags in [["--vm"], [], ["--tree-shake", "--optimize"]]:
            status, stderr, output = invoke(candidate, tree, env, path, "run", [*flags, str(path)])
            compat.require(status == 0 and output == "ADA@example.com\nDE89370400440532013000\nrejected\n",
                           f"Legacy std/iso output changed on {flags}")
            results["iso " + " ".join(flags)] = (status, stderr)
    return results


def trace(stderr):
    events = [json.loads(line) for line in stderr.splitlines()]
    spans = [event for event in events if "trace_id" in event]
    compat.require(len(spans) == 2 and spans[0]["trace_id"] == spans[1]["trace_id"], "Expected one trace")
    for event in spans:
        start = event.pop("start_time_unix_nano")
        end = event.pop("end_time_unix_nano")
        # VM durations use a monotonic clock. The two Unix timestamps are separate samples.
        duration = event.pop("duration_ns")
        compat.require(0 < start <= end and isinstance(duration, int) and duration >= 0, "Invalid timing")
        compat.require(len(event.pop("trace_id")) == 32, "Invalid trace ID")
    return events


def check_alpha8_migration(name, status, stderr, new_status, new_stderr):
    if name == "pkgs/noalias/main.prpl":
        compat.require(status == 3 and "E001" in stderr and (new_status, new_stderr) == (0, ""),
                       "Expected the original valid alias to become legal")
    elif name == "pkgs/settings_stream/main.prpl":
        compat.require(status == new_status == 0 and trace(stderr) == trace(new_stderr),
                       "Telemetry content changed")
    elif name in ("cases/sec_taint.prpl", "cases/typ_static_mix.prpl"):
        compat.require(status == new_status == 3 and stderr in new_stderr,
                       f"Expected original diagnostic preserved in {name}")
    elif name == "cases/sec_taint_safe.prpl":
        compat.require(status == 0 and new_status == 3 and "E005" in new_stderr,
                       "Expected alpha.7 2-arg db.query_with to report E005 under alpha.8 DSN arity")
    elif name == "cases/typ_overflow.prpl":
        compat.require(status == new_status == 2 and "F002: whole-number overflow (line 3)\n" == new_stderr,
                       "Expected plain-English F002 overflow diagnostic")
    elif name == "pkgs/cycle/main.prpl":
        compat.require(status == new_status == 3 and "E013: circular package import: a -> b -> a" in new_stderr,
                       "Expected detailed E013 cycle path diagnostic")
    else:
        return False
    return True


def compare(before, after):
    compat.require(before.keys() == after.keys(), "Suite inventory changed")
    for name, (status, stderr) in before.items():
        new_status, new_stderr = after[name]
        if not check_alpha8_migration(name, status, stderr, new_status, new_stderr):
            compat.require((status, stderr) == (new_status, new_stderr),
                           f"Diagnostic drift in {name}: {stderr!r} -> {new_stderr!r}")


def main(path):
    candidate = suite.Candidate(path, suite.digest(path))
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        compat.baseline(root, compat.BASE, True)
        previous = suite.Candidate(root / "prpl", compat.CLI_DIGEST)
        codes = compat.compare_diagnostics(previous.path, path)
        language = original(root)
        before = run(previous, language)
        after = run(candidate, language)
        compare(before, after)
        print(f"Matched {len(codes)} catalog entries and replayed {len(before)} commands.")
        print("Checked the alias migration separately and validated trace timing and identity.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).absolute())

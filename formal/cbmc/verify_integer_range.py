"""Verify the C11 predicate used by native builds and exercise its endpoints."""

import os
import json
from pathlib import Path
import shutil
import subprocess
import tomllib
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[1] / "crates/prpl-backend-c11/c_src/range_i64.c"
HARNESS = HERE / "harness_integer_range.c"
PROPERTY = "signed range membership"


def verify_result(report, code, expect_counterexample):
    results = [prop for item in report for prop in item.get("result", [])]
    matches = [prop for prop in results if prop["description"] == PROPERTY]
    if len(matches) != 1:
        raise ValueError(f"Expected one CBMC result for {PROPERTY!r}.")
    signed_range = matches[0]
    if expect_counterexample:
        if code != 10 or signed_range["status"] != "FAILURE" or not signed_range.get("trace"):
            raise ValueError("CBMC did not produce the expected endpoint counterexample.")
    elif code != 0 or any(prop["status"] != "SUCCESS" for prop in results):
        raise ValueError("CBMC did not prove the candidate integer range.")


def run_cbmc(directory, expect_counterexample, timeout):
    args = ["cbmc", HARNESS.name, "--function", "main", "--json-ui", "--trace"]
    if not shutil.which("cbmc"):
        image = subprocess.check_output([HERE.parents[1] / "docker/toolchain-image"], text=True).strip()
        args = ["docker", "run", "--rm", "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"), "--pull=never", "--network=none",
                "-v", f"{directory}:/proof:ro", "-w", "/proof", image, *args]
    result = subprocess.run(args, cwd=directory, capture_output=True, text=True, timeout=timeout)
    if result.returncode not in (0, 10):
        raise RuntimeError(f"CBMC exited {result.returncode}: {result.stderr or result.stdout}")
    verify_result(json.loads(result.stdout), result.returncode, expect_counterexample)


def endpoint_mutations(source):
    """Mutate the two inclusive operators in the actual C predicate."""
    from ast_grep_py import SgRoot

    root = SgRoot(source, "c").root()
    operators = [node.field("operator") for node in root.find_all(kind="binary_expression")]
    for inclusive, strict in ((">=", ">"), ("<=", "<")):
        matches = [op for op in operators if op.kind() == inclusive]
        if len(matches) != 1:
            raise ValueError(f"Expected one {inclusive} operator in the signed range predicate.")
        yield strict, root.commit_edits([matches[0].replace(strict)])


def main():
    with (HERE / "range.toml").open("rb") as stream:
        timeout = tomllib.load(stream)["timeout_seconds"]
    source = SOURCE.read_text()
    scratch = HERE.parents[1] / "target/tmp"
    scratch.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="range-proof-", dir=scratch) as work:
        directory = Path(work) / "input"
        directory.mkdir(mode=0o755)
        shutil.copyfile(HARNESS, directory / HARNESS.name)
        candidate = directory / SOURCE.name
        candidate.write_text(source)
        run_cbmc(directory, False, timeout)
        print("CBMC proved membership for all signed 64-bit values and optional endpoints.")
        for strict, mutant in endpoint_mutations(source):
            candidate.write_text(mutant)
            run_cbmc(directory, True, timeout)
            print(f"CBMC found a counterexample for {strict}.")


if __name__ == "__main__":
    main()

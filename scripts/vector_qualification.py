"""Bind a successful same-host comparison and mixed-load test to a release compiler."""

import argparse
import re
from pathlib import Path
import subprocess
import tempfile

from vector_reports import FILTERS, LARGE_MIN_KIB, available_kib, reports
from vector_inputs import verify_inputs
from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal

PURPOSE = "vector-dbpedia-100k"
RUNNER = ROOT / "target/delivery/vector-runner"
BENCH = ROOT / "benchmarks/vector_db"
FILES = {
    "100K": {
        "tests.jsonl": "e04882b681de2650a79e05c5302935e01a81fed2438da54a8c0b0a70539448b6",
        "vectors.npy": "1836616fc92894a899798e1998f698f2d4d39b8e13bb162c95e9f96a933e5dfb",
    },
    "1M": {
        "tests.jsonl": "ffa7fbc20d451266a26232fc250fcbbc154d3ba406845cbcc638ebdb837fa747",
        "vectors.npy": "5605c09cc553e7fea38cbf025622ab48097edaf4a6f817d85f39579b67c579c9",
    },
}


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def identity(compiler):
    if git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("Vector qualification requires a clean checkout")
    return dict(commit=git("rev-parse", "HEAD"), tree=git("rev-parse", "HEAD^{tree}"),
                compiler=digest(compiler), workspace=digest(ROOT / "site/benchmarks/vector_db.zip"),
                runner=digest(BENCH / "runner.sha256"), data=FILES)


def compare_all(binary, destination, capacity):
    destination.mkdir()
    (destination / "available-kib").write_text(str(capacity))
    command = ["node", BENCH / "compare.mjs", binary, RUNNER]
    python = RUNNER / ".venv/bin/python"
    env = dict(PYTHONPATH=str(RUNNER), OPENBLAS_NUM_THREADS="2")
    subprocess.run([python, "-B", BENCH / "score_gate.py", binary, RUNNER], check=True, env=env)
    subprocess.run([python, "-B", BENCH / "prefix_gate.py", binary, RUNNER, destination / "prefix.jsonl"], check=True, env=env)
    subprocess.run([*command, "100K", destination / "100K"], check=True)
    for action in ("filtered_inputs.py", "check_filtered.py"):
        subprocess.run([python, "-B", BENCH / action, RUNNER], check=True, env=env)
    for count in FILTERS:
        subprocess.run([*command, "100K", destination / count, count], check=True)
    if capacity >= LARGE_MIN_KIB:
        subprocess.run([*command, "1M", destination / "1M"], check=True)


def qualify(compiler, inputs, receipt):
    capacity = available_kib()
    required = FILES if capacity >= LARGE_MIN_KIB else {"100K": FILES["100K"]}
    verify_inputs(RUNNER, required)
    receipt.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=receipt.parent) as work:
        binary = Path(work) / "server"
        destination = Path(work) / "results"
        source = ROOT / "examples/vector_db/server/mini_qdrant_server.prpl"
        subprocess.run([compiler, "build", "--optimize", source, "-o", binary], check=True)
        executable = digest(binary)
        compare_all(binary, destination, capacity)
        with (destination / "soak.log").open("xb") as log:
            subprocess.run(["node", BENCH / "soak.mjs", binary], check=True, stdout=log)
        if identity(compiler) != inputs or digest(binary) != executable:
            raise ValueError("Candidate changed during comparison")
        verify_inputs(RUNNER, required)
        hashes = reports(destination)
        folder = receipt.parent / fingerprint(hashes)
        destination.rename(folder)
        seal(receipt, PURPOSE, dict(inputs=inputs, server=executable, files=hashes))


def verify(inputs, receipt):
    payload = load(receipt, PURPOSE)
    if payload["inputs"] != inputs:
        raise ValueError("Stale vector qualification")
    if not re.fullmatch(r"[a-f0-9]{64}", payload.get("server", "")):
        raise ValueError("Missing server executable digest")
    files = payload["files"]
    if reports(receipt.parent / fingerprint(files)) != files:
        raise ValueError("Changed benchmark results")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("qualify", "verify"))
    parser.add_argument("compiler", type=Path)
    args = parser.parse_args()
    compiler = args.compiler.absolute()
    inputs = identity(compiler)
    receipt = CACHE / PURPOSE / fingerprint(inputs) / "receipt.json"
    if args.action == "qualify":
        qualify(compiler, inputs, receipt)
    verify(inputs, receipt)
    print("Verified same-host DBpedia 100K and mixed-load results for", inputs["commit"])


if __name__ == "__main__":
    main()

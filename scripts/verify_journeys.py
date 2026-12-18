"""Run each required editor and documentation journey and retain its observed result."""

from pathlib import Path
import argparse
import json
import subprocess
import tempfile

from verify_release_assets import digest

ROOT = Path(__file__).resolve().parents[1]
JOURNEYS = {
    "cli": (["python3", "-B", "scripts/verify_quickstart.py", "{cli}"],
            "Verified the README and developer reference against fresh projects."),
    "native-lsp": (["node", "web/test_csv_protocol.mjs", "{cli}"],
                   "Native and WASM language servers passed the typed CSV protocol checks."),
    "desktop": (["scripts/verify_vscode.sh", "{cli}"],
                "VS Code passed typed CSV, spelling, starter completion, and debugger startup with a conflicting workspace setting."),
    "browser": (["node", "web/test_csv_editor.mjs"],
                "The editor completed typed CSV fields, showed inferred types, cleared diagnostics, and refreshed AST spans after undo."),
    "container": (["scripts/dev_ide.sh", "--check-only", "--candidate", "{cli}"],
                  "The container passed its sandbox, editor, and typed CSV checks."),
    "docs": (["python3", "-B", "scripts/verify_lessons.py", "{cli}"],
             "Both engines passed the starter, typed CSV, invalid count, and recovery."),
}


def execute(name, command, expected, directory):
    log = directory / (name + ".log")
    with log.open("wb") as stream:
        result = subprocess.run(command, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT)
    output = log.read_text(errors="replace")
    print(output, end="", flush=True)
    return {"exit": result.returncode, "observed": expected in output.splitlines(),
            "log_sha256": digest(log)}


def verify(directory, identity):
    data = json.loads((directory / "results.json").read_text())
    if data["candidate"] != identity or set(data["journeys"]) != set(JOURNEYS):
        raise ValueError("Missing journey or mismatched candidate")
    for name, result in data["journeys"].items():
        log = directory / (name + ".log")
        if result["exit"] != 0 or result["observed"] is not True or digest(log) != result["log_sha256"]:
            raise ValueError(f"Failed journey: {name}")
        if JOURNEYS[name][1] not in log.read_text(errors="replace").splitlines():
            raise ValueError(f"Missing success result for {name}")


def run(cli, directory):
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    dirty = bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT))
    identity = {"commit": revision, "dirty": dirty, "compiler_sha256": digest(cli)}
    results = {}
    print(f"Journey results: {directory}", flush=True)
    for name, (command, expected) in JOURNEYS.items():
        result = execute(name, [arg.format(cli=cli) for arg in command], expected, directory)
        results[name] = result
        (directory / "results.json").write_text(json.dumps({"candidate": identity, "journeys": results}, indent=2))
        if result["exit"] or not result["observed"]:
            raise ValueError(f"Failed or missing result for {name}")
    verify(directory, identity)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    args = parser.parse_args()
    evidence = ROOT / "target/delivery"
    evidence.mkdir(parents=True, exist_ok=True)
    run(args.compiler.resolve(strict=True), Path(tempfile.mkdtemp(dir=evidence, prefix="journeys.")))

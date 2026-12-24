"""Identify the compiler, tested inputs, host and tool versions at a qualification boundary."""
import json
from pathlib import Path
import platform
import subprocess
import sys

from release_receipts import digest, encode


def command(*args):
    return subprocess.check_output(args, text=True, timeout=30).strip()


def cpu():
    path = Path("/proc/cpuinfo")
    if path.exists():
        for line in path.read_text().splitlines():
            if line.partition(":")[0].strip() in {"model name", "Hardware"}:
                return line.partition(":")[2].strip()
    return platform.processor() or platform.machine()


def identity(compiler, data):
    return {
        "compiler": digest(compiler),
        "data": data,
        "host": {"os": platform.system(), "kernel": platform.release(),
                 "arch": platform.machine(), "cpu": cpu(), "libc": list(platform.libc_ver())},
        "tools": {name: command(name, flag) for name, flag in (
            ("cargo", "-V"), ("rustc", "-vV"), ("zig", "version"), ("node", "--version"),
            ("python3", "--version"), ("cc", "-dumpfullversion"))},
    }


def delivery(compiler):
    # The caller also checks for modified files at each boundary.
    data = {"revision": command("git", "rev-parse", "--verify", "HEAD"),
            "tree": command("git", "rev-parse", "--verify", "HEAD^{tree}")}
    return identity(compiler, data)


def check(recorded, current):
    if encode(recorded) != encode(current):
        raise ValueError("Qualification identity changed")


def main():
    action, compiler, root, *stages = sys.argv[1:]
    folder = Path(root)
    current = delivery(Path(compiler))
    if action == "begin" and not stages:
        with (folder/"identity.json").open("xb") as file:
            file.write(encode(current))
        return
    check(json.loads((folder/"identity.json").read_bytes()), current)
    if action == "check" and not stages:
        return
    if action == "record" and len(stages) == 1:
        with (folder/"identities.jsonl").open("ab") as file:
            file.write(encode({"stage": stages[0], **current})+b"\n")
        return
    if action != "verify" or not stages:
        raise ValueError("Unknown identity check")
    expected = b"".join(encode({"stage": stage, **current})+b"\n" for stage in stages)
    if (folder/"identities.jsonl").read_bytes() != expected:
        raise ValueError("Missing or altered delivery stage identity")


if __name__ == "__main__":
    main()

"""Verify the typed route with a specified PRPL candidate and isolated bad variants."""

import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

from run import ROOT

PRPL = Path(sys.argv[1]).resolve()
EXAMPLE = ROOT / "examples/http_ping/main.prpl"
EXPECTED = "pong\nnot found\n"


def run(*cmd, exit_code=0, contains=""):
    result = subprocess.run(
        cmd, capture_output=True, text=True, timeout=90, cwd=ROOT, check=False
    )
    output = result.stdout + result.stderr
    if result.returncode != exit_code or contains not in output:
        raise RuntimeError(f"{cmd} returned {result.returncode}\n{output}")
    print(output, end="")
    return output


def verify_mutations(source):
    mutations = run(PRPL, "mutate", "--min", "90", EXAMPLE, contains="mutation score:")
    for line in mutations.splitlines():
        if line.startswith("SURVIVED"):
            match = re.match(
                r"SURVIVED main.prpl:(\d+): the statement was removed", line
            )
            if (
                not match
                or source.splitlines()[int(match[1]) - 1].strip()
                != "print(start(args))"
            ):
                raise ValueError(line)


def verify(tmp):
    source = EXAMPLE.read_text()
    audit = json.loads(run(PRPL, "sec", "--json", EXAMPLE.parent))
    if (
        audit["findings"]
        or audit["capabilities"]
        != "fs=none net=true exec=false env=false ffi=false gpu=false stage=false"
    ):
        raise ValueError("unexpected server permissions or security findings")
    run(PRPL, "check", "--level", "2", EXAMPLE)
    run(
        PRPL,
        "test",
        "--coverage",
        EXAMPLE,
        contains="5 passed, 0 failed, in both memory backends",
    )
    run(PRPL, "test", EXAMPLE, contains="5 passed, 0 failed (native C11")
    run(PRPL, "test", "--fuzz", EXAMPLE, contains="0 crashes")
    proof = run(PRPL, "prove", EXAMPLE, contains="3 proved, 0 not proved")
    if proof.count("1 obligation(s)") != 3:
        raise ValueError("expected three nonempty obligations")
    verify_mutations(source)
    if run(PRPL, "run", "--vm", "--level", "2", EXAMPLE) != EXPECTED:
        raise ValueError("VM output")
    server = tmp / "server"
    run(PRPL, "build", "--level", "2", EXAMPLE, "-o", server)
    if run(server) != EXPECTED:
        raise ValueError("native output")
    subprocess.run(
        [sys.executable, "-B", Path(__file__).with_name("test_wire.py"), server],
        check=True,
        timeout=40,
    )
    variant = tmp / "main.prpl"
    manifest = EXAMPLE.with_name("pkg.toml").read_text()
    variant.write_text(source)
    (tmp / "pkg.toml").write_text(manifest.replace("net = true", "net = false"))
    run(PRPL, "check", "--level", "2", variant, exit_code=3, contains="E015")
    (tmp / "pkg.toml").write_text(manifest)
    run(PRPL, "check", "--level", "2", variant)
    # Both type arguments must survive field access and native code generation.
    variant.write_text("""type Pair<K,V> = { key: K, value: V }
fn pair_value<K,V>(pair: Pair<K,V>): V { return pair.value }
let pair: Pair<text,int> = { key: "code", value: 200 }
let code: int = pair_value(pair)
print(code)
""")
    for mode in (["--vm"], []):
        if run(PRPL, "run", *mode, "--level", "2", variant) != "200\n":
            raise ValueError("two-parameter accessor")

    for original, replacement, witness in (
        ("port >= 1024", "port >= 1025", "p = 1024"),
        ("return 200", "return 201", "hit = true"),
        ("return 404", "return 405", "hit = false"),
        ("payload(r) == n", "payload(r) == 0", "n ="),
    ):
        variant.write_text(source.replace(original, replacement, 1))
        output = run(PRPL, "prove", variant, exit_code=1, contains="Counterexample:")
        if witness not in output:
            raise ValueError(witness)
    for original, replacement in (
        ("return route.payload", "return 42"),
        ('payload: "pong"', "payload: 42"),
        ("route: Route<text>", "route: Route<text,int>"),
        ("http.serve_fixed(config.port", 'http.serve_fixed("8080"'),
    ):
        variant.write_text(source.replace(original, replacement, 1))
        run(PRPL, "check", "--level", "2", variant, exit_code=3, contains="E005")
    variant.write_text(source.replace("print(start(args))", ""))
    run(PRPL, "build", "--level", "2", variant, "-o", tmp / "silent")
    if run(tmp / "silent") != "":
        raise ValueError("entrypoint deletion was not observed")
    run(PRPL, "check", "--level", "2", EXAMPLE)
    print("Typed route, wire suite, proof witnesses and entrypoint control passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        verify(Path(work))

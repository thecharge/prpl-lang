"""Run a generated C11 image under the repository's instrumented runtime checks."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
MEMORY_ENGINES = ("tree", "slab", "heap")


def instrumented(cli, source, env, engine, harness=None):
    """Check that the requested engine reached emission and both sanitizers were linked."""
    work = source.parent
    program = work / "main.c"
    subprocess.run([cli, "build", "--level", "2", "--mem-engine", engine, "--emit-c", source,
                    "-o", program], cwd=work, env=env, check=True, timeout=60)
    with program.open() as generated:
        header = generated.readline().strip()
    if header != f"#define PRPL_MEM_ENGINE_{engine.upper()} 1":
        raise AssertionError(f"Expected {engine}, generated {header}")
    runner = ROOT / "scripts" / "run_c11_sanitizer.sh"
    return subprocess.run(["bash", runner, "address,undefined", work / "checked",
                           "-fno-pie", "-no-pie", "-Wno-unused-function", "-I.", harness or program],
                          cwd=work, env=env, text=True, timeout=120, capture_output=True)

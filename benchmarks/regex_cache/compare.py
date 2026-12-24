"""Swap just the C11 cache in a candidate-generated program and exercise eight lanes."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from qualification_identity import identity
from release_receipts import digest

HERE = Path("benchmarks/regex_cache")
SOURCE = HERE / "match.prpl"
PROBE = HERE / "lanes.c"
EXECUTOR = Path("crates/prpl-backend-c11/c_src/std_grep_exec.c")
RELEASE = "058595f946c99b62670a3631e5175cffc6f1357d"
BASELINE = "505b194aee95ec9e4ef0ee82a03796d1f57a1c7a78d88106326f8b3576a7fbac"


def output(*args):
    return subprocess.check_output(args, timeout=180, text=True)


def versions(compiler, work):
    runtime = work / "runtime.c"
    output(compiler, "build", "--level", "2", "--emit-c", SOURCE, "-o", runtime)
    text = runtime.read_text()
    old = output("git", "show", f"{RELEASE}:{EXECUTOR}")
    new = EXECUTOR.read_text()
    if hashlib.sha256(old.encode()).hexdigest() != BASELINE or text.count(new) != 1:
        raise ValueError("Cannot isolate cache for this compiler")
    # Keep one matcher and dispatcher. Only replace cache storage and lookup.
    begin = new.index("/* Match scratch stays local")
    end = new.index("/* A rejected pattern", begin)
    cache = old[old.rindex("typedef struct {", 0, old.index("} prpl_rx_tls_slot;")):
                old.index("static prpl_val_t pv_regex_is_match(")]
    adapter = """static bool prpl_rx_cached_result(prpl_utext_t pat, prpl_utext_t hay,
                                 bool icase, prpl_val_t *out) {
        const prpl_rx_prog_t *p = prpl_rx_cached_compile(pat.ptr, (size_t)pat.len, icase);
        if (!p) return false;
        *out = pv_bool(prpl_rx_match_line(p, &g_prpl_rx_vm, (const uint8_t *)hay.ptr,
                                           (size_t)hay.len));
        return true;
    }
    """
    prefix, suffix = text.split(new[begin:end])
    baseline = prefix + cache + adapter + suffix
    if baseline.replace(cache + adapter, new[begin:end]) != text:
        raise ValueError("Unrelated executor changes in comparison")
    return baseline, text


def run(work, runtime, flags, compiler=("cc",)):
    (work / "runtime.c").write_text(runtime)
    binary = work / "probe"
    output(*compiler, "-std=c11", *flags, "-I", work, PROBE, "-lm", "-pthread", "-o", binary)
    one, full, scratch = map(int, output(binary).split())
    return {"one_pattern": one, "full_cache": full, "lane_scratch": scratch}


def parity(compiler):
    output(compiler, "fmt", "--check", SOURCE)
    output(compiler, "spell", "--check", SOURCE)
    output(compiler, "check", "--level", "2", SOURCE)
    for flags in (["--vm"], ["--backend", "c11"], ["--backend", "llvm"]):
        result = output(compiler, "run", "--level", "2", *flags, SOURCE, "--",
                        "ticket8", "ticket42", "ticket[0-9]", "none")
        if result.splitlines() != ["true true", "true false", "false true", "false false"]:
            raise ValueError(f"Mismatch for {flags}: {result}")
        bad = subprocess.run([compiler, "run", "--level", "2", *flags, SOURCE, "--", "("],
                             text=True, capture_output=True, timeout=180, check=False)
        if bad.returncode <= 0 or "F010: invalid regular expression" not in bad.stderr or "line 5" not in bad.stderr:
            raise ValueError(f"Rejected pattern in {flags}: {bad}")


def main(compiler, work):
    paths = (SOURCE, PROBE, EXECUTOR, HERE / "compare.py", EXECUTOR.with_name("std_regex_engine.c"),
             EXECUTOR.with_name("regex_match.c"), Path("crates/prpl-constants/src/regex.rs"),
             Path("crates/prpl-backend-c11/build.rs"))
    report = identity(compiler, {str(path): digest(path) for path in paths})
    report["data"]["alpha7_executor"] = BASELINE
    old, new = versions(compiler, work)
    baseline = run(work, old, ["-O2", "-DBASELINE"])
    candidate = run(work, new, ["-O2"])
    sanitized = run(work, new, ["-O1", "-g", "-no-pie", "-fsanitize=address,undefined",
                                "-fno-sanitize-recover=all"])
    threaded = run(work, new, ["-O1", "-g", "-fsanitize=thread"], ("zig", "cc"))
    if (candidate != threaded or candidate != sanitized or baseline["lane_scratch"] != candidate["lane_scratch"]
            or not 0 < candidate["one_pattern"] < candidate["full_cache"] < baseline["full_cache"]):
        raise ValueError((baseline, candidate, sanitized))
    parity(compiler)
    report.update(lanes=8, alpha7=baseline, candidate=candidate)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        main(Path(sys.argv[1]).resolve(), Path(folder))

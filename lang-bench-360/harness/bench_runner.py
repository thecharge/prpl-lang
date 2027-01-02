#!/usr/bin/env python3
"""Automated 7-language 360-degree benchmark harness (runs inside Docker)."""
from __future__ import annotations

import hashlib
import json
import math
import os
import platform
import re
import shutil
import statistics
import subprocess
import time
import tomllib
from pathlib import Path

import reference
import results_table

BENCH_DIR = Path("/bench")
WORKLOADS_DIR = BENCH_DIR / "workloads"
BUILD_DIR = Path("/tmp/bench_bins")
DATA_DIR = Path("/tmp/bench_data")
FULL_NDJSON = DATA_DIR / "telemetry_512mb.ndjson"
CACHE_DIR = Path("/bench-cache")
SEED_RESULTS = Path("/inputs/results.json")


def run_cmd(cmd: str | list[str], cwd: Path | None = None, timeout: int = 300) -> tuple[int, str, str, float]:
    t0 = time.perf_counter()
    p = subprocess.run(
        cmd,
        cwd=str(cwd) if cwd else None,
        shell=isinstance(cmd, str),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=timeout,
    )
    dt_ms = (time.perf_counter() - t0) * 1000.0
    return p.returncode, p.stdout.strip(), p.stderr.strip(), dt_ms


def detect_hardware() -> dict:
    cpu_model = "unknown"
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                cpu_model = line.split(":", 1)[1].strip()
                break
    except Exception:
        pass
    mem_gb = 0.0
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                mem_gb = round(int(line.split()[1]) / (1024 * 1024), 1)
                break
    except Exception:
        pass
    return {
        "cpu_model": cpu_model,
        "logical_cpus": os.cpu_count() or 1,
        "ram_gib": mem_gb,
        "kernel": platform.release(),
        "arch": platform.machine(),
        "os": "Ubuntu 24.04 LTS (Docker container)",
    }


def detect_toolchains() -> dict[str, dict]:
    def ver(cmd: str) -> str:
        rc, out, err, _ = run_cmd(cmd)
        txt = (out or err).splitlines()
        return txt[0].strip() if rc == 0 and txt else "unavailable"

    return {
        "c": {"name": "C", "compiler": ver("gcc --version"), "alt_compiler": ver("clang --version"), "status": "verified"},
        "rust": {"name": "Rust", "compiler": ver("rustc --version"), "status": "verified"},
        "zig": {"name": "Zig", "compiler": f"zig {ver('zig version')}", "status": "verified"},
        "c3": {"name": "C3", "compiler": ver("c3c --version"), "status": "verified"},
        "odin": {"name": "Odin", "compiler": ver("odin version"), "status": "verified"},
        "prpl": {"name": "PRPL", "compiler": ver("prpl --version"), "status": "verified"},
        "blood": {"name": "Blood", "compiler": ver("blood --version"), "status": "verified"},
    }


def build_specs() -> list[dict]:
    """Build recipes for all 7 executable languages x 6 workloads x 2 phases."""
    specs = []
    workloads = ["w1_ingest", "w2_signal", "w3_ledger", "w4_concurrent", "w5_edge", "w6_radix"]

    for w in workloads:
        # C
        specs.append({
            "lang": "c", "workload": w, "phase": "baseline",
            "cmd": f"gcc -O2 {WORKLOADS_DIR}/{w}/c/baseline.c -o {BUILD_DIR}/c_{w}_base -lpthread",
            "bin": BUILD_DIR / f"c_{w}_base",
        })
        c_opt_flags = "-Os -flto -s" if w == "w5_edge" else "-O3 -march=native -flto"
        specs.append({
            "lang": "c", "workload": w, "phase": "optimized",
            "cmd": f"gcc {c_opt_flags} {WORKLOADS_DIR}/{w}/c/optimized.c -o {BUILD_DIR}/c_{w}_opt -lpthread",
            "bin": BUILD_DIR / f"c_{w}_opt",
        })
        # Rust
        specs.append({
            "lang": "rust", "workload": w, "phase": "baseline",
            "cmd": f"rustc -O {WORKLOADS_DIR}/{w}/rust/baseline.rs -o {BUILD_DIR}/rust_{w}_base",
            "bin": BUILD_DIR / f"rust_{w}_base",
        })
        rust_opt = "-C opt-level=z -C lto=fat -C codegen-units=1 -C strip=symbols" if w == "w5_edge" else "-C opt-level=3 -C target-cpu=native -C lto=fat -C codegen-units=1"
        specs.append({
            "lang": "rust", "workload": w, "phase": "optimized",
            "cmd": f"rustc {rust_opt} {WORKLOADS_DIR}/{w}/rust/optimized.rs -o {BUILD_DIR}/rust_{w}_opt",
            "bin": BUILD_DIR / f"rust_{w}_opt",
        })
        # Zig
        specs.append({
            "lang": "zig", "workload": w, "phase": "baseline",
            "cmd": f"zig build-exe -O ReleaseSafe -lc {WORKLOADS_DIR}/{w}/zig/baseline.zig -femit-bin={BUILD_DIR}/zig_{w}_base",
            "bin": BUILD_DIR / f"zig_{w}_base",
        })
        zig_opt = "-O ReleaseSmall -lc" if w == "w5_edge" else "-O ReleaseFast -mcpu=native -lc"
        specs.append({
            "lang": "zig", "workload": w, "phase": "optimized",
            "cmd": f"zig build-exe {zig_opt} {WORKLOADS_DIR}/{w}/zig/optimized.zig -femit-bin={BUILD_DIR}/zig_{w}_opt",
            "bin": BUILD_DIR / f"zig_{w}_opt",
        })
        # C3
        specs.append({
            "lang": "c3", "workload": w, "phase": "baseline",
            "cmd": f"c3c compile -O2 {WORKLOADS_DIR}/{w}/c3/baseline.c3 -o {BUILD_DIR}/c3_{w}_base",
            "bin": BUILD_DIR / f"c3_{w}_base",
        })
        c3_opt = "-Oz" if w == "w5_edge" else "-O5"
        specs.append({
            "lang": "c3", "workload": w, "phase": "optimized",
            "cmd": f"c3c compile {c3_opt} {WORKLOADS_DIR}/{w}/c3/optimized.c3 -o {BUILD_DIR}/c3_{w}_opt",
            "bin": BUILD_DIR / f"c3_{w}_opt",
        })
        # Odin
        specs.append({
            "lang": "odin", "workload": w, "phase": "baseline",
            "cmd": f"odin build {WORKLOADS_DIR}/{w}/odin/baseline.odin -file -o:speed -out:{BUILD_DIR}/odin_{w}_base",
            "bin": BUILD_DIR / f"odin_{w}_base",
        })
        odin_opt = "-o:size -no-bounds-check" if w == "w5_edge" else "-o:aggressive -no-bounds-check"
        specs.append({
            "lang": "odin", "workload": w, "phase": "optimized",
            "cmd": f"odin build {WORKLOADS_DIR}/{w}/odin/optimized.odin -file {odin_opt} -out:{BUILD_DIR}/odin_{w}_opt",
            "bin": BUILD_DIR / f"odin_{w}_opt",
        })
        # PRPL
        prpl_dir = WORKLOADS_DIR / w / "prpl"
        opt_src = "optimized.prpl" if (prpl_dir / "optimized.prpl").is_file() else "baseline.prpl"
        specs.append({
            "lang": "prpl", "workload": w, "phase": "baseline",
            "cmd": f"prpl build baseline.prpl -o {BUILD_DIR}/prpl_{w}_base",
            "cwd": prpl_dir,
            "bin": BUILD_DIR / f"prpl_{w}_base",
        })
        opt_flags = "--mem-engine tree" if w == "w1_ingest" else "--backend llvm --simd avx512 --mem-engine tree"
        specs.append({
            "lang": "prpl", "workload": w, "phase": "optimized",
            "cmd": f"prpl build {opt_flags} {opt_src} -o {BUILD_DIR}/prpl_{w}_opt",
            "cwd": prpl_dir,
            "bin": BUILD_DIR / f"prpl_{w}_opt",
        })
        # Blood
        b_base_dir = Path(f"/tmp/blood_build_{w}_base")
        b_opt_dir = Path(f"/tmp/blood_build_{w}_opt")
        b_base_dir.mkdir()
        for f in (WORKLOADS_DIR / w / "blood").glob("*.blood"):
            shutil.copy2(f, b_base_dir / f.name)
        b_opt_dir.mkdir()
        opt_src_dir = WORKLOADS_DIR / w / "blood" / "opt"
        src_for_opt = opt_src_dir if opt_src_dir.is_dir() else (WORKLOADS_DIR / w / "blood")
        for f in src_for_opt.glob("*.blood"):
            shutil.copy2(f, b_opt_dir / f.name)

        specs.append({
            "lang": "blood", "workload": w, "phase": "baseline",
            "cmd": f"blood build --release --opt 2 -o {BUILD_DIR}/blood_{w}_base",
            "cwd": b_base_dir,
            "bin": BUILD_DIR / f"blood_{w}_base",
        })
        blood_opt_flag = "--opt z --lto full" if w == "w5_edge" else "--opt 3 --lto full"
        specs.append({
            "lang": "blood", "workload": w, "phase": "optimized",
            "cmd": f"blood build --release {blood_opt_flag} -o {BUILD_DIR}/blood_{w}_opt",
            "cwd": b_opt_dir,
            "bin": BUILD_DIR / f"blood_{w}_opt",
        })

    return specs


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


CODE_TOKEN_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*|[0-9]+|[^\s\w]")


def measure_source_tokens(workloads_dir: Path, languages: tuple[str, ...]) -> dict[str, dict]:
    """Measure deterministic source size, chars/4 BPE estimate, and lexical tokens per language."""
    workloads = ("w1_ingest", "w2_signal", "w3_ledger", "w4_concurrent", "w5_edge", "w6_radix")
    measured: dict[str, dict] = {}
    for lang in languages:
        total_chars = 0
        total_code = 0
        total_files = 0
        by_workload: dict[str, dict] = {}
        for work in workloads:
            lang_dir = workloads_dir / work / lang
            files = sorted(p for p in lang_dir.rglob("*") if p.is_file()) if lang_dir.is_dir() else []
            chars = 0
            code_toks = 0
            for path in files:
                src = path.read_text(encoding="utf-8")
                chars += len(src)
                code_toks += len(CODE_TOKEN_RE.findall(src))
            by_workload[work] = {"chars": chars, "llm_tokens": round(chars / 4), "code_tokens": code_toks}
            total_chars += chars
            total_code += code_toks
            total_files += len(files)
        measured[lang] = {
            "chars": total_chars,
            "llm_tokens": round(total_chars / 4),
            "code_tokens": total_code,
            "files": total_files,
            "by_workload": by_workload,
        }
    return measured


def input_digests(root: Path) -> dict[str, str]:
    files = sorted((root / "workloads").rglob("*"))
    files.extend(sorted((root / "harness").glob("*.py")))
    files.append(root / "harness/historical_estimates.json")
    return {str(path.relative_to(root)): digest(path) for path in files if path.is_file()}


def verify_candidate(path: Path, expected: str) -> str:
    actual = digest(path)
    if actual != expected:
        raise ValueError(f"PRPL binary mismatch: expected {expected}, found {actual}")
    return actual


def checked(cmd, cwd=None, timeout=300):
    rc, out, err, duration = run_cmd(cmd, cwd=cwd, timeout=timeout)
    if rc:
        raise RuntimeError(f"{cmd} failed ({rc}): {err or out}")
    return out, err, duration


def verify_roster(toolchains: dict, roster: list[dict]) -> None:
    configured = {target["id"] for target in roster}
    if configured != set(toolchains) or len(configured) != len(roster) or len(roster) != 7:
        raise ValueError("toolchain roster changed or has duplicate IDs")
    for language, tool in toolchains.items():
        if "unavailable" in tool["compiler"] or tool["status"] != "verified":
            raise ValueError(f"{language} compiler unavailable")


def measure_binary_sizes(binary: Path) -> dict:
    stripped = binary.with_suffix(".stripped")
    compressed = binary.with_suffix(".zst")
    checked(["strip", "--strip-all", "-o", str(stripped), str(binary)])
    checked(["zstd", "-19", "-f", "-q", str(stripped), "-o", str(compressed)])
    return {
        "raw_bytes": binary.stat().st_size,
        "stripped_bytes": stripped.stat().st_size,
        "zstd_bytes": compressed.stat().st_size,
    }


def compile_variant(spec: dict) -> dict:
    binary = spec["bin"]
    times = []
    for _ in range(2):
        _, _, duration = checked(spec["cmd"], cwd=spec.get("cwd"))
        if not binary.is_file():
            raise RuntimeError(f"compiler did not produce {binary}")
        times.append(round(duration, 1))
    print(f"{binary.name}: first build {times[0]} ms, rebuild {times[1]} ms")
    return {
        "cold_compile_ms": times[0],
        "incr_compile_ms": times[1],
        "binary_sha256": digest(binary),
        **measure_binary_sizes(binary),
    }


def check_proof() -> dict:
    proof, _, ms = checked(["prpl", "prove", "baseline.prpl"], cwd=WORKLOADS_DIR / "w3_ledger" / "prpl")
    if not proof.startswith("PROVED ledger transfer") or not proof.endswith("1 proved, 0 not proved"):
        raise ValueError(f"missing W3 proof: {proof}")
    return {"passed": True, "time_ms": round(ms, 1), "output": proof}


def check_output(workload: str, output: str, expected: str, command: list[str]) -> None:
    if workload == "w4_concurrent":
        output = re.sub(r" p99_ns=[0-9]+$", "", output)
    if output != expected:
        raise ValueError(f"{command}: got {output!r}, expected {expected!r}")


def command_for(spec: dict, arg: str) -> list[str]:
    return [str(spec["bin"])] + ([arg] if arg else [])


def validate_workers(work: str, evidence: dict) -> None:
    label = work[:2].upper()
    cap, allowance, active = (evidence[k] for k in ("worker_cap", "worker_allowance", "active_workers"))
    if any(type(n) is not int for n in (cap, allowance, active)):
        raise ValueError(f"{label} requires integer worker counts")
    if cap < 8 or (work == "w4_concurrent" and cap != 8) or allowance != 8 or active != 8:
        raise ValueError(f"{label} requires one active eight-worker pool")
    workers = evidence["worker_ids"]
    if workers != list(range(8)) or any(type(n) is not int for n in workers):
        raise ValueError(f"{label} requires eight distinct worker starts")


def verify_prpl_workers(trace: str, work: str) -> dict:
    pools = re.findall(r"^workers cap=(\d+) allowance=(\d+) active=(\d+) queue=shared$", trace, re.M)
    workers = sorted(map(int, re.findall(r"^worker id=(\d+) cpu=\d+$", trace, re.M)))
    if len(pools) != 1:
        raise ValueError(f"{work[:2].upper()} requires one worker pool")
    cap, allowance, active = map(int, pools[0])
    evidence = {"worker_cap": cap, "worker_allowance": allowance,
                "active_workers": active, "worker_ids": workers}
    validate_workers(work, evidence)
    return evidence


def verify_variant(spec: dict, cases: dict[str, str]) -> dict:
    evidence = {}
    for arg, expected in cases.items():
        command = command_for(spec, arg)
        observe = (spec["lang"] == "prpl" and spec["workload"] in ("w1_ingest", "w4_concurrent")
                   and arg == next(reversed(cases)))
        prefix = ["env", "PRPL_TRACE_WORKERS=1"] if observe else []
        out, trace, _ = checked(["taskset", "-c", "0-7", *prefix, *command])
        check_output(spec["workload"], out, expected, command)
        if observe:
            evidence = verify_prpl_workers(trace, spec["workload"])
    return evidence


def measure_rss_kib(command: list[str], workload: str, expected: str) -> int:
    out, err, _ = checked(["taskset", "-c", "0-7", "/usr/bin/time", "-v", *command])
    check_output(workload, out, expected, command)
    match = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", err)
    if not match:
        raise RuntimeError(f"missing RSS measurement for {command}")
    return int(match.group(1))


def summarize(samples: list[dict], runs: int) -> dict:
    if runs < 10 or len(samples) != runs or any(m["exit_code"] != 0 for m in samples):
        raise ValueError("incomplete or failed timing series")
    measurements = [m["time_wall_clock"] for m in samples]
    if any(m["unit"] != "second" or m["value"] <= 0 or not math.isfinite(m["value"]) for m in measurements):
        raise ValueError("invalid wall time")
    return sample_statistics([m["value"] * 1000 for m in measurements])


def sample_statistics(times: list[float]) -> dict:
    runs = len(times)
    return {
        "runs": runs,
        "samples_ms": times,
        "median_ms": round(statistics.median(times), 3),
        "mean_ms": round(statistics.mean(times), 3),
        "p95_ms": round(sorted(times)[math.ceil(0.95 * runs) - 1], 3),
        "min_ms": round(min(times), 3),
        "max_ms": round(max(times), 3),
        "stddev_ms": round(statistics.stdev(times), 3),
        "variance_ms2": round(statistics.variance(times), 4),
    }


def run_hyperfine(command: list[str], runs: int, warmup: int) -> dict:
    path = BUILD_DIR / "timing.json"
    path.unlink(missing_ok=True)
    checked(["taskset", "-c", "0-7", "hyperfine", "--shell=none", "--warmup", str(warmup),
             "--runs", str(runs), "--export-json", str(path), " ".join(command)], timeout=900)
    result, = json.loads(path.read_text())["results"]
    return summarize(result["measurements"], runs)


def measure(spec: dict, cases: dict[str, str]) -> dict:
    workload = spec["workload"]
    arg = next(reversed(cases))
    command = command_for(spec, arg)
    runs, warmup = (30, 5) if workload == "w5_edge" else (10, 2)
    stats = run_hyperfine(command, runs, warmup)
    rss = measure_rss_kib(command, workload, cases[arg])
    amount, unit = {
        "w1_ingest": (FULL_NDJSON.stat().st_size / (1024 * 1024), "MiB/s"),
        "w2_signal": (2, "Mev/s"),
        "w3_ledger": (1, "Mtx/s"),
        "w4_concurrent": (4, "Mops/s"),
        "w5_edge": (1, "inv/s"),
        "w6_radix": (1, "Mpx/s"),
    }[workload]
    print(f"{spec['bin'].name}: {stats['median_ms']} ms, {rss} KiB")
    return {
        "status": "ok",
        "verified": True,
        "verified_arguments": list(cases),
        "timed_argument": arg,
        "warmup": warmup,
        "peak_rss_kib": rss,
        "throughput": round(amount * 1000 / stats["median_ms"], 2),
        "throughput_unit": unit,
        **stats,
    }


def validate_specs(specs: list[dict], tools: dict, cases: dict) -> None:
    if len(tools) != 7 or len(cases) != 6 or any(not vectors for vectors in cases.values()):
        raise ValueError("seven compilers and six verified workloads required")
    expected = {(lang, work, phase) for lang in tools
                for work in cases for phase in ("baseline", "optimized")}
    keys = {(spec["lang"], spec["workload"], spec["phase"]) for spec in specs}
    if len(keys) != len(specs) or keys != expected:
        raise ValueError("missing, duplicate or unconfigured benchmark variant")


def lang_cache_key(lang: str, inputs: dict) -> str:
    """Include the full harness and shared inputs alongside each language's own sources."""
    lang_sources = {k: v for k, v in inputs["source_sha256"].items()
                    if k.startswith("harness/") or k == "workloads/pkg.toml" or f"/{lang}/" in k}
    material = json.dumps({
        "lang": lang,
        "toolchain": inputs["toolchains"][lang],
        "roster": inputs["roster_sha256"],
        "image_id": inputs["image_id"],
        "hardware": inputs["hardware"],
        "dataset_sha": inputs["dataset"]["w1_sha256"],
        "vectors": inputs["verification_vectors"],
        "sources": lang_sources,
    }, sort_keys=True).encode()
    return hashlib.sha256(material).hexdigest()


def payload_digest(key: str, workloads: dict) -> str:
    """Bind the measurements to their input key so accidental payload edits invalidate reuse."""
    data = {"key": key, "workloads": workloads}
    encoded = json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return hashlib.sha256(encoded.encode()).hexdigest()


def validate_cached_row(lang: str, work: str, row: dict, answers: dict) -> None:
    runs, warmup = (30, 5) if work == "w5_edge" else (10, 2)
    results_table.check_row(row, answers, runs)
    if row["warmup"] != warmup or any(type(t) not in (int, float) for t in row["samples_ms"]):
        raise ValueError("invalid warmup or timing samples")
    if any(row[k] != value for k, value in sample_statistics(row["samples_ms"]).items()):
        raise ValueError("inconsistent timing statistics")
    if not re.fullmatch(r"[a-f0-9]{64}", row["binary_sha256"]):
        raise ValueError("invalid binary checksum")
    for k in ("peak_rss_kib", "raw_bytes", "stripped_bytes", "zstd_bytes"):
        if type(row[k]) is not int or row[k] <= 0:
            raise ValueError(f"invalid {k}")
    for k in ("cold_compile_ms", "incr_compile_ms", "throughput"):
        if type(row[k]) not in (int, float) or row[k] <= 0 or not math.isfinite(row[k]):
            raise ValueError(f"invalid {k}")
    if lang == "prpl" and work in ("w1_ingest", "w4_concurrent"):
        validate_workers(work, row)


def read_cached_lang(path: Path, lang: str, key: str, cases: dict) -> dict | None:
    if not path.is_file():
        return None
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        if path == SEED_RESULTS:
            if lang_cache_key(lang, data) != key:
                return None
            expected = data["cache_payload_sha256"][lang]
            rows = {work: pair[lang] for work, pair in data["workloads"].items()}
        else:
            if data["key"] != key:
                return None
            expected = data["payload_sha256"]
            rows = data["workloads"]
        if set(rows) != set(cases) or payload_digest(key, rows) != expected:
            return None
        for work, pair in rows.items():
            if set(pair) != {"baseline", "optimized"}:
                return None
            for row in pair.values():
                validate_cached_row(lang, work, row, cases[work])
        return rows
    except (AttributeError, KeyError, TypeError, ValueError, OverflowError):
        # A partial, corrupt, or older report is a cache miss. Measure again.
        return None


def load_cached_lang(lang: str, key: str, cases: dict) -> dict | None:
    if os.environ.get("LANG_BENCH_NO_CACHE") == "1":
        return None
    cache_file = CACHE_DIR / f"{lang}-{key[:16]}.json"
    rows = read_cached_lang(cache_file, lang, key, cases)
    if rows is None:
        rows = read_cached_lang(SEED_RESULTS, lang, key, cases)
        if rows is not None:
            save_cached_lang(lang, key, rows)
    return rows


def save_cached_lang(lang: str, key: str, rows: dict) -> None:
    if not CACHE_DIR.is_dir():
        return
    data = {"key": key, "workloads": rows, "payload_sha256": payload_digest(key, rows)}
    (CACHE_DIR / f"{lang}-{key[:16]}.json").write_text(
        json.dumps(data), encoding="utf-8"
    )


def warmup_prpl_caches() -> None:
    """Pre-warm Zig/LLVM and PRPL runtime caches once per container before timing workloads."""
    warmup_dir = BUILD_DIR / "_prpl_warmup"
    single_dir = warmup_dir / "single"
    multi_dir = warmup_dir / "multi"
    single_dir.mkdir(parents=True, exist_ok=True)
    multi_dir.mkdir(parents=True, exist_ok=True)
    (multi_dir / "pkg.toml").write_text(
        '[package]\nname = "warmup"\nversion = "0.1.0"\nlevel = 2\n',
        encoding="utf-8",
    )
    src = multi_dir / "warmup.prpl"
    src.write_text(
        "use `std/mem`\n"
        "fn f1(x: int): int { return x + 1 }\n"
        "fn f2(x: int): int { return x + 2 }\n"
        "fn f3(x: int): int { return x + 3 }\n"
        "fn f4(x: int): int { return f1(x) + f2(x) + f3(x) }\n"
        "fn main() {\n"
        "    mem.limit(1<MB>) { return f4(1) } or exit `oom`\n"
        "}\n",
        encoding="utf-8",
    )
    single_src = single_dir / "warmup_single.prpl"
    single_src.write_text("fn main() { print(1) }\n", encoding="utf-8")
    for idx, (cmd, cwd) in enumerate((
        (f"prpl build {single_src} -o {warmup_dir}/c11_bin", single_dir),
        (f"prpl build --backend llvm --simd avx512 --mem-engine tree {single_src} -o {warmup_dir}/llvm_single", single_dir),
        (f"prpl build --backend llvm --simd avx512 --mem-engine tree {src} -o {warmup_dir}/llvm_multi", multi_dir),
    )):
        _, _, ms = checked(cmd, cwd=cwd)
        print(f"[warmup] prpl cache pass {idx + 1}/3: {ms:.1f} ms")
    shutil.rmtree(warmup_dir, ignore_errors=True)


def run_matrix(specs: list[dict], inputs: dict) -> dict:
    cases = inputs["verification_vectors"]
    rows = {}
    cached_langs = set()
    keys = {}
    for lang in sorted(inputs["toolchains"]):
        keys[lang] = lang_cache_key(lang, inputs)
        hit = load_cached_lang(lang, keys[lang], cases)
        if hit is not None:
            cached_langs.add(lang)
            for work, pair in hit.items():
                rows.setdefault(work, {})[lang] = pair
            print(f"[cache hit] {lang}: reused verified 12-variant results ({keys[lang][:12]})")
    active = [s for s in specs if s["lang"] not in cached_langs]
    if active:
        if any(s["lang"] == "prpl" for s in active):
            warmup_prpl_caches()
        print(f"Compiling and checking {len(active)} uncached variant(s) before timing")
        for spec in active:
            work = spec["workload"]
            info = compile_variant(spec)
            info.update(verify_variant(spec, cases[work]))
            rows.setdefault(work, {}).setdefault(spec["lang"], {})[spec["phase"]] = info
        print("Starting pinned timings")
        for spec in active:
            work = spec["workload"]
            info = rows[work][spec["lang"]][spec["phase"]]
            info.update(measure(spec, cases[work]))
        for lang in sorted({s["lang"] for s in active}):
            save_cached_lang(lang, keys[lang], {w: rows[w][lang] for w in cases})
    return rows


def main() -> None:
    BUILD_DIR.mkdir(parents=True)
    DATA_DIR.mkdir(parents=True)
    candidate = Path("/usr/local/bin/prpl")
    sha = verify_candidate(candidate, os.environ["PRPL_COMPILER_SHA256"])
    sources = input_digests(BENCH_DIR)
    tools = detect_toolchains()
    roster = Path("/languages.toml")
    verify_roster(tools, tomllib.loads(roster.read_text())["language"])
    expected_prefix = "prpl " + os.environ["PRPL_VERSION"]
    compiler_ver = tools["prpl"]["compiler"]
    if compiler_ver != expected_prefix and not re.fullmatch(
        re.escape(expected_prefix) + r" \([0-9a-f]{7,40}\)", compiler_ver
    ):
        raise ValueError("compiler version differs from Cargo.toml")
    tools["prpl"]["sha256"] = sha
    proof = check_proof()
    print("Generating deterministic fixtures and independent reference answers")
    checked(["python3", str(BENCH_DIR / "harness/gen_data.py"), str(DATA_DIR)])
    cases = reference.cases(DATA_DIR)
    specs = build_specs()
    validate_specs(specs, tools, cases)
    hardware = {**detect_hardware(), "cpu_affinity": "0-7"}
    dataset_sha = digest(FULL_NDJSON)
    payload = {
        "hardware": hardware,
        "image_id": os.environ["BENCH_IMAGE_ID"],
        "roster_sha256": digest(roster),
        "source_sha256": sources,
        "dataset": {
            "w1_file": FULL_NDJSON.name,
            "w1_sha256": dataset_sha,
            "w1_size_mib": round(FULL_NDJSON.stat().st_size / (1024 * 1024), 2),
            "w1_lines": 4_200_000,
            "w2_events": 2_000_000,
            "w3_txns": 1_000_000,
            "w4_ops": 4_000_000,
            "w4_threads": 8,
            "w5_runs": 30,
            "w6_pixels": 1_000_000,
        },
        "toolchains": tools,
        "prpl_z3_proof": proof,
        "verification_vectors": cases,
        "golden_outputs": {work: answers[next(reversed(answers))] for work, answers in cases.items()},
        "measured_tokens": measure_source_tokens(WORKLOADS_DIR, tuple(tools)),
        "historical_estimates": json.loads((BENCH_DIR / "harness/historical_estimates.json").read_text()),
    }
    payload["workloads"] = run_matrix(specs, payload)
    payload["cache_payload_sha256"] = {
        lang: payload_digest(lang_cache_key(lang, payload), {w: payload["workloads"][w][lang] for w in cases})
        for lang in tools
    }
    verify_candidate(candidate, sha)
    payload["generated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    (BENCH_DIR / "results.json").write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()

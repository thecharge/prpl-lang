"""Generate the comparison table exclusively from the complete run."""

from math import isfinite
from statistics import median

CAPABILITIES = {
    "c": ("L1–L2", "Native SIMD and C ABI"),
    "rust": ("L1–L3", "Ownership and borrowing"),
    "zig": ("L1–L2", "Explicit allocators"),
    "c3": ("L1–L3", "Function contracts"),
    "odin": ("L1–L2", "Data layout control"),
    "prpl": ("L1–L4", "Transfer helper proof"),
    "blood": ("L1–L3", "Typed effects"),
}


def check_row(row: dict, answers: dict, runs: int) -> None:
    if row["status"] != "ok" or row["verified"] is not True:
        raise ValueError("unverified row")
    if row["timed_argument"] != next(reversed(answers)) or row["verified_arguments"] != list(answers):
        raise ValueError("incomplete verification vectors")
    samples = row["samples_ms"]
    if row["runs"] != runs or len(samples) != runs or any(t <= 0 or not isfinite(t) for t in samples):
        raise ValueError("incomplete timing series")
    if round(median(samples), 3) != row["median_ms"]:
        raise ValueError("inconsistent timing series")


def check_matrix(data: dict) -> None:
    tools = data["toolchains"]
    if set(tools) != set(CAPABILITIES) or any(t["status"] != "verified" for t in tools.values()):
        raise ValueError("seven verified compilers required")
    sizes = {"w1_ingest": 3, "w2_signal": 3, "w3_ledger": 3, "w4_concurrent": 1, "w5_edge": 2, "w6_radix": 6}
    if set(data["workloads"]) != set(sizes) or data["prpl_z3_proof"]["passed"] is not True:
        raise ValueError("six workloads and the W3 proof required")
    for work, languages in data["workloads"].items():
        answers = data["verification_vectors"][work]
        if len(answers) != sizes[work] or set(languages) != set(tools):
            raise ValueError(f"{work} missing verification vectors or languages")
        for pair in languages.values():
            if set(pair) != {"baseline", "optimized"}:
                raise ValueError("missing phase")
            for row in pair.values():
                check_row(row, answers, 30 if work == "w5_edge" else 10)


def summary_row(data: dict, language: str, info: dict) -> str:
    timings = []
    for workload in data["workloads"].values():
        pair = workload[language]
        timings.append(f"{pair['baseline']['median_ms']} / {pair['optimized']['median_ms']}")
    e = data["workloads"]["w5_edge"][language]["optimized"]
    b = data["workloads"]["w3_ledger"][language]["optimized"]
    memory = f"{e['stripped_bytes'] / 1024:.1f} / {e['peak_rss_kib']}"
    compile_time = f"{b['cold_compile_ms']} / {b['incr_compile_ms']}"
    old = data["historical_estimates"][language]
    effort = f"{old['est_input_tokens'] + old['est_output_tokens']} / {old['iterations']} / {old['wall_clock_min']}"
    cells = [info["name"], *timings, memory, compile_time, effort, *CAPABILITIES[language]]
    return "| " + " | ".join(cells) + " |"


def table(data: dict) -> str:
    check_matrix(data)
    tools = data["toolchains"]
    host = data["hardware"]
    lines = [
        "# Language comparison", "",
        f"Generated {data['generated_at']} on {host['cpu_model']} with CPUs {host['cpu_affinity']}.",
        f"Compiler `{tools['prpl']['compiler']}` with SHA-256 `{tools['prpl']['sha256']}`.",
        "See [methodology](METHODOLOGY.md) and [raw measurements](results.json).", "",
        "Times show baseline and optimized medians in milliseconds.",
        "W4 compares different sharing models. Its timings have no ranking.",
        "Effort estimates come from the original implementation notes.",
        "Assurance levels describe features. Only the PRPL transfer helpers have a recorded proof here.", "",
        "| Language | W1 | W2 | W3 | W4 | W5 | W6 | W5 stripped / RSS (KiB) | W3 first / repeat (ms) | Historical tokens / iterations / min | Assurance | Focus |",
        "|---|" + "---:|" * 9 + "---|---|",
    ]
    for language, info in tools.items():
        lines.append(summary_row(data, language, info))
    lines += ["", "## Toolchains", ""]
    for tool in tools.values():
        lines.append(f"- **{tool['name']}** `{tool['compiler']}` — {tool['status']}")
    for workload, languages in data["workloads"].items():
        lines += [
            "", f"## {workload}", "",
            "| Language | Phase | Runs | Median ms | p95 ms | Variance ms² | Throughput | RSS KiB | Stripped B | `zstd` B | First ms | Rebuild ms |",
            "|---|---|" + "---:|" * 10,
        ]
        for language, phases in languages.items():
            for phase, row in phases.items():
                lines.append(
                    f"| {tools[language]['name']} | {phase} | {row['runs']} | {row['median_ms']} | {row['p95_ms']} "
                    f"| {row['variance_ms2']} | {row['throughput']} `{row['throughput_unit']}` | {row['peak_rss_kib']} "
                    f"| {row['stripped_bytes']} | {row['zstd_bytes']} | {row['cold_compile_ms']} | {row['incr_compile_ms']} |"
                )
    return "\n".join(lines) + "\n"

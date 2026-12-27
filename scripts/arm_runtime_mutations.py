"""Exercise the emitted ARM64 byte search in a single static NEON bundle under QEMU."""
import os
import subprocess

import toolchain_cache

NEON = ("arena_prelude", "        if (vmaxvq_u8(eq) != 0u) {", "vmaxvq_u8(eq) != 0u",
        "vmaxvq_u8(eq) == 0u", "lanes")
SITES = [
    NEON,
    ("arena_prelude", "            for (size_t lane = 0u; lane < 16u; ++lane) {",
     "lane < 16u", "lane < 15u", "last"),
    ("arena_prelude", "                if (hay[i + lane] == needle)",
     "hay[i + lane] == needle", "hay[i + lane] != needle", "duplicate"),
    ("arena_prelude", "                    return hay + i + lane;", "i + lane", "lane", "next"),
    ("arena_prelude", "    uint8x16_t vn = vdupq_n_u8(needle);",
     "vdupq_n_u8(needle)", "vdupq_n_u8(0)", "high"),
]
CONTROLS = {
    "lanes": "first vector lane",
    "last": "last vector lane",
    "duplicate": "first of two matches",
    "next": "second vector offset",
    "high": "high-bit needle",
    "tail": "scalar remainder",
    "absent": "no matching byte",
}
HARNESS = r"""
#if !defined(__aarch64__) || !defined(__ARM_NEON) || defined(__SSE2__) || defined(__AVX2__)
#error The ARM64 runtime controls require NEON
#endif
#define main fixture_main
#include "runtime.c"
#undef main

int main(int argc, char **argv) {
    if (argc != 3)
        return 64;
    selected_mutation = (unsigned)strtoul(argv[1], NULL, 10);
    static const struct {
        const char *name;
        size_t first, second;
        uint8_t needle;
    } cases[] = {
        {"lanes", 0, 0, 1}, {"last", 15, 15, 1}, {"duplicate", 7, 10, 1},
        {"next", 31, 31, 1}, {"high", 4, 4, 255}, {"tail", 32, 32, 1}, {"absent", 33, 33, 1}
    };
    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); ++i) {
        if (strcmp(argv[2], cases[i].name))
            continue;
        uint8_t bytes[34];
        memset(bytes, 2, sizeof(bytes));
        bytes[cases[i].first] = bytes[cases[i].second] = cases[i].needle;
        const uint8_t *expected = cases[i].first == 33 ? NULL : bytes + cases[i].first;
        if (prpl_memchr_simd(bytes, 33, cases[i].needle) == expected)
            return 0;
        fprintf(stderr, "CONTROL:%s\n", cases[i].name);
        return 91;
    }
    return 64;
}
"""


def build(work, code, selection, report, digest):
    unit = "#define _GNU_SOURCE 1\n" + selection + HARNESS
    (work / "runtime.c").write_text(code)
    (work / "bundle.c").write_text(unit)
    report["instrumented"] = digest((unit + code).encode())
    command = ["zig", "cc", "-target", "aarch64-linux-musl", "-static", "-std=c11",
               "-O2", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function", "-pthread",
               "bundle.c", "-lm", "-o", "bundle"]
    report["command"] = command
    report["zig"] = subprocess.check_output(["zig", "version"], text=True, timeout=10).strip()
    subprocess.run(command, cwd=work, env=dict(os.environ, TMPDIR=str(work)), check=True, timeout=120)
    report["builds"] = 1
    binary = (work / "bundle").read_bytes()
    headers = subprocess.check_output(["readelf", "-lW", "bundle"], cwd=work, timeout=10)
    if binary[:6] != b"\x7fELF\x02\x01" or binary[18:20] != b"\xb7\x00" or b"INTERP" in headers:
        raise ValueError("Expected a static little-endian AArch64 ELF")
    report["binary"] = digest(binary)


def command(cli, work, report):
    image = report["image"] = toolchain_cache.resolve()
    cpus = ",".join(map(str, sorted(os.sched_getaffinity(0))))
    label = "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone")
    # Mount only immutable inputs. The interpreter and each QEMU process share RAM scratch.
    return ["docker", "run", "--rm", "--pull=never", "--network=none", "--read-only",
            "--label", label, "--cpuset-cpus", cpus, "--user", f"{os.getuid()}:{os.getgid()}",
            "--tmpfs", "/work:rw,mode=1777", "-v", f"{cli}:/prpl:ro", "-v", f"{work}:/inputs:ro",
            image, "sh", "-ec", "cd /work && cp /inputs/plan.json /inputs/input "
            "/inputs/runtime_mutations.prpl . && ln -s /inputs/bundle bundle && "
            "exec /prpl run --vm --level 3 runtime_mutations.prpl"]

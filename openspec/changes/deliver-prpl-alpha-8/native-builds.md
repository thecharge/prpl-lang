# Native build timings for §34.24

Run `python3 -B benchmarks/incremental/workspace.py "$cli" "$new_report"` with the release compiler.
[Payments](../../../benchmarks/incremental/payments.json) records ten fresh copies of the three-package workspace.
Each copy gets an empty PRPL object cache and shares the warmed Zig cache.
The timer covers the build subprocess including linking. It excludes lockfile updates, trace validation and execution.
Six units compiled on the first build. Editing `risk_score` changed its key and reused the other five objects.
The generated binaries printed the original score of 65 and the expected edited scores of 66 through 75.
The median dropped from 554.98 ms cold to 75.89 ms edited.

[Standalone](../../../benchmarks/incremental/standalone.json) records the separate compatibility fixture with the pinned alpha.7 baseline.
The runner alternated build order for ten paired trials using `compare_builds` in `scripts/verify_compatibility.py`.
The edited median of 91.74 ms meets the absolute 150 ms limit.
`verify_build_timings` rejected a 5.03% cold regression against the 5% threshold before evaluating relative edit performance.
The timing gate stays open. Repeat the full comparison on the final candidate.

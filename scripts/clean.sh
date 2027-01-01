#!/usr/bin/env bash
# Purge or verify absence of transient caches, mutation artifacts, and stale target bloat.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MODE="clean"
DRY_RUN=0

TRANSIENT_PATTERNS=(
    "mutants.out"
    "mutants.out.old"
    ".prpl-tmp"
    ".prpl-cache"
    ".coverage"
    "coverage.xml"
    "lcov.info"
    "spans.jsonl"
)

print_usage() {
    cat <<'EOF'
Usage: scripts/clean.sh [--transient|--disk|--deep|--verify] [--dry-run]
  (default)        Clean transient workspace artifacts and runtime/site build scratch.
  --transient      Clean only transient workspace junk (mutants.out, *.tmp, *.profraw).
  --disk           Also prune stale target/ bloat (mutastic, recovery*, alpha86-*,
                   pressure.*, gateway.*, compiler-fuzz, old scratch) and /tmp/prpl-*
                   while preserving target/qualification, target/debug, target/release,
                   and target/zig-cache-global.
  --deep           Everything in --disk plus target/debug/incremental and target/release-cli,
                   preserving target/qualification/prpl-hypergraph.sqlite.
  --verify         Fail if transient workspace junk exists or root disk usage >= 95%.
  --dry-run        Show what would be removed without deleting.
EOF
}

parse_args() {
    for arg in "$@"; do
        case "$arg" in
            --verify) MODE="verify" ;;
            --transient) MODE="transient" ;;
            --disk|--target-bloat) MODE="disk" ;;
            --deep) MODE="deep" ;;
            --dry-run) DRY_RUN=1 ;;
            -h|--help) print_usage; exit 0 ;;
            *) echo "Unknown option: $arg" >&2; exit 2 ;;
        esac
    done
}

remove_path() {
    local target_path="$1"
    [[ -e "$target_path" ]] || return 0
    if [[ "$DRY_RUN" -eq 1 ]]; then
        du -sh "$target_path" 2>/dev/null || echo "DRY-RUN: $target_path"
    else
        rm -rf "$target_path"
    fi
}

verify_workspace() {
    local found=0 p f local_pct
    for p in "${TRANSIENT_PATTERNS[@]}"; do
        if [[ -e "$p" ]]; then
            echo "JUNK: found transient artifact '$p'"
            found=1
        fi
    done
    while IFS= read -r -d '' f; do
        echo "JUNK: found temp file '$f'"
        found=1
    done < <(find . -maxdepth 4 \
        -not -path './.git/*' \
        -not -path './target/*' \
        \( -name '*.tmp' -o -name '*.temp' -o -name '*.bak' -o -name '.coverage.*' -o -name '*.profraw' \) \
        -print0)
    if [[ "$found" -ne 0 ]]; then
        echo "Run ./scripts/clean.sh to remove junk artifacts."
        exit 1
    fi
    local_pct="$(df -P "$ROOT" | awk 'NR==2 {gsub(/%/,"",$5); print $5}')"
    if [[ -n "$local_pct" && "$local_pct" -ge 95 ]]; then
        echo "DISK WARNING: filesystem is ${local_pct}% full. Run ./scripts/clean.sh --disk" >&2
        exit 1
    fi
    echo "Workspace is clean (disk ${local_pct:-?}% used)."
}

clean_transient() {
    local p f
    for p in "${TRANSIENT_PATTERNS[@]}"; do
        remove_path "$p"
    done
    while IFS= read -r -d '' f; do
        remove_path "$f"
    done < <(find . -maxdepth 4 \
        -not -path './.git/*' \
        -not -path './target/*' \
        \( -name '*.tmp' -o -name '*.temp' -o -name '*.bak' -o -name '.coverage.*' -o -name '*.profraw' \) \
        -print0)
}

clean_target_bloat() {
    # Preserves target/qualification (hypergraph SQLite), target/debug, target/release,
    # target/bin, target/zig-cache-global, and target/wasm32-unknown-unknown.
    local item
    shopt -s nullglob
    local target_stale=(
        target/mutastic
        target/mutastic-reports
        target/recovery*
        target/alpha86-*
        target/compiler-fuzz
        target/c61-*
        target/agent-workspace
        target/gateway.*
        target/gateway-soak.*
        target/pressure.*
        target/report-proxies.*
        target/composition-mutation-*
        target/composition-rust-mutants
        target/interop-uv
        target/collector-*
        target/flycheck*
        target/cargo-timings
        target/criterion
        target/http-ping
        target/release-candidate
        /tmp/prpl-deep.*
        /tmp/prpl-final-*
        /tmp/prpl-audit-*
        /tmp/prpl-bench-*
        /tmp/prpl-math-*
        /tmp/prpl-log-*
    )
    if ! pgrep -x cargo-mutastic >/dev/null 2>&1; then
        target_stale+=(
            /dev/shm/prpl-mut-worker-*
            /dev/shm/prpl_mut_inc_cache_*
            /dev/shm/prpl_c11_*
            /dev/shm/prpl_ast-*
            /dev/shm/prpl_engine-parity_*
        )
    fi
    for item in "${target_stale[@]}"; do
        remove_path "$item"
    done
    shopt -u nullglob
}

clean_deep() {
    remove_path "target/debug/incremental"
    remove_path "target/release-cli"
    remove_path "target/delivery"
}

main() {
    parse_args "$@"
    if [[ "$MODE" == "verify" ]]; then
        verify_workspace
        exit 0
    fi
    local before_avail after_avail
    before_avail="$(df -h "$ROOT" | awk 'NR==2 {print $4 " avail (" $5 " used)"}')"
    clean_transient
    [[ "$MODE" != "transient" ]] && { remove_path "runtime/c11/build"; remove_path "site/.preview"; }
    [[ "$MODE" == "disk" || "$MODE" == "deep" ]] && clean_target_bloat
    [[ "$MODE" == "deep" ]] && clean_deep
    after_avail="$(df -h "$ROOT" | awk 'NR==2 {print $4 " avail (" $5 " used)"}')"
    if [[ "$DRY_RUN" -eq 1 ]]; then
        echo "Dry run complete (disk: $before_avail)."
    else
        echo "Cleaned artifacts (mode=$MODE). Disk: $before_avail -> $after_avail"
    fi
}

main "$@"

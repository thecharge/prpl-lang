#!/usr/bin/env bash
# The caller owns a fresh work directory and keeps the reports separately.
set -euo pipefail
work="${1:?missing work directory}"
output="${2:?missing report directory}"
# Cargo resolves this relative path inside each worker's fresh source copy.
# An absolute shared target could link another worker's mutated library.
unset PRPL_BIN PRPL_COMPILER_SHA256
driver_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$driver_dir/mutation_workers.sh"
options=()
for selector in "${@:3}"; do
    [[ "$selector" =~ ^--package=[[:alnum:]_-]+$ ]] || exit 2
    options+=("$selector")
done
schedule_mutations "${CARGO_MUTANTS_JOBS-1}" "${PRPL_MUTATION_CPUS:-$(nproc)}"
configure_mutation_builds "$driver_dir"
echo "Mutation workers: $jobs, build and test slots per worker: $CARGO_BUILD_JOBS"
# Rebuild native fixtures with the mutated compiler. Cache contract tests
# explicitly enable their own private cache when exercising hits and misses.
export PRPL_NO_CACHE=1 PRPL_CACHE_DIR="$work/native-cache" XDG_CACHE_HOME="$work/xdg-cache"
mkdir -m 700 "$PRPL_CACHE_DIR" "$XDG_CACHE_HOME"
# Cancelled native tests cannot run destructors. Own their scratch files here.
# The supervisor picks a private RAM directory when available. Keep all copies
# underneath it so its cleanup still reaches them if this shell is killed.
# A standalone invocation from the repository root must avoid copying itself.
if [[ "$work" -ef . ]]; then
    scratch="$(mktemp -d -t prpl-mutations.XXXXXXXX)"
else
    scratch="$(mktemp -d "$(realpath "$work")/scratch.XXXXXXXX")"
fi
trap 'rm -rf -- "$scratch"' EXIT
export TMPDIR="$scratch"
# Temporary packages may own Git repositories. Never inherit ignore rules from target/ above them.
export GIT_CEILING_DIRECTORIES="$(cd "$work" && pwd -P)${GIT_CEILING_DIRECTORIES:+:$GIT_CEILING_DIRECTORIES}"
# Keep the review checkout available while tests compile each changed function.
if [[ -f scripts/native_dependency.py ]]; then
    native="$(python3 -B scripts/native_dependency.py verify)"
    host="$(rustc -vV | sed -n 's/^host: //p')"
    options+=("--cargo-arg=--config=target.$host.z3.rustc-link-search=[\"native=$native\"]")
    options+=("--cargo-arg=--config=target.$host.z3.rustc-link-lib=[\"static=z3\",\"stdc++\"]")
fi
runner=(cargo mutants)
copy_mode=--copy-target=false
if [[ -f .cargo/mutants.toml ]]; then
    # Do not duplicate old release archives and installed tools into every worker.
    # If a local ignore rule also matches a tracked input, keep the full copy.
    ignored_tracked="$(git ls-files --cached --ignored --exclude-standard)"
    if [[ -z "$ignored_tracked" ]]; then
        copy_mode=--gitignore=true
    fi
    hints="$scratch/hints.json"
    python3 -B "$driver_dir/mutation_history.py" learn target/qualification/rust-mutations --diff "$work/changes.diff" > "$hints"
    export PRPL_MUTATION_CARGO="$(command -v cargo)" PRPL_MUTATION_HINTS="$hints"
    export CARGO="$driver_dir/mutation_cargo.py" PYTHONDONTWRITEBYTECODE=1
    runner=(cargo-mutants mutants)
fi
"${runner[@]}" "${options[@]}" --jobs "$jobs" --in-diff "$work/changes.diff" --copy-vcs=true "$copy_mode" --output "$output"
python3 -B "$driver_dir/mutation_history.py" outliers "$output/mutants.out" > "$output/outliers.json"

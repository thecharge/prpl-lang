#!/usr/bin/env bash
# Measure once inside the release or standalone packaging check.
source "$ROOT/scripts/delivery_evidence.sh"
[[ "$(delivery_revision)" == "$revision" ]]
package_started="$(python3 -B -c 'import time; print(time.monotonic_ns())')"
python3 -B tests/hooks/test_package_workspace.py
python3 -B tests/hooks/test_release_resume.py
python3 -B tests/hooks/test_release_stages.py
python3 -B tests/hooks/test_release_scope.py
cargo build --locked -p prpl-cli
"$ROOT/target/debug/prpl" spell --check docs
"$ROOT/target/debug/prpl" spell --check examples
"$ROOT/scripts/package_release.sh" --verify "$OUT_DIR" "$WORK/compiler.sha256"
tar -xzf "$OUT_DIR/prpl-v${VERSION}-linux-x86_64.tar.gz" -C "$WORK" "prpl-v${VERSION}/"{prpl,prpl-jq,prpl-grep,prpl-task}
export PRPL_BIN="$WORK/prpl-v${VERSION}/prpl"
compiler_sha256="$(cat "$WORK/compiler.sha256")"
printf '%s  %s\n' "$compiler_sha256" "$PRPL_BIN" | sha256sum --check
node web/test_install_quickstart.mjs "$OUT_DIR/prpl-v${VERSION}-linux-x86_64.tar.gz"
sha256sum "$PRPL_BIN"
python3 "$ROOT/scripts/check_prose.py" \
    README.md docs/PRPL-Syntax.md docs/guides/*.md docs/language/*.md docs/internals/*.md \
    docs/studies/USABILITY_STUDY_PROTOCOL.md examples/README.md
[[ "$(delivery_revision)" == "$revision" ]]
mkdir -p "$ROOT/target/delivery"
export PRPL_PACKAGE_COMMIT="$revision"
check_candidate_identity "$PRPL_BIN"
[[ "$PRPL_COMPILER_SHA256" == "$compiler_sha256" ]]
export PRPL_PACKAGE_FOLDER="$ROOT/target/delivery"
package_ended="$(python3 -B -c 'import time; print(time.monotonic_ns())')"
# This file is sourced. Keep the samples out of later gates' environment fingerprints.
(
    export PRPL_PACKAGE_STARTED_NS="$package_started" PRPL_PACKAGE_ENDED_NS="$package_ended"
    if declare -F packaged_task >/dev/null; then
        packaged_task gate-packaging-time
    else
        "$(dirname "$PRPL_BIN")/prpl-task" gate-packaging-time
    fi
)

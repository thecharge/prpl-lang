#!/usr/bin/env bash
# Shared by the first distribution stage and its standalone timing check.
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

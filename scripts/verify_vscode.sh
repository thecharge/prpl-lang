#!/usr/bin/env bash
# Exercise the installed language extension in an isolated VS Code profile.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
candidate="$(realpath "${1:?pass the candidate prpl binary}")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/extensions" "$work/project/.vscode" "$work/profile/User"
extension="$work/extensions/radoslav-sandov.prpl-lang"
ln -s "$root/editors/vscode-prpl" "$extension"
cp "$root/examples/typed_files/csv_rows/"{main.prpl,readings.csv} "$work/project/"
jq -n --arg server "$candidate" '{"prpl.serverPath": $server}' > "$work/profile/User/settings.json"
jq -n --arg server "$work/project/missing-prpl" '{"prpl.serverPath": $server}' > "$work/project/.vscode/settings.json"
(cd "$work/project" && "$candidate" init starter)
export PRPL_VSCODE_RECEIPT="$work/results.txt"
timeout 90 code --new-window --wait --disable-gpu --disable-workspace-trust \
    --user-data-dir="$work/profile" --extensions-dir="$work/extensions" \
    --extensionDevelopmentPath="$extension" --extensionTestsPath="$extension/tests/extension-host.cjs" "$work/project"
test "$(cat "$PRPL_VSCODE_RECEIPT")" = "editor and debugger passed"
echo "VS Code passed typed CSV, spelling, starter completion, and debugger startup with a conflicting workspace setting."

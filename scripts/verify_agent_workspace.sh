#!/usr/bin/env bash
# The Linux release host drives a second PTY and observes delivery and cleanup.
set -euo pipefail
cd "$(dirname "$0")/.."
work="${2:-$PWD/target/agent-workspace}"
"$1" fmt --check examples/agent_workspace/workspace.prpl
"$1" fmt --check examples/agent_workspace/acp.prpl
"$1" fmt --check examples/agent_workspace/local/main.prpl
"$1" fmt --check examples/opencode_server/server/sessions.prpl
"$1" test --level 2 examples/opencode_server/server/server_test.prpl
bash examples/agent_workspace/build.sh "$1" "$work"
"$1" build --level 2 examples/opencode_server/server/main.prpl -o "$work/opencode-server"
python3 -B tests/hooks/test_workspace_terminal.py "$work/prpl-workspace" -v
bash examples/agent_workspace/package.sh "$work"
installed=$(mktemp -d "$work/install.XXXXXXXX")
trap 'rm -rf -- "$installed"' EXIT
tar -xzf "$work/prpl-workspace-linux-x86_64.tar.gz" -C "$installed"
(cd "$installed/prpl-workspace" && sha256sum --check SHA256SUMS)
python3 -B tests/hooks/test_workspace_terminal.py "$installed/prpl-workspace/prpl-workspace" \
    --installed -v Terminal.test_fail_then_repair Terminal.test_edit_review Terminal.test_journal \
    Terminal.test_multiple Terminal.test_server

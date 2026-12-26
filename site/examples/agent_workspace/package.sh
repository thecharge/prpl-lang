#!/usr/bin/env bash
# Package the Linux terminal separately from the language tools. No system installation.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(realpath "$1")
stage=$(mktemp -d "$work/package.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
folder="$stage/prpl-workspace"
mkdir -p "$folder/vt/lib"
cp "$work"/{prpl-workspace,prpl-chat,prpl-local,libworkspace.so,opencode-server,LICENSE.libghostty-vt} "$folder"
cp -L "$work/vt/lib/libghostty-vt.so.1" "$folder/vt/lib/"
cp LICENSE examples/agent_workspace/{fixture.py,review_fixture.py,WALKTHROUGH.md} "$folder"
(
    cd "$folder"
    sha256sum LICENSE* WALKTHROUGH.md *.py prpl-* opencode-server libworkspace.so vt/lib/* > SHA256SUMS
)
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -C "$stage" -cf - prpl-workspace |
    gzip -n > "$stage/workspace.tar.gz"
mv "$stage/workspace.tar.gz" "$work/prpl-workspace-linux-x86_64.tar.gz"

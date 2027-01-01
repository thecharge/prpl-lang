#!/usr/bin/env bash
# Package the reproducible MIT PRPL release bundle.
#   - prpl-v<VER>-linux-x86_64.tar.gz (dual-build bit-for-bit verified + install.sh + man(1))
#   - prpl-v<VER>-wasm-bundle.tar.gz (Browser WASM-JIT IDE + Rust WASM LSP)
#   - prpl-jq-v<VER>-linux-x86_64.tar.gz (100% static musl 1 GB / 14 MB streaming JSON tool)
#   - prpl-grep-v<VER>-linux-x86_64.tar.gz (100% static musl SIMD + Thompson NFA ripgrep clone)
#   - prpl-task-v<VER>-linux-x86_64.tar.gz (static task runner)
#   - CycloneDX 1.5 SBOM (exact Cargo.lock + z3-sys versions + author Radoslav Sandov)
#   - Multi-subject SLSA v1.0 provenance + SHA256SUMS.txt + RELEASE_NOTES_v<VER>.md
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
source "$ROOT/scripts/release_toolchain.sh"
check_release_compiler_environment
export PATH="$(release_tool_path)"

VERSION="$(tr -d ' \t\r\n' < "$ROOT/VERSION")"
GIT_REV="$(git rev-parse HEAD)"
export PRPL_GIT_SHA="$GIT_REV"

VERIFY_ONLY=0
DESTINATION="${1:-$ROOT/dist}"
COMPILER_RECEIPT=""
if [[ "${1:-}" == "--verify" ]]; then
  VERIFY_ONLY=1
  DESTINATION="${2:-}"
  COMPILER_RECEIPT="${3:-}"
fi
source "$ROOT/scripts/package_workspace.sh"
open_package_workspace "$DESTINATION"

source "$ROOT/scripts/build_release_cli.sh"

source "$ROOT/scripts/reproducible_builds.sh"
B1_TARGET="$BUILD_WORK/build1"
B2_TARGET="$BUILD_WORK/build2"
build_release_pair "$B1_TARGET" "$B2_TARGET"
BIN1="$B1_TARGET/release/prpl"
BIN2="$B2_TARGET/release/prpl"
install_local_bin() {
  [[ "${PRPL_INSTALL_LOCAL:-0}" == "1" ]] || return 0
  mkdir -p "$(dirname "$2")"
  cp -f "$1" "$2"
  chmod 0755 "$2"
}

verify_packaged_version() {
  local expected="prpl ${VERSION} (${GIT_REV:0:8})"
  local actual="$("$1" --version)"
  if [[ "$actual" != "$expected" ]]; then
    echo "ERROR: packaged prpl --version mismatch: expected '$expected', got '$actual'" >&2
    exit 1
  fi
}

compare_release_pair "$BIN1" "$BIN2"
verify_packaged_version "$BIN1"
install_local_bin "$BIN1" "$ROOT/target/release/prpl"
BIN_SHA1="$(sha256sum "$BIN1" | awk '{print $1}')"
BIN_SHA2="$(sha256sum "$BIN2" | awk '{print $1}')"

"$BIN1" help --man > "$OUT_DIR/prpl.1"

source "$ROOT/scripts/pack_cli_archive.sh"

ARCHIVE_NAME="prpl-v${VERSION}-linux-x86_64.tar.gz"
ARCHIVE="$OUT_DIR/$ARCHIVE_NAME"
ARCHIVE2="$OUT_DIR/prpl-v${VERSION}-linux-x86_64.repro.tar.gz"
pack_cli_archive "$BIN1" "$OUT_DIR/stage1" "$ARCHIVE" &
left_pid=$!
pack_cli_archive "$BIN2" "$OUT_DIR/stage2" "$ARCHIVE2" &
right_pid=$!
archive_status=0
wait "$left_pid" || archive_status=$?
wait "$right_pid" || archive_status=$?
if (( archive_status != 0 )); then exit "$archive_status"; fi

SHA1="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
SHA2="$(sha256sum "$ARCHIVE2" | awk '{print $1}')"
if [[ "$SHA1" != "$SHA2" ]]; then
  echo "ERROR: release archive is not bit-for-bit reproducible ($SHA1 != $SHA2)" >&2
  exit 1
fi

rm -rf "$ARCHIVE2" "$OUT_DIR/stage2"

# 2. Package static musl prpl-jq, prpl-grep, and prpl-task tools
echo "==> Packaging verified static musl prpl-jq, prpl-grep, and prpl-task tools..."
TOOLS_STAGE="$OUT_DIR/tools_stage"
mkdir -p "$TOOLS_STAGE/prpl-jq-v${VERSION}" "$TOOLS_STAGE/prpl-grep-v${VERSION}" "$TOOLS_STAGE/prpl-task-v${VERSION}"
# Both full archives matched. Ship their exact tool bytes in the standalone archives too.
for tool in prpl-jq prpl-grep prpl-task; do
    cp "$OUT_DIR/stage1/prpl-v${VERSION}/$tool" "$TOOLS_STAGE/$tool-v${VERSION}/$tool"
done
rm -rf "$OUT_DIR/stage1"
cp "$ROOT/LICENSE" "$TOOLS_STAGE/prpl-jq-v${VERSION}/LICENSE"
cp "$ROOT/LICENSE" "$TOOLS_STAGE/prpl-grep-v${VERSION}/LICENSE"
cp "$ROOT/LICENSE" "$TOOLS_STAGE/prpl-task-v${VERSION}/LICENSE"
chmod 0755 "$TOOLS_STAGE/prpl-jq-v${VERSION}/prpl-jq" "$TOOLS_STAGE/prpl-grep-v${VERSION}/prpl-grep" "$TOOLS_STAGE/prpl-task-v${VERSION}/prpl-task"
install_local_bin "$TOOLS_STAGE/prpl-task-v${VERSION}/prpl-task" "$ROOT/target/bin/prpl-task"

# Smoke-test compiled static tools
"$TOOLS_STAGE/prpl-jq-v${VERSION}/prpl-jq" -V | grep -q "prpl-jq ${VERSION}"
"$TOOLS_STAGE/prpl-grep-v${VERSION}/prpl-grep" -V | grep -q "prpl-grep ${VERSION}"
"$TOOLS_STAGE/prpl-task-v${VERSION}/prpl-task" -V | grep -q "prpl-task ${VERSION}"
GREP_HITS="$("$TOOLS_STAGE/prpl-grep-v${VERSION}/prpl-grep" -c -F "fn" "$ROOT/benchmarks/grep_rg/prpl_grep.prpl")"
test "$GREP_HITS" -ge 10

pack_tool_archives() {
    tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
        -C "$TOOLS_STAGE" -cf - "prpl-jq-v${VERSION}" | gzip -n > "$OUT_DIR/$JQ_ARCHIVE" &
    local pid_jq=$!
    tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
        -C "$TOOLS_STAGE" -cf - "prpl-grep-v${VERSION}" | gzip -n > "$OUT_DIR/$GREP_ARCHIVE" &
    local pid_grep=$!
    tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
        -C "$TOOLS_STAGE" -cf - "prpl-task-v${VERSION}" | gzip -n > "$OUT_DIR/$TASK_ARCHIVE" &
    local pid_task=$!
    local rc=0
    wait "$pid_jq" || rc=$?
    wait "$pid_grep" || rc=$?
    wait "$pid_task" || rc=$?
    return "$rc"
}

JQ_ARCHIVE="prpl-jq-v${VERSION}-linux-x86_64.tar.gz"
GREP_ARCHIVE="prpl-grep-v${VERSION}-linux-x86_64.tar.gz"
TASK_ARCHIVE="prpl-task-v${VERSION}-linux-x86_64.tar.gz"
pack_tool_archives
rm -rf "$TOOLS_STAGE"

# 3. Package Browser WASM-JIT IDE bundle
echo "==> Packaging Browser WASM-JIT IDE bundle..."
WASM_STAGE="$OUT_DIR/wasm_stage/prpl-wasm-v${VERSION}"
mkdir -p "$WASM_STAGE"
test -s "$ROOT/site/ide/pkg/prpl_wasm_web_bg.wasm"
cp -a "$ROOT/site/ide/." "$WASM_STAGE/"
cp "$ROOT/LICENSE" "$WASM_STAGE/LICENSE"
cp "$ROOT/crates/prpl-backend-c11/vendor/libyaml/License" "$WASM_STAGE/libyaml-LICENSE"
cp "$ROOT/crates/prpl-stdlib/src/iso/UNICODE-LICENSE" "$WASM_STAGE/UNICODE-LICENSE"
WASM_ARCHIVE="prpl-v${VERSION}-wasm-bundle.tar.gz"
tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
    -C "$OUT_DIR/wasm_stage" -cf - "prpl-wasm-v${VERSION}" | gzip -n > "$OUT_DIR/$WASM_ARCHIVE"
rm -rf "$OUT_DIR/wasm_stage"

cp "$ROOT/scripts/install.sh" "$OUT_DIR/install.sh"
chmod 0755 "$OUT_DIR/install.sh"

ARCHIVE_SHA="$SHA1"
WASM_SHA="$(sha256sum "$OUT_DIR/$WASM_ARCHIVE" | awk '{print $1}')"
JQ_SHA="$(sha256sum "$OUT_DIR/$JQ_ARCHIVE" | awk '{print $1}')"
GREP_SHA="$(sha256sum "$OUT_DIR/$GREP_ARCHIVE" | awk '{print $1}')"
TASK_SHA="$(sha256sum "$OUT_DIR/$TASK_ARCHIVE" | awk '{print $1}')"

# 4. Generate CycloneDX 1.5 SBOM with SPDX license IDs and vendored C libraries
python3 - "$ROOT/Cargo.lock" "$OUT_DIR/prpl-v${VERSION}.sbom.cdx.json" "$VERSION" "$ARCHIVE_SHA" <<'PY'
import json, pathlib, sys, tomllib

lock_path, out_path, version, archive_sha = sys.argv[1:5]
lock = tomllib.loads(pathlib.Path(lock_path).read_text(encoding="utf-8"))
known_licenses = {
    "z3-src": "MIT",
    "z3-sys": "MIT",
    "libsqlite3-sys": "MIT",
    "openssl-src": "Apache-2.0",
}
vendored_vers = {}
components = []
for pkg in lock.get("package", []):
    name = pkg.get("name", "")
    ver = pkg.get("version", "")
    if name in known_licenses:
        vendored_vers[name] = ver
    entry = {
        "type": "library",
        "name": name,
        "version": ver,
        "purl": f"pkg:cargo/{name}@{ver}",
    }
    if name.startswith("prpl-"):
        entry["licenses"] = [{"license": {"id": "MIT"}}]
    elif name in known_licenses:
        entry["licenses"] = [{"license": {"id": known_licenses[name]}}]
    if "checksum" in pkg:
        entry["hashes"] = [{"alg": "SHA-256", "content": pkg["checksum"]}]
    components.append(entry)

components.extend([
    {
        "type": "library",
        "name": "libyaml",
        "version": "0.2.5",
        "purl": "pkg:generic/libyaml@0.2.5",
        "licenses": [{"license": {"id": "MIT"}}],
        "description": "Vendored C11 YAML 1.1 parser/emitter in crates/prpl-backend-c11/vendor/libyaml",
    },
    {
        "type": "library",
        "name": "z3-vendored",
        "version": f"z3-sys-{vendored_vers.get('z3-sys', 'unknown')}",
        "licenses": [{"license": {"id": "MIT"}}],
        "description": "Statically linked MIT Z3 SMT solver compiled via z3-src/z3-sys vendored feature",
    },
    {
        "type": "library",
        "name": "z3-src",
        "version": vendored_vers.get("z3-src", "unknown"),
        "purl": f"pkg:cargo/z3-src@{vendored_vers.get('z3-src', 'unknown')}",
        "licenses": [{"license": {"id": "MIT"}}],
        "description": "Vendored Z3 C++ source crate",
    },
    {
        "type": "library",
        "name": "libsqlite3-sys",
        "version": vendored_vers.get("libsqlite3-sys", "unknown"),
        "purl": f"pkg:cargo/libsqlite3-sys@{vendored_vers.get('libsqlite3-sys', 'unknown')}",
        "licenses": [{"license": {"id": "blessing"}}],
        "description": "Bundled SQLite C library via libsqlite3-sys",
    },
    {
        "type": "library",
        "name": "openssl-src",
        "version": vendored_vers.get("openssl-src", "unknown"),
        "purl": f"pkg:cargo/openssl-src@{vendored_vers.get('openssl-src', 'unknown')}",
        "licenses": [{"license": {"id": "Apache-2.0"}}],
        "description": "Vendored OpenSSL C library via openssl-src",
    },
])

sbom = {
    "bomFormat": "CycloneDX",
    "specVersion": "1.5",
    "version": 1,
    "metadata": {
        "authors": [{"name": "Radoslav Sandov"}],
        "component": {
            "type": "application",
            "name": "prpl",
            "version": version,
            "author": "Radoslav Sandov",
            "licenses": [{"license": {"id": "MIT"}}],
            "hashes": [{"alg": "SHA-256", "content": archive_sha}],
        }
    },
    "components": components,
}
pathlib.Path(out_path).write_text(json.dumps(sbom, indent=2) + "\n", encoding="utf-8")
PY

# 5. Multi-subject SLSA v1.0 Provenance covering all 5 release archives
cat > "$OUT_DIR/prpl-v${VERSION}.slsa.intoto.jsonl" <<EOF
{"_type":"https://in-toto.io/Statement/v1","subject":[{"name":"${ARCHIVE_NAME}","digest":{"sha256":"${ARCHIVE_SHA}"}},{"name":"${WASM_ARCHIVE}","digest":{"sha256":"${WASM_SHA}"}},{"name":"${JQ_ARCHIVE}","digest":{"sha256":"${JQ_SHA}"}},{"name":"${GREP_ARCHIVE}","digest":{"sha256":"${GREP_SHA}"}},{"name":"${TASK_ARCHIVE}","digest":{"sha256":"${TASK_SHA}"}}],"predicateType":"https://slsa.dev/provenance/v1","predicate":{"buildDefinition":{"buildType":"https://github.com/thecharge/prpl-lang/release/v1","externalParameters":{"sourceRepo":"https://github.com/thecharge/prpl-lang","gitCommit":"${GIT_REV}","sourceDateEpoch":${SOURCE_DATE_EPOCH}}},"runDetails":{"builder":{"id":"https://github.com/thecharge/prpl-lang/scripts/package_release.sh"}}}}
EOF

# 6. Plain-English Release Notes (ASD-STE100 compliant)
cat > "$OUT_DIR/RELEASE_NOTES_v${VERSION}.md" <<EOF
# PRPL v${VERSION} — Alpha Release Notes

Radoslav Sandov created PRPL (https://sndv.xyz) under the MIT license.

## Changes

- Install prpl-task with the Linux compiler, prpl-jq and prpl-grep. The installer checks all four versions.
- Inspect local release stages, timings and cache hits with prpl-task release-status from the source checkout.
- Build a WASI Preview 2 component with --target wasm32-wasip2. Use wasm32-wasip1 for numeric process exits.
- Compare first and repeat builds, executable sizes, times and memory in the [systems report](https://prpl.sndv.xyz/benchmarks/lang-bench-360/VISUALIZATIONS/report.html).
- Read file shards consistently in saved streams and direct loops.
- Check function contracts with prpl prove. Unsupported contracts return an inconclusive result.

- Compose records with spreads and intersections. Use optional fields, field overrides, and Omit to adapt existing types.
- Reuse named text types with length bounds, regex checks, and custom validation messages.
- Try [Account types](https://prpl.sndv.xyz/ide/#project=account_types) to see field errors and type-aware completions while editing.
- Read, validate, and write CSV, PSV, TSV, JSONL, JSON, and YAML on native and VM targets.
- Run the typed file example in the browser IDE and inspect all six files.
- Configure tree shaking and PIR optimization independently for executable and workspace builds.
- Replay the two-worker HTTP benchmark in the [Performance lab](https://prpl.sndv.xyz/benchmarks.html#http-ping).

## Verification

Download SHA256SUMS.txt and the listed assets. Run the following command in their directory.

\`\`\`bash
sha256sum --check SHA256SUMS.txt
\`\`\`

The release includes a CycloneDX SBOM and unsigned SLSA provenance.
Checksums detect file changes. They cannot authenticate the publisher.
This alpha targets experimentation with trusted programs.

## Quick Install

\`\`\`bash
./install.sh --archive ./${ARCHIVE_NAME}
prpl --version
prpl about
prpl-task -V
\`\`\`
EOF

rm -f "$OUT_DIR/prpl.1"
(cd "$OUT_DIR" && sha256sum "$ARCHIVE_NAME" "$WASM_ARCHIVE" "$JQ_ARCHIVE" "$GREP_ARCHIVE" "$TASK_ARCHIVE" install.sh "prpl-v${VERSION}.sbom.cdx.json" "prpl-v${VERSION}.slsa.intoto.jsonl" "RELEASE_NOTES_v${VERSION}.md" > SHA256SUMS.txt)

python3 "$ROOT/scripts/verify_release_assets.py" "$OUT_DIR" "$VERSION" --compiler-sha256 "$BIN_SHA1"
python3 -B "$ROOT/scripts/render_package_manifests.py" --check
bash "$ROOT/scripts/cross_release.sh" manifests --tag "v${VERSION}" --allow-placeholders --out-dir "$OUT_DIR/packaging" >/dev/null

if [[ "$VERIFY_ONLY" == "1" ]]; then
  PRPL_BIN="$BIN1" python3 -B "$ROOT/tests/hooks/test_cross_targets.py"
  python3 - "$OUT_DIR" "$VERSION" "$ARCHIVE_SHA" <<'PY'
import json, sys
out, ver, sha = sys.argv[1], sys.argv[2], sys.argv[3]
sbom = json.load(open(f"{out}/prpl-v{ver}.sbom.cdx.json"))
assert sbom["bomFormat"] == "CycloneDX" and sbom["specVersion"] == "1.5"
assert sbom["metadata"]["component"]["version"] == ver
assert sbom["metadata"]["component"]["author"] == "Radoslav Sandov"
assert sbom["metadata"]["component"]["hashes"][0]["content"] == sha
comps = sbom["components"]
assert len(comps) >= 50, f"expected multi-component SBOM, got {len(comps)}"
assert any(c["name"] == "z3-vendored" for c in comps)
slsa = json.load(open(f"{out}/prpl-v{ver}.slsa.intoto.jsonl"))
assert len(slsa["subject"]) == 5
assert slsa["subject"][0]["digest"]["sha256"] == sha
print(f"    SBOM & SLSA verified: {len(comps)} components + 5 release archives")
PY

  if command -v docker >/dev/null 2>&1 && docker image inspect ubuntu:24.04 >/dev/null 2>&1; then
    chmod 0644 "$ARCHIVE" "$OUT_DIR/SHA256SUMS.txt" "$OUT_DIR/$JQ_ARCHIVE" "$OUT_DIR/$GREP_ARCHIVE" "$OUT_DIR/$TASK_ARCHIVE"
    ZIG_MOUNT=()
    ZIG_PATH="$(command -v zig || true)"
    if [[ -n "$ZIG_PATH" ]]; then
      ZIG_REAL="$(readlink -f "$ZIG_PATH")"
      ZIG_DIR="$(dirname "$ZIG_REAL")"
      ZIG_MOUNT=(-v "$ZIG_DIR:/opt/zig:ro")
    fi
    docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" --network=none \
      -v "$OUT_DIR:/dist:ro" \
      -v "$ROOT/scripts/install.sh:/dist/install.sh:ro" \
      "${ZIG_MOUNT[@]}" \
      ubuntu:24.04 bash -c "
        set -euo pipefail
        export PATH=\"/opt/zig:\$PATH\"
        for forbidden in rustc cargo python3 z3; do
          if command -v \"\$forbidden\" >/dev/null 2>&1; then
            echo \"ERROR: clean host unexpectedly has \$forbidden\" >&2
            exit 1
          fi
        done
        cd \"\$(mktemp -d)\"
        PRPL_INSTALL_PREFIX=\"\$PWD/prpl-clean\" /dist/install.sh --archive /dist/${ARCHIVE_NAME}
        ./prpl-clean/bin/prpl --version | grep -qE \"^prpl ${VERSION}( \\([0-9a-f]{8}\\))?$\"
        ./prpl-clean/bin/prpl about | grep -q \"Radoslav Sandov\"
        ./prpl-clean/bin/prpl-jq -V | grep -q \"prpl-jq ${VERSION}\"
        ./prpl-clean/bin/prpl-grep -V | grep -q \"prpl-grep ${VERSION}\"
        ./prpl-clean/bin/prpl-task -V | grep -q \"prpl-task ${VERSION}\"
        tar -xzf /dist/${TASK_ARCHIVE} -C .
        ./prpl-task-v${VERSION}/prpl-task -V | grep -q \"prpl-task ${VERSION}\"
        tar -xzf /dist/${GREP_ARCHIVE} -C .
        ./prpl-grep-v${VERSION}/prpl-grep -V | grep -q \"prpl-grep ${VERSION}\"
        cat > ./hello.prpl <<'PRPL'
let xs = [10, 20, 30]
let mut s = 0
for x in xs {
    s += x
}
print(\`clean_host_sum={s}\`)
PRPL
        ./prpl-clean/bin/prpl check ./hello.prpl
        OUT_VM=\"\$(./prpl-clean/bin/prpl run --vm ./hello.prpl)\"
        test \"\$OUT_VM\" = \"clean_host_sum=60\"
        command -v zig >/dev/null 2>&1 || { echo 'Missing native Zig toolchain' >&2; exit 1; }
        {
          OUT_NAT=\"\$(./prpl-clean/bin/prpl run ./hello.prpl)\"
          test \"\$OUT_NAT\" = \"clean_host_sum=60\"
          ./prpl-clean/bin/prpl build ./hello.prpl -o ./hello_bin >/dev/null
          OUT_BIN=\"\$(./hello_bin)\"
          test \"\$OUT_BIN\" = \"clean_host_sum=60\"
          echo '    Clean-host Docker verified: VM + Native run + Native build + static prpl-grep (zero Rust/Python/Z3)'
        }
      "
  else
    echo "Missing required ubuntu:24.04 clean host image" >&2
    exit 1
  fi
  echo "Verified reproducible v${VERSION} release bundle (5 archives, CycloneDX 1.5 SBOM, 5-subject SLSA v1.0, offline clean-host Docker)."
else
  echo "Packaged v${VERSION} release bundle for $DESTINATION:"
  ls -lh "$OUT_DIR"
fi

finish_package_workspace "$DESTINATION"
if [[ -n "$COMPILER_RECEIPT" ]]; then
  printf '%s\n' "$BIN_SHA2" > "$COMPILER_RECEIPT"
fi

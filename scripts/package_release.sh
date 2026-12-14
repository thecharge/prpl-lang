#!/usr/bin/env bash
# Package complete reproducible MIT v1.0.0-alpha.3 PRPL release bundle:
#   - prpl-v<VER>-linux-x86_64.tar.gz (dual-build bit-for-bit verified + install.sh + man(1))
#   - prpl-v<VER>-wasm-bundle.tar.gz (Browser WASM-JIT IDE + Rust WASM LSP)
#   - prpl-jq-v<VER>-linux-x86_64.tar.gz (100% static musl 1 GB / 14 MB streaming JSON tool)
#   - prpl-grep-v<VER>-linux-x86_64.tar.gz (100% static musl SIMD + Thompson NFA ripgrep clone)
#   - CycloneDX 1.5 SBOM (exact Cargo.lock + z3-sys versions + author Radoslav Sandov)
#   - Multi-subject SLSA v1.0 provenance + SHA256SUMS.txt + RELEASE_NOTES_v<VER>.md
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' "$ROOT/Cargo.toml")"
GIT_REV="$(git rev-parse HEAD)"

VERIFY_ONLY=0
OUT_DIR=""
if [[ "${1:-}" == "--verify" ]]; then
  VERIFY_ONLY=1
  if [[ -n "${2:-}" ]]; then
    mkdir -p "$2"
    OUT_DIR="$(cd "$2" && pwd)"
  else
    OUT_DIR="$(mktemp -d /tmp/prpl_pkg_verify_XXXXXX)"
    trap 'rm -rf "$OUT_DIR"' EXIT
  fi
  chmod 0755 "$OUT_DIR"
else
  OUT_DIR="${1:-$ROOT/dist}"
  mkdir -p "$OUT_DIR"
  OUT_DIR="$(cd "$OUT_DIR" && pwd)"
fi

source "$ROOT/scripts/build_release_cli.sh"

echo "==> Building stripped release binary prpl v${VERSION} (build #1 in target/repro_release_1)..."
B1_TARGET="$ROOT/target/repro_release_1"
build_clean_release "$B1_TARGET"
BIN1="$B1_TARGET/release/prpl"
mkdir -p "$ROOT/target/release"
cp --remove-destination "$BIN1" "$ROOT/target/release/prpl"

echo "==> Building stripped release binary prpl v${VERSION} (independent build #2)..."
B2_TARGET="$ROOT/target/repro_release_2"
build_clean_release "$B2_TARGET"
BIN2="$B2_TARGET/release/prpl"

BIN_SIZE_MB="$(python3 -c 'import os,sys; print(f"{os.path.getsize(sys.argv[1])/(1024*1024):.2f}")' "$BIN1")"
BIN_SHA1="$(sha256sum "$BIN1" | awk '{print $1}')"
BIN_SHA2="$(sha256sum "$BIN2" | awk '{print $1}')"
echo "    build #1: ${BIN_SIZE_MB} MB sha256=${BIN_SHA1}"
echo "    build #2: ${BIN_SIZE_MB} MB sha256=${BIN_SHA2}"

if [[ "$BIN_SHA1" != "$BIN_SHA2" ]]; then
  echo "ERROR: independent release builds produced different binary hashes ($BIN_SHA1 != $BIN_SHA2)" >&2
  exit 1
fi

"$BIN1" help --man > "$OUT_DIR/prpl.1"

pack_cli_archive() {
  local bin_path="$1"
  local stage_root="$2"
  local archive_path="$3"
  local stage="$stage_root/prpl-v${VERSION}"
  mkdir -p "$stage/man"
  cp "$bin_path" "$stage/prpl"
  "$bin_path" build --level 3 "$ROOT/examples/prpl_jq/main.prpl" -o "$stage/prpl-jq"
  "$bin_path" build --level 3 "$ROOT/benchmarks/grep_rg/prpl_grep.prpl" -o "$stage/prpl-grep"
  chmod 0755 "$stage/prpl-jq" "$stage/prpl-grep"
  chmod 0755 "$stage/prpl"
  cp "$OUT_DIR/prpl.1" "$stage/man/prpl.1"
  cp "$ROOT/LICENSE" "$stage/LICENSE"
  cp "$ROOT/crates/prpl-backend-c11/vendor/libyaml/License" "$stage/libyaml-LICENSE"
  cp "$ROOT/scripts/install.sh" "$stage/install.sh"
  chmod 0755 "$stage/install.sh"
  tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
      -C "$stage_root" -cf - "prpl-v${VERSION}" | gzip -n > "$archive_path"
}

ARCHIVE_NAME="prpl-v${VERSION}-linux-x86_64.tar.gz"
ARCHIVE="$OUT_DIR/$ARCHIVE_NAME"
ARCHIVE2="$OUT_DIR/prpl-v${VERSION}-linux-x86_64.repro.tar.gz"
pack_cli_archive "$BIN1" "$OUT_DIR/stage1" "$ARCHIVE"
pack_cli_archive "$BIN2" "$OUT_DIR/stage2" "$ARCHIVE2"

SHA1="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
SHA2="$(sha256sum "$ARCHIVE2" | awk '{print $1}')"
if [[ "$SHA1" != "$SHA2" ]]; then
  echo "ERROR: release archive is not bit-for-bit reproducible ($SHA1 != $SHA2)" >&2
  exit 1
fi

rm -rf "$ARCHIVE2" "$OUT_DIR/stage1" "$OUT_DIR/stage2"

# 2. Package static musl prpl-jq and prpl-grep tools
echo "==> Building static musl prpl-jq and prpl-grep tools..."
TOOLS_STAGE="$OUT_DIR/tools_stage"
mkdir -p "$TOOLS_STAGE/prpl-jq-v${VERSION}" "$TOOLS_STAGE/prpl-grep-v${VERSION}"
"$BIN1" build --level 3 "$ROOT/examples/prpl_jq/main.prpl" -o "$TOOLS_STAGE/prpl-jq-v${VERSION}/prpl-jq" >/dev/null
"$BIN1" build --level 3 "$ROOT/benchmarks/grep_rg/prpl_grep.prpl" -o "$TOOLS_STAGE/prpl-grep-v${VERSION}/prpl-grep" >/dev/null
cp "$ROOT/LICENSE" "$TOOLS_STAGE/prpl-jq-v${VERSION}/LICENSE"
cp "$ROOT/LICENSE" "$TOOLS_STAGE/prpl-grep-v${VERSION}/LICENSE"
chmod 0755 "$TOOLS_STAGE/prpl-jq-v${VERSION}/prpl-jq" "$TOOLS_STAGE/prpl-grep-v${VERSION}/prpl-grep"

# Smoke-test both compiled static tools
"$TOOLS_STAGE/prpl-jq-v${VERSION}/prpl-jq" -V | grep -q "prpl-jq ${VERSION}"
"$TOOLS_STAGE/prpl-grep-v${VERSION}/prpl-grep" -V | grep -q "prpl-grep ${VERSION}"
GREP_HITS="$("$TOOLS_STAGE/prpl-grep-v${VERSION}/prpl-grep" -c -F "fn" "$ROOT/benchmarks/grep_rg/prpl_grep.prpl")"
test "$GREP_HITS" -ge 10

JQ_ARCHIVE="prpl-jq-v${VERSION}-linux-x86_64.tar.gz"
GREP_ARCHIVE="prpl-grep-v${VERSION}-linux-x86_64.tar.gz"
tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
    -C "$TOOLS_STAGE" -cf - "prpl-jq-v${VERSION}" | gzip -n > "$OUT_DIR/$JQ_ARCHIVE"
tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
    -C "$TOOLS_STAGE" -cf - "prpl-grep-v${VERSION}" | gzip -n > "$OUT_DIR/$GREP_ARCHIVE"
rm -rf "$TOOLS_STAGE"

# 3. Package Browser WASM-JIT IDE bundle
echo "==> Packaging Browser WASM-JIT IDE bundle..."
WASM_STAGE="$OUT_DIR/wasm_stage/prpl-wasm-v${VERSION}"
mkdir -p "$WASM_STAGE"
test -s "$ROOT/site/ide/pkg/prpl_wasm_web_bg.wasm"
cp -a "$ROOT/site/ide/." "$WASM_STAGE/"
cp "$ROOT/LICENSE" "$WASM_STAGE/LICENSE"
cp "$ROOT/crates/prpl-backend-c11/vendor/libyaml/License" "$WASM_STAGE/libyaml-LICENSE"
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

# 4. Generate CycloneDX 1.5 SBOM with exact Cargo.lock z3-sys version & author Radoslav Sandov
python3 - "$ROOT/Cargo.lock" "$OUT_DIR/prpl-v${VERSION}.sbom.cdx.json" "$VERSION" "$ARCHIVE_SHA" <<'PY'
import json, pathlib, sys, tomllib

lock_path, out_path, version, archive_sha = sys.argv[1:5]
lock = tomllib.loads(pathlib.Path(lock_path).read_text(encoding="utf-8"))
components = []
z3_sys_ver = "unknown"
for pkg in lock.get("package", []):
    name = pkg.get("name", "")
    ver = pkg.get("version", "")
    if name == "z3-sys":
        z3_sys_ver = ver
    entry = {
        "type": "library",
        "name": name,
        "version": ver,
        "purl": f"pkg:cargo/{name}@{ver}",
    }
    if "checksum" in pkg:
        entry["hashes"] = [{"alg": "SHA-256", "content": pkg["checksum"]}]
    components.append(entry)

components.append({
    "type": "library",
    "name": "z3-vendored",
    "version": f"z3-sys-{z3_sys_ver}",
    "licenses": [{"license": {"id": "MIT"}}],
    "description": "Statically linked MIT Z3 SMT solver compiled via z3-sys vendored feature",
})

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

# 5. Multi-subject SLSA v1.0 Provenance covering all 4 release archives
cat > "$OUT_DIR/prpl-v${VERSION}.slsa.intoto.jsonl" <<EOF
{"_type":"https://in-toto.io/Statement/v1","subject":[{"name":"${ARCHIVE_NAME}","digest":{"sha256":"${ARCHIVE_SHA}"}},{"name":"${WASM_ARCHIVE}","digest":{"sha256":"${WASM_SHA}"}},{"name":"${JQ_ARCHIVE}","digest":{"sha256":"${JQ_SHA}"}},{"name":"${GREP_ARCHIVE}","digest":{"sha256":"${GREP_SHA}"}}],"predicateType":"https://slsa.dev/provenance/v1","predicate":{"buildDefinition":{"buildType":"https://github.com/thecharge/prpl-lang/release/v1","externalParameters":{"sourceRepo":"https://github.com/thecharge/prpl-lang","gitCommit":"${GIT_REV}","sourceDateEpoch":${SOURCE_DATE_EPOCH}}},"runDetails":{"builder":{"id":"https://github.com/thecharge/prpl-lang/scripts/package_release.sh"}}}}
EOF

# 6. Plain-English Release Notes (ASD-STE100 compliant)
cat > "$OUT_DIR/RELEASE_NOTES_v${VERSION}.md" <<EOF
# PRPL v${VERSION} — Alpha Release Notes

Radoslav Sandov created PRPL (https://sndv.xyz) under the MIT license.

## Changes

- Typed records preserve type arguments in fields and generic accessors.
- The checker catches invalid assignments, incorrect payloads and mismatched generic returns.
- Update functions that promise any caller-selected type but return a fixed type. The bundled jq example shows the migration.
- Private package imports now fail before native and VM execution. Declared accessors take precedence over builtins in both engines.
- The HTTP ping example adds an offline IDE preview and a two-thread Linux loopback server.
- The [Performance lab](https://prpl.sndv.xyz/benchmarks.html#http-ping) includes a PRPL versus Go race and an interactive HTTP replay.
- The fixed handler accepts a limited set of bodyless HTTP requests. Use it for local experiments only.
- Throughput depends on pipelining, host load and the memory cap. The measurements cover the server container alone.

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
\`\`\`
EOF

rm -f "$OUT_DIR/prpl.1"
(cd "$OUT_DIR" && sha256sum "$ARCHIVE_NAME" "$WASM_ARCHIVE" "$JQ_ARCHIVE" "$GREP_ARCHIVE" install.sh "prpl-v${VERSION}.sbom.cdx.json" "prpl-v${VERSION}.slsa.intoto.jsonl" "RELEASE_NOTES_v${VERSION}.md" > SHA256SUMS.txt)

python3 "$ROOT/scripts/verify_release_assets.py" "$OUT_DIR" "$VERSION"

if [[ "$VERIFY_ONLY" == "1" ]]; then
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
assert len(slsa["subject"]) == 4
assert slsa["subject"][0]["digest"]["sha256"] == sha
print(f"    SBOM & SLSA verified: {len(comps)} components + 4 release archives")
PY

  if command -v docker >/dev/null 2>&1 && docker image inspect ubuntu:24.04 >/dev/null 2>&1; then
    chmod 0644 "$ARCHIVE" "$OUT_DIR/SHA256SUMS.txt" "$OUT_DIR/$JQ_ARCHIVE" "$OUT_DIR/$GREP_ARCHIVE"
    ZIG_MOUNT=()
    ZIG_PATH="$(command -v zig || true)"
    if [[ -n "$ZIG_PATH" ]]; then
      ZIG_REAL="$(readlink -f "$ZIG_PATH")"
      ZIG_DIR="$(dirname "$ZIG_REAL")"
      ZIG_MOUNT=(-v "$ZIG_DIR:/opt/zig:ro")
    fi
    docker run --rm --network=none \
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
        PRPL_INSTALL_PREFIX=/tmp/prpl-clean /dist/install.sh --archive /dist/${ARCHIVE_NAME}
        /tmp/prpl-clean/bin/prpl --version | grep -qx \"prpl ${VERSION}\"
        /tmp/prpl-clean/bin/prpl about | grep -q \"Radoslav Sandov\"
        /tmp/prpl-clean/bin/prpl-jq -V | grep -q \"prpl-jq ${VERSION}\"
        /tmp/prpl-clean/bin/prpl-grep -V | grep -q \"prpl-grep ${VERSION}\"
        tar -xzf /dist/${GREP_ARCHIVE} -C /tmp
        /tmp/prpl-grep-v${VERSION}/prpl-grep -V | grep -q \"prpl-grep ${VERSION}\"
        cat > /tmp/hello.prpl <<'PRPL'
let xs = [10, 20, 30]
let mut s = 0
for x in xs {
    s += x
}
print(\"clean_host_sum={s}\")
PRPL
        /tmp/prpl-clean/bin/prpl check /tmp/hello.prpl
        OUT_VM=\"\$(/tmp/prpl-clean/bin/prpl run --vm /tmp/hello.prpl)\"
        test \"\$OUT_VM\" = \"clean_host_sum=60\"
        if command -v zig >/dev/null 2>&1; then
          OUT_NAT=\"\$(/tmp/prpl-clean/bin/prpl run /tmp/hello.prpl)\"
          test \"\$OUT_NAT\" = \"clean_host_sum=60\"
          /tmp/prpl-clean/bin/prpl build /tmp/hello.prpl -o /tmp/hello_bin >/dev/null
          OUT_BIN=\"\$(/tmp/hello_bin)\"
          test \"\$OUT_BIN\" = \"clean_host_sum=60\"
          echo '    Clean-host Docker verified: VM + Native run + Native build + static prpl-grep (zero Rust/Python/Z3)'
        fi
      "
  else
    echo "Missing required ubuntu:24.04 clean host image" >&2
    exit 1
  fi
  echo "Verified reproducible v${VERSION} release bundle (4 archives, CycloneDX 1.5 SBOM, 4-subject SLSA v1.0, offline clean-host Docker)."
else
  echo "Packaged v${VERSION} release bundle in $OUT_DIR:"
  ls -lh "$OUT_DIR"
fi

# Retain the independent build until all packaging checks pass.
rm -rf "$B2_TARGET"

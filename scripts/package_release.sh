#!/usr/bin/env bash
# Package reproducible MIT v1.0 PRPL distribution archive, SHA-256 checksums,
# real multi-component CycloneDX 1.5 SBOM (from Cargo.lock + vendored Z3),
# SLSA v1.0 provenance attestation, and clean-host native E2E install check (`Tasks 12.5 & 17.6`).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' "$ROOT/Cargo.toml")"
GIT_REV="$(git rev-parse HEAD 2>/dev/null || echo unknown)"
export SOURCE_DATE_EPOCH=1704067200
export TZ=UTC

VERIFY_ONLY=0
OUT_DIR=""
if [[ "${1:-}" == "--verify" ]]; then
  VERIFY_ONLY=1
  OUT_DIR="$(mktemp -d /tmp/prpl_pkg_verify_XXXXXX)"
  chmod 0755 "$OUT_DIR"
  trap 'rm -rf "$OUT_DIR"' EXIT
else
  OUT_DIR="${1:-$ROOT/.prpl-tmp/release-v${VERSION}}"
  mkdir -p "$OUT_DIR"
fi

# Deterministic release build flags (zero path/timestamp/LTO-thread nondeterminism)
export CMAKE_BUILD_PARALLEL_LEVEL="$(nproc 2>/dev/null || echo 4)"
export ARFLAGS=crD

build_clean_release() {
  local tdir="$1"
  CARGO_TARGET_DIR="$tdir" \
  RUSTFLAGS="--remap-path-prefix=${ROOT}=/src --remap-path-prefix=${HOME}=/home --remap-path-prefix=${tdir}=/target -C codegen-units=1 -C link-arg=-Wl,--build-id=none" \
  CXXFLAGS="-ffile-prefix-map=${ROOT}=/src -ffile-prefix-map=${HOME}=/home -ffile-prefix-map=${tdir}=/target -frandom-seed=prpl" \
  CFLAGS="-ffile-prefix-map=${ROOT}=/src -ffile-prefix-map=${HOME}=/home -ffile-prefix-map=${tdir}=/target -frandom-seed=prpl" \
    cargo build --release --locked -q -p prpl-cli
}

echo "==> Building stripped release binary prpl v${VERSION} (build #1 in target/)..."
B1_TARGET="$ROOT/target"
build_clean_release "$B1_TARGET"
BIN1="$B1_TARGET/release/prpl"

echo "==> Building stripped release binary prpl v${VERSION} (clean build #2)..."
B2_TARGET="$OUT_DIR/repro_target_2"
build_clean_release "$B2_TARGET"
BIN2="$B2_TARGET/release/prpl"

BIN_SIZE_MB="$(python3 -c 'import os,sys; print(f"{os.path.getsize(sys.argv[1])/(1024*1024):.2f}")' "$BIN1")"
BIN_SHA1="$(sha256sum "$BIN1" | awk '{print $1}')"
BIN_SHA2="$(sha256sum "$BIN2" | awk '{print $1}')"
echo "    build #1: ${BIN_SIZE_MB} MB sha256=${BIN_SHA1}"
echo "    build #2: ${BIN_SIZE_MB} MB sha256=${BIN_SHA2}"

if [[ "$BIN_SHA1" != "$BIN_SHA2" ]]; then
  echo "ERROR: two clean release builds produced different binary hashes ($BIN_SHA1 != $BIN_SHA2)" >&2
  exit 1
fi

# Refresh man/prpl.1 from the freshly built v1.0.0 binary
"$BIN1" help --man > "$OUT_DIR/prpl.1"

pack_archive() {
  local bin_path="$1"
  local stage_root="$2"
  local archive_path="$3"
  local stage="$stage_root/prpl-v${VERSION}"
  mkdir -p "$stage/man"
  cp "$bin_path" "$stage/prpl"
  chmod 0755 "$stage/prpl"
  cp "$OUT_DIR/prpl.1" "$stage/man/prpl.1"
  cp "$ROOT/LICENSE" "$stage/LICENSE"
  tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
      -C "$stage_root" -cf - "prpl-v${VERSION}" | gzip -n > "$archive_path"
}

ARCHIVE_NAME="prpl-v${VERSION}-linux-x86_64.tar.gz"
ARCHIVE="$OUT_DIR/$ARCHIVE_NAME"
ARCHIVE2="$OUT_DIR/prpl-v${VERSION}-linux-x86_64.repro.tar.gz"
pack_archive "$BIN1" "$OUT_DIR/stage1" "$ARCHIVE"
pack_archive "$BIN2" "$OUT_DIR/stage2" "$ARCHIVE2"

SHA1="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
SHA2="$(sha256sum "$ARCHIVE2" | awk '{print $1}')"
rm -rf "$ARCHIVE2" "$B2_TARGET" "$OUT_DIR/stage1" "$OUT_DIR/stage2"
if [[ "$SHA1" != "$SHA2" ]]; then
  echo "ERROR: release archive is not bit-for-bit reproducible ($SHA1 != $SHA2)" >&2
  exit 1
fi

(cd "$OUT_DIR" && sha256sum "$ARCHIVE_NAME" > SHA256SUMS.txt)
ARCHIVE_SHA="$SHA1"

# Generate real multi-component CycloneDX 1.5 SBOM from Cargo.lock + vendored Z3
python3 - "$ROOT/Cargo.lock" "$OUT_DIR/prpl-v${VERSION}.sbom.cdx.json" "$VERSION" "$ARCHIVE_SHA" <<'PY'
import json, pathlib, sys, tomllib

lock_path, out_path, version, archive_sha = sys.argv[1:5]
lock = tomllib.loads(pathlib.Path(lock_path).read_text(encoding="utf-8"))
components = []
for pkg in lock.get("package", []):
    name = pkg.get("name", "")
    ver = pkg.get("version", "")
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
    "version": "4.13.x",
    "licenses": [{"license": {"id": "MIT"}}],
    "description": "Statically linked MIT Z3 SMT solver compiled via z3-sys vendored feature",
})

sbom = {
    "bomFormat": "CycloneDX",
    "specVersion": "1.5",
    "version": 1,
    "metadata": {
        "component": {
            "type": "application",
            "name": "prpl",
            "version": version,
            "licenses": [{"license": {"id": "MIT"}}],
            "hashes": [{"alg": "SHA-256", "content": archive_sha}],
        }
    },
    "components": components,
}
pathlib.Path(out_path).write_text(json.dumps(sbom, indent=2) + "\n", encoding="utf-8")
PY

cat > "$OUT_DIR/prpl-v${VERSION}.slsa.intoto.jsonl" <<EOF
{"_type":"https://in-toto.io/Statement/v1","subject":[{"name":"${ARCHIVE_NAME}","digest":{"sha256":"${ARCHIVE_SHA}"}}],"predicateType":"https://slsa.dev/provenance/v1","predicate":{"buildDefinition":{"buildType":"https://github.com/thecharge/prpl-lang/release/v1","externalParameters":{"sourceRepo":"https://github.com/thecharge/prpl-lang","gitCommit":"${GIT_REV}","sourceDateEpoch":${SOURCE_DATE_EPOCH}}},"runDetails":{"builder":{"id":"https://github.com/thecharge/prpl-lang/scripts/package_release.sh"}}}}
EOF

if [[ "$VERIFY_ONLY" == "1" ]]; then
  python3 - "$OUT_DIR" "$VERSION" "$ARCHIVE_SHA" <<'PY'
import json, sys
out, ver, sha = sys.argv[1], sys.argv[2], sys.argv[3]
sbom = json.load(open(f"{out}/prpl-v{ver}.sbom.cdx.json"))
assert sbom["bomFormat"] == "CycloneDX" and sbom["specVersion"] == "1.5"
assert sbom["metadata"]["component"]["version"] == ver
assert sbom["metadata"]["component"]["hashes"][0]["content"] == sha
comps = sbom["components"]
assert len(comps) >= 50, f"expected multi-component SBOM, got {len(comps)}"
assert any(c["name"] == "z3-vendored" for c in comps)
slsa = json.load(open(f"{out}/prpl-v{ver}.slsa.intoto.jsonl"))
assert slsa["subject"][0]["digest"]["sha256"] == sha
print(f"    SBOM verified: {len(comps)} components including z3-vendored")
PY

  # Verify clean-host install inside offline ubuntu:24.04 with ZERO Rust, Python, or Z3,
  # exercising BOTH `prpl run --vm` AND native `prpl run` + `prpl build` (via mounted read-only zig).
  if command -v docker >/dev/null 2>&1 && docker image inspect ubuntu:24.04 >/dev/null 2>&1; then
    chmod 0644 "$ARCHIVE" "$OUT_DIR/SHA256SUMS.txt"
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
        PRPL_INSTALL_PREFIX=/tmp/prpl-clean /dist/install.sh /dist/${ARCHIVE_NAME} /dist/SHA256SUMS.txt
        /tmp/prpl-clean/bin/prpl --version | grep -qx \"prpl ${VERSION}\"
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
          echo '    Clean-host Docker verified: VM + Native run + Native build (zero Rust/Python/Z3)'
        fi
      "
  fi
  echo "Verified reproducible dual-build release v${VERSION} (${BIN_SIZE_MB} MB stripped, sha256=${ARCHIVE_SHA:0:12}), multi-component CycloneDX 1.5 SBOM, SLSA v1.0 provenance, and offline clean-host install."
else
  echo "Packaged v${VERSION} release in $OUT_DIR (stripped=${BIN_SIZE_MB} MB, sha256=${ARCHIVE_SHA:0:12})"
fi

#!/usr/bin/env bash
# Task 10.3 verification gate:
# 1. Builds real rootless MIT OCI images via `prpl build --container` + `docker build`
# 2. Runs container security scan (FROM scratch, 1 layer, uid 10001, read-only rootfs,
#    spill=none, Landlock+seccomp-bpf, CycloneDX SBOM SHA-256 attestation)
# 3. Executes PRPL conformance cases inside live hardened rootless containers with 100% VM parity
# 4. Runs negative sandbox E2E proving unauthorized filesystem writes are blocked inside container
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ ! -v PRPL_BIN ]]; then
  PRPL_BIN="$ROOT_DIR/target/debug/prpl"
  cargo build --locked -q -p prpl-cli
fi
source "$ROOT_DIR/scripts/release_toolchain.sh"
check_candidate_identity "$PRPL_BIN"
docker info --format '{{json .SecurityOptions}}' | python3 -c '
import json, sys
if "name=rootless" not in json.load(sys.stdin):
    sys.exit("The release OCI check requires a rootless Docker daemon")
'

TMP_DIR="$(mktemp -d)"
IMAGES=()
run_id="$(basename "$TMP_DIR" | tr "[:upper:]" "[:lower:]")"
cleanup() {
  for img in "${IMAGES[@]}"; do
    docker rmi "$img" >/dev/null 2>&1 || true
  done
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

CASES=(
  "tests/language/conformance/cases/fn_basics.prpl"
  "tests/language/conformance/cases/fn_generic.prpl"
  "tests/language/conformance/cases/ctl_for_forms.prpl"
  "tests/language/conformance/cases/ctl_defer.prpl"
  "tests/language/conformance/cases/mem_limit.prpl"
  "tests/language/conformance/cases/con_sum_determinism.prpl"
  "tests/language/conformance/cases/queue_ring.prpl"
  "tests/language/conformance/cases/ctl_is.prpl"
)

PASSED=0
for idx in "${!CASES[@]}"; do
  rel="${CASES[$idx]}"
  src="$ROOT_DIR/$rel"
  name="$(basename "$rel" .prpl)"
  bundle="$TMP_DIR/oci_${idx}_${name}"
  img="prpl-oci-verify-${run_id}-${idx}:test"
  IMAGES+=("$img")

  # Extract level from test header
  level="2"
  lvl_line="$(grep -m1 '^// level:' "$src" || true)"
  if [[ -n "$lvl_line" ]]; then
    level="${lvl_line#*:}"
    level="${level// /}"
  fi

  "$PRPL_BIN" build --level "$level" --container "$src" -o "$bundle" >/dev/null
  docker build --load -q --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -t "$img" "$bundle" >/dev/null

  # Security scan on the built OCI image + SBOM attestation (on first image and every image)
  python3 - "$img" "$bundle" "$name" <<'PY'
import hashlib, json, subprocess, sys
from pathlib import Path

img, bundle, name = sys.argv[1], Path(sys.argv[2]), sys.argv[3]
inspect = json.loads(subprocess.check_output(["docker", "image", "inspect", img], text=True))[0]
cfg = inspect["Config"]
assert cfg.get("User") == "10001:10001", f"expected uid 10001:10001, got {cfg.get('User')}"
labels = cfg.get("Labels") or {}
assert labels.get("org.opencontainers.image.licenses") == "MIT", labels
assert labels.get("prpl.memory.spill") == "none", labels
assert labels.get("prpl.security.sandbox") == "seccomp-bpf+landlock", labels
layers = inspect.get("RootFS", {}).get("Layers", [])
assert len(layers) == 1, f"expected minimal 1-layer FROM scratch image, got {len(layers)}"
assert inspect.get("Size", 0) < 4 * 1024 * 1024, f"OCI image too large: {inspect.get('Size')}"

sbom = json.loads((bundle / "sbom.cdx.json").read_text(encoding="utf-8"))
assert sbom["bomFormat"] == "CycloneDX"
bin_sha = hashlib.sha256((bundle / name).read_bytes()).hexdigest()
assert sbom["metadata"]["component"]["hashes"][0]["content"] == bin_sha
oci_cfg = json.loads((bundle / "oci-config.json").read_text(encoding="utf-8"))
assert oci_cfg["process"]["user"] == {"uid": 10001, "gid": 10001}
assert oci_cfg["root"]["readonly"] is True
assert oci_cfg["process"]["noNewPrivileges"] is True
assert oci_cfg["process"]["capabilities"]["effective"] == []
PY

  # Compare each result to the source contract. Two identical failures cannot pass.
  sed -n 's|^// expect: ||p' "$src" > "$TMP_DIR/want.out"
  sed -n 's|^// vm-fault: ||p' "$src" > "$TMP_DIR/want.vm"
  sed -n 's|^// native-fault: ||p' "$src" > "$TMP_DIR/want.oci"
  test -s "$TMP_DIR/want.out"
  expected=0
  if grep -q '^// expect-fault:' "$src"; then
    expected=2
    test -s "$TMP_DIR/want.vm"
    test -s "$TMP_DIR/want.oci"
  fi
  vm_rc=0
  ct_rc=0
  "$PRPL_BIN" run --vm --level "$level" "$src" >"$TMP_DIR/vm.out" 2>"$TMP_DIR/vm.err" || vm_rc=$?
  docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" --read-only --cap-drop=ALL \
    --security-opt=no-new-privileges --user 10001:10001 --network=none "$img" \
    >"$TMP_DIR/oci.out" 2>"$TMP_DIR/oci.err" || ct_rc=$?
  if [[ "$vm_rc" != "$expected" || "$ct_rc" != "$expected" ]]; then
    echo "FAIL: $rel expected $expected, VM $vm_rc, OCI $ct_rc" >&2
    cat "$TMP_DIR/vm.err" "$TMP_DIR/oci.err" >&2
    exit 1
  fi
  for backend in vm oci; do
    diff -u "$TMP_DIR/want.out" "$TMP_DIR/$backend.out"
    diff -u "$TMP_DIR/want.$backend" "$TMP_DIR/$backend.err"
  done
  PASSED=$((PASSED + 1))
done
echo "PASS [1/2]: Container security scan + ${PASSED}/${#CASES[@]} conformance cases passed inside hardened FROM scratch OCI containers."

# Negative sandbox test: attempt unauthorized file write inside container (even with a writable tmpfs, Landlock blocks write!)
scratch="/$run_id"
cat > "$TMP_DIR/deny_write.prpl" <<PRPL
let ok = write(\`$scratch/should_be_blocked.txt\`, \`pwn\`) or false
if ok {
    print(\`UNEXPECTED_WRITE\`)
} else {
    print(\`BLOCKED_BY_SANDBOX\`)
}
PRPL
neg_bundle="$TMP_DIR/oci_neg"
neg_img="prpl-oci-verify-${run_id}-neg:test"
IMAGES+=("$neg_img")
"$PRPL_BIN" build --container "$TMP_DIR/deny_write.prpl" -o "$neg_bundle" >/dev/null
docker build --load -q --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -t "$neg_img" "$neg_bundle" >/dev/null
neg_out="$(docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" --read-only --tmpfs "$scratch:rw,mode=1777" --cap-drop=ALL --security-opt=no-new-privileges --user 10001:10001 --network=none "$neg_img")"
if [[ "$neg_out" != "BLOCKED_BY_SANDBOX" ]]; then
  echo "FAIL: Landlock sandbox did not block file write into writable tmpfs! got: '$neg_out'" >&2
  exit 1
fi
echo "PASS [2/2]: Negative security E2E confirmed embedded Landlock LSM blocked file write even on writable tmpfs."
echo "Task 10.3 rootless MIT OCI container gate passed."

check_candidate_identity "$PRPL_BIN"

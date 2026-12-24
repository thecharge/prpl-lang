#!/usr/bin/env bash
# Run only in the fixture's private workspace.
set -euo pipefail
source "$ROOT/scripts/release_toolchain.sh"
source "$ROOT/scripts/delivery_evidence.sh"
mkdir repo
cd repo
git init -q
git -c user.name=Fixture -c user.email=fixture@example.invalid commit --allow-empty -qm initial
delivery_head="$(delivery_revision)"
candidate="$(realpath ../compiler)"
cp /usr/bin/true "$candidate"
work="$(mktemp -d ../gate.XXXXXXXX)"
record_gate checkpoint "$candidate"
record_gate catalog "$candidate"
if record_gate fuzz /usr/bin/false; then exit 1; fi
if seal_delivery; then exit 1; fi
for stage in fuzz site differential examples editor browser standalone; do
    record_gate "$stage" "$candidate"
done
if seal_delivery; then exit 1; fi
record_gate mutations "$candidate"
cp "$work/gates" "$work/original"
sed -i '/ examples$/d' "$work/gates"
if seal_delivery; then exit 1; fi
cp "$work/original" "$work/gates"
sed -i '1s/^/stale/' "$work/gates"
if seal_delivery; then exit 1; fi
cp "$work/original" "$work/gates"
touch dirty
if seal_delivery; then exit 1; fi
mv dirty "$work/"
cp /usr/bin/false "$candidate"
if seal_delivery; then exit 1; fi
cp /usr/bin/true "$candidate"
[[ ! -e "$work-qualified.txt" ]]
cp "$work/identities.jsonl" "$work/complete"
for field in compiler data host tools; do
    sed "1s/\"$field\":/\"missing\":/" "$work/complete" > "$work/identities.jsonl"
    if seal_delivery; then exit 1; fi
    [[ ! -e "$work-qualified.jsonl" ]]
done
cp "$work/complete" "$work/identities.jsonl"
seal_delivery
cmp "$work-qualified.jsonl" "$work/complete"
cmp "$work-qualified.txt" "$work/original"

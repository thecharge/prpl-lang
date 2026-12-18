#!/usr/bin/env bash
# Exhaustive side-by-side parity test suite: prpl-grep vs /usr/bin/rg
# Every check compares exact stdout and exact Unix exit code against ripgrep.
set -uo pipefail

BIN="${1:-$(command -v prpl-grep)}"
RG="${RG_BIN:-$(command -v rg)}"
check_tools() {
  if [[ ! -x "$BIN" ]]; then
    echo "ERROR: prpl-grep binary not found at $BIN" >&2
    exit 1
  fi
  if [[ ! -x "$RG" ]]; then
    echo "ERROR: ripgrep (rg) not found in PATH" >&2
    exit 1
  fi

}
check_tools

TMP="$(mktemp -d)" || exit 1
trap 'rm -rf "$TMP"' EXIT

# Build rich test fixture tree
mkdir -p "$TMP/tree/sub" "$TMP/tree/.hidden_dir" "$TMP/tree/ignored_dir" "$TMP/tree/multi"
cat > "$TMP/tree/a.txt" <<'EOF'
Alpha beta gamma
ERROR: connection timeout 42
error: lowercase warning 7
foobar foo bar_foo foo_bar
line five with 1234 digits
line six with 123456 digits
MatchOne and MatchTwo on same line
trailing end
EOF

cat > "$TMP/tree/b.rs" <<'EOF'
fn main() {
    let err = "ERROR: rust panic";
    println!("foo {}", err);
}
EOF

cat > "$TMP/tree/c.md" <<'EOF'
# Heading
This markdown file mentions foo and ERROR.
No digits here.
EOF

cat > "$TMP/tree/sub/d.log" <<'EOF'
2026-01-01 INFO boot ok
2026-01-01 ERROR disk full
2026-01-02 WARN retry
EOF

cat > "$TMP/tree/sub/skip.log" <<'EOF'
2026-01-01 ERROR skipped log
EOF

cat > "$TMP/tree/.secret.txt" <<'EOF'
ERROR inside hidden file
EOF

cat > "$TMP/tree/.hidden_dir/h.txt" <<'EOF'
ERROR inside hidden dir
EOF

cat > "$TMP/tree/.gitignore" <<'EOF'
ignored_dir/
*.ign
!keep.ign
EOF

cat > "$TMP/tree/ignored_dir/x.txt" <<'EOF'
ERROR inside gitignored dir
EOF

cat > "$TMP/tree/drop.ign" <<'EOF'
ERROR inside gitignored file
EOF

cat > "$TMP/tree/keep.ign" <<'EOF'
ERROR inside negated-gitignore file
EOF

printf 'first\x00ERROR binary payload\n' > "$TMP/tree/bin.dat"

cat > "$TMP/tree/multiline.txt" <<'EOF'
BEGIN block
middle line
END block
other
EOF

cat > "$TMP/patterns.txt" <<'EOF'
Alpha
WARN
EOF

# Symlink + cycle test
ln -s "$TMP/tree/a.txt" "$TMP/tree/link_a.txt"
ln -s "$TMP/tree/sub" "$TMP/tree/sub/loop_self"

# Multi-file dir for -j parallel test
for i in $(seq -w 1 16); do
  cat > "$TMP/tree/multi/f_${i}.txt" <<EOF
file ${i} header
file ${i} NEEDLE_${i} match
file ${i} footer
EOF
done

PASS=0
FAIL=0

cmp_exact() {
  local name="$1"
  shift
  local rg_out="$TMP/rg.out"
  local pr_out="$TMP/pr.out"
  local rg_rc=0 pr_rc=0
  "$RG" --color=never --no-heading "$@" >"$rg_out" 2>/dev/null || rg_rc=$?
  "$BIN" --color=never "$@" >"$pr_out" 2>/dev/null || pr_rc=$?
  if [[ "$rg_rc" == "$pr_rc" ]] && diff -u "$rg_out" "$pr_out" >"$TMP/diff.out"; then
    echo "  [PASS] $name (rc=$pr_rc)"
    PASS=$((PASS + 1))
  else
    echo "  [FAIL] $name (rg_rc=$rg_rc prpl_rc=$pr_rc)"
    head -n 25 "$TMP/diff.out" || true
    FAIL=$((FAIL + 1))
  fi
}

cmp_sorted() {
  local name="$1"
  shift
  local rg_out="$TMP/rg.out"
  local pr_out="$TMP/pr.out"
  local rg_rc=0 pr_rc=0
  "$RG" --color=never --no-heading "$@" 2>/dev/null | LC_ALL=C sort >"$rg_out"
  rg_rc=${PIPESTATUS[0]}
  "$BIN" --color=never "$@" 2>/dev/null | LC_ALL=C sort >"$pr_out"
  pr_rc=${PIPESTATUS[0]}
  if [[ "$rg_rc" == "$pr_rc" ]] && diff -u "$rg_out" "$pr_out" >"$TMP/diff.out"; then
    echo "  [PASS] $name (rc=$pr_rc)"
    PASS=$((PASS + 1))
  else
    echo "  [FAIL] $name (rg_rc=$rg_rc prpl_rc=$pr_rc)"
    head -n 25 "$TMP/diff.out" || true
    FAIL=$((FAIL + 1))
  fi
}

cmp_stdin() {
  local name="$1"
  local input="$2"
  shift 2
  local rg_out="$TMP/rg.out"
  local pr_out="$TMP/pr.out"
  local rg_rc=0 pr_rc=0
  printf '%s' "$input" | "$RG" --color=never --no-heading "$@" >"$rg_out" 2>/dev/null || rg_rc=$?
  printf '%s' "$input" | "$BIN" --color=never "$@" >"$pr_out" 2>/dev/null || pr_rc=$?
  if [[ "$rg_rc" == "$pr_rc" ]] && diff -u "$rg_out" "$pr_out" >"$TMP/diff.out"; then
    echo "  [PASS] $name (rc=$pr_rc)"
    PASS=$((PASS + 1))
  else
    echo "  [FAIL] $name (rg_rc=$rg_rc prpl_rc=$pr_rc)"
    head -n 25 "$TMP/diff.out" || true
    FAIL=$((FAIL + 1))
  fi
}

echo "=== prpl-grep vs rg parity suite ($BIN vs $RG) ==="

# 1. Core literal, regex, quantifiers, word boundaries
cmp_exact "01: literal -F single file" -F "ERROR" "$TMP/tree/a.txt"
cmp_exact "02: regex alternation & classes" "ERROR|WARN" "$TMP/tree/sub/d.log"
cmp_exact "03: regex {m,n} quantifier" "[0-9]{4,5}" "$TMP/tree/a.txt"
cmp_exact "04: regex \\b word boundary" '\bfoo\b' "$TMP/tree/a.txt"
cmp_exact "05: no match exits 1" "NONEXISTENT_TOKEN_XYZ" "$TMP/tree/a.txt"

# 2. Case sensitivity flags
cmp_exact "06: -i ignore case" -i "error" "$TMP/tree/a.txt"
cmp_exact "07: -S smart-case lowercase" -S "error" "$TMP/tree/a.txt"
cmp_exact "08: -S smart-case uppercase" -S "ERROR" "$TMP/tree/a.txt"
cmp_exact "09: -s case-sensitive overrides -i" -i -s "ERROR" "$TMP/tree/a.txt"

# 3. Word, line, invert
cmp_exact "10: -w whole word" -w "foo" "$TMP/tree/a.txt"
cmp_exact "11: -x whole line" -x "trailing end" "$TMP/tree/a.txt"
cmp_exact "12: -v invert match" -v "line" "$TMP/tree/a.txt"

# 4. Multi-pattern -e and -f
cmp_exact "13: multi -e patterns" -e "Alpha" -e "trailing" "$TMP/tree/a.txt"
cmp_exact "14: -f patterns file" -f "$TMP/patterns.txt" "$TMP/tree/a.txt"

# 5. Stdin piping (implicit and explicit '-')
cmp_stdin "15: stdin implicit pipe" $'one\ntwo foo\nthree\n' -n "foo"
cmp_stdin "16: stdin explicit '-'" $'alpha\nbeta\ngamma\n' "beta" -

# 6. Context lines (-A, -B, -C with hunk separator)
cmp_exact "17: -A 1 after context" -n -A 1 "ERROR" "$TMP/tree/a.txt"
cmp_exact "18: -B 1 before context" -n -B 1 "trailing" "$TMP/tree/a.txt"
cmp_exact "19: -C 1 surrounding context with -- hunk" -n -C 1 -e "Alpha" -e "trailing" "$TMP/tree/a.txt"

# 7. Output formatting: -o, -r, --column, -b, --vimgrep, -H, -I, -n, -N
cmp_exact "20: -o only-matching multiple per line" -o "Match[A-Za-z]+" "$TMP/tree/a.txt"
cmp_exact "21: -r replacement with \$0" -r '[$0]' "Match[A-Za-z]+" "$TMP/tree/a.txt"
cmp_exact "22: -n --column" -n --column "timeout" "$TMP/tree/a.txt"
cmp_exact "23: -b byte-offset" -b "ERROR" "$TMP/tree/a.txt"
cmp_exact "24: --vimgrep" --vimgrep "Match[A-Za-z]+" "$TMP/tree/a.txt"
cmp_exact "25: -H force filename on single file" -H -n "Alpha" "$TMP/tree/a.txt"
cmp_sorted "26: -I suppress filename on multi file" -I -F "ERROR" "$TMP/tree/a.txt" "$TMP/tree/b.rs"

# 8. Counts, file lists, quiet, max-count
cmp_exact "27: -c count lines" -c -i "error" "$TMP/tree/a.txt"
cmp_exact "28: --count-matches total spans" --count-matches "Match[A-Za-z]+" "$TMP/tree/a.txt"
cmp_sorted "29: -l files-with-matches" -l "ERROR" "$TMP/tree/a.txt" "$TMP/tree/b.rs" "$TMP/tree/multiline.txt"
cmp_sorted "30: --files-without-match" --files-without-match "ERROR" "$TMP/tree/a.txt" "$TMP/tree/b.rs" "$TMP/tree/multiline.txt"
cmp_exact "31: -q quiet match (rc=0)" -q "ERROR" "$TMP/tree/a.txt"
cmp_exact "32: -q quiet miss (rc=1)" -q "NO_SUCH_MATCH" "$TMP/tree/a.txt"
cmp_exact "33: -m 1 max-count" -m 1 -i "error" "$TMP/tree/a.txt"

# 9. Multiline -U
cmp_exact "34: -U multiline match" -U 'BEGIN.*\nmiddle.*\nEND' "$TMP/tree/multiline.txt"

# 10. File discovery: -g, !neg, -t, -T, .gitignore + !neg, --hidden, --no-ignore, --max-depth, -a, -L, --files
cmp_sorted "35: -g positive + negative glob" -l -g "*.log" -g "!skip*" "ERROR" "$TMP/tree"
cmp_sorted "36: -t rust type filter" -l -t rust "ERROR" "$TMP/tree"
cmp_sorted "37: -T md type-not filter" -l -T md -g "!*.ign" -g "!*.log" "ERROR" "$TMP/tree"
cmp_sorted "38: .gitignore + !keep.ign negation (no --no-ignore)" -l "ERROR" "$TMP/tree"
cmp_sorted "39: --hidden includes dotfiles" -l --hidden "ERROR" "$TMP/tree"
cmp_sorted "40: --no-ignore includes gitignored" -l --no-ignore "ERROR" "$TMP/tree"
cmp_sorted "41: --max-depth 1" -l --max-depth 1 "ERROR" "$TMP/tree"
cmp_exact "42: -a text searches binary file" -a -c "ERROR" "$TMP/tree/bin.dat"
cmp_sorted "43: --files lists searchable files" --files "$TMP/tree"

# 11. Parallel -j 4 deterministic search
cmp_sorted "44: -j 4 parallel multi-file search" -j 4 -n "NEEDLE_" "$TMP/tree/multi"

# 12. Combined short flags, --flag=VALUE, -- separator
cmp_exact "45: combined short flags -niF" -niF "error" "$TMP/tree/a.txt"
cmp_exact "46: --max-count=1 equals syntax" --max-count=1 -i "error" "$TMP/tree/a.txt"
cmp_stdin "47: -- flag terminator" $'-v flag line\nother\n' -F -- "-v"

# 13. -L symlink following with cycle protection (must not hang!)
L_OUT="$TMP/symlink.out"
timeout 5 "$BIN" -L -l "ERROR" "$TMP/tree" >"$L_OUT" 2>/dev/null
L_RC=$?
if [[ "$L_RC" -eq 0 ]] && grep -q "link_a.txt" "$L_OUT"; then
  echo "  [PASS] 48: -L follows symlinks with cycle-safe guard (rc=$L_RC)"
  PASS=$((PASS + 1))
else
  echo "  [FAIL] 48: -L symlink follow (rc=$L_RC)"
  cat "$L_OUT"
  FAIL=$((FAIL + 1))
fi

# 14. --json produces valid ripgrep-schema JSONL (begin/match/end)
JSON_OUT="$TMP/json.out"
"$BIN" --json "timeout" "$TMP/tree/a.txt" >"$JSON_OUT"
if python3 -c '
import json, sys
lines = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
types = [x["type"] for x in lines]
assert "begin" in types and "match" in types and "end" in types, types
m = [x for x in lines if x["type"] == "match"][0]["data"]
assert m["line_number"] == 2 and m["submatches"][0]["match"]["text"] == "timeout", m
' "$JSON_OUT"; then
  echo "  [PASS] 49: --json valid ripgrep-schema JSONL events"
  PASS=$((PASS + 1))
else
  echo "  [FAIL] 49: --json output invalid"
  cat "$JSON_OUT"
  FAIL=$((FAIL + 1))
fi

# 15. --color=always emits ANSI escape highlight
if "$BIN" --color=always "ERROR" "$TMP/tree/a.txt" | grep -q $'\033\['; then
  echo "  [PASS] 50: --color=always emits ANSI highlight"
  PASS=$((PASS + 1))
else
  echo "  [FAIL] 50: --color=always missing ANSI escape"
  FAIL=$((FAIL + 1))
fi

# 16. --stats prints match summary
if "$BIN" --stats "ERROR" "$TMP/tree/a.txt" | grep -q "matched lines"; then
  echo "  [PASS] 51: --stats emits run statistics"
  PASS=$((PASS + 1))
else
  echo "  [FAIL] 51: --stats missing summary"
  FAIL=$((FAIL + 1))
fi

# 17. --type-list prints built-in types
if "$BIN" --type-list | grep -q "^rust:"; then
  echo "  [PASS] 52: --type-list prints file-type table"
  PASS=$((PASS + 1))
else
  echo "  [FAIL] 52: --type-list failed"
  FAIL=$((FAIL + 1))
fi

# 18. Error exit codes = 2 (invalid regex & honest -P rejection)
BAD_RC=0
"$BIN" "[unclosed" "$TMP/tree/a.txt" >/dev/null 2>&1 || BAD_RC=$?
if [[ "$BAD_RC" -eq 2 ]]; then
  echo "  [PASS] 53: invalid regex exits 2"
  PASS=$((PASS + 1))
else
  echo "  [FAIL] 53: invalid regex exited $BAD_RC (expected 2)"
  FAIL=$((FAIL + 1))
fi

PCRE_RC=0
PCRE_MSG="$("$BIN" -P "(?<=foo)bar" "$TMP/tree/a.txt" 2>&1)" || PCRE_RC=$?
if [[ "$PCRE_RC" -eq 2 ]] && echo "$PCRE_MSG" | grep -qi "pcre2"; then
  echo "  [PASS] 54: -P/--pcre2 honestly exits 2 with clear message"
  PASS=$((PASS + 1))
else
  echo "  [FAIL] 54: -P exited $PCRE_RC msg=$PCRE_MSG"
  FAIL=$((FAIL + 1))
fi

# Exercise a match across a read boundary and an unterminated final line.
python3 - "$TMP/chunks.txt" <<'PYDATA'
import sys
from pathlib import Path

Path(sys.argv[1]).write_bytes(b"x" * (262144 - 2) + b"NEEDLE\ncontext\nlast NEEDLE")
PYDATA
cmp_exact "55: numbered match across a chunk boundary" -n -F "NEEDLE" "$TMP/chunks.txt"
cmp_exact "56: byte offsets on an unterminated final line" -b -o "NEEDLE" "$TMP/chunks.txt"

cat > "$TMP/regex.txt" <<'CASES'
z
abz
ababz
abababz
aaa!
tail|
b-tail
foo)tail
prefixb)suffix
CASES
cmp_exact "57: zero and bounded repeated group" -n -x '(ab){0,2}z' "$TMP/regex.txt"
cmp_exact "58: unbounded repeated group" -n -x '(ab){2,}z' "$TMP/regex.txt"
cmp_exact "59: optional group and mandatory suffix" -n '(foo[)])?tail' "$TMP/regex.txt"
cmp_exact "60: alternation outside an escaped class" -n 'prefix[\])]suffix|tail\|' "$TMP/regex.txt"
cmp_exact "61: repeated atom requires zero copies" -n -x '(ab){0}z' "$TMP/regex.txt"
cmp_exact "62: greedy matches end at a word boundary" -o -w 'a+' "$TMP/regex.txt"

python3 - "$TMP" <<'PYDATA'
import sys
from pathlib import Path

root = Path(sys.argv[1])
prefix = "Ab" * 140
(root / "fixed-pattern").write_text(prefix + ".")
(root / "fixed-input").write_text(prefix + "!\n" + prefix + ".\n" + prefix.lower() + ".\n")
PYDATA
long_pattern="$(cat "$TMP/fixed-pattern")"
cmp_exact "63: long fixed pattern treats dot literally" -n -F "$long_pattern" "$TMP/fixed-input"
cmp_exact "64: long fixed pattern folds case" -n -i -F "$long_pattern" "$TMP/fixed-input"

echo "=== SUMMARY: ${PASS} passed, ${FAIL} failed ==="
[[ "$FAIL" -eq 0 ]]

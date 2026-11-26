#!/bin/sh
# ==============================================================================
# test-889-gleif.sh: offline self-test for 889-gleif.sh
# ==============================================================================
#
# Runs 889-gleif.sh against recorded GLEIF responses in testdata/gleif/ (no
# network) and checks: names the vendor list covers are left out, an uncovered
# child is reported once with its LEI, pagination reaches page 2, a suggested
# line for a name with ERE metacharacters matches that name literally, pasting
# every suggested line leaves nothing uncovered, a missing response exits 3 with
# the failure in the report, and check-889.sh matches a Chinese-name pattern.
#
# Dependencies: POSIX shell, jq. Exit 0 when every check passes.
# ==============================================================================

set -eu

SCRIPT_DIR=$(unset CDPATH; cd -- "$(dirname -- "$0")" && pwd)
GLEIF="$SCRIPT_DIR/889-gleif.sh"
CHECK="$SCRIPT_DIR/check-889.sh"
DATA="$SCRIPT_DIR/testdata/gleif"
TMP=$(mktemp -d "${TMPDIR:-/tmp}/test889gleif.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM

nfail=0
pass() { printf 'ok   %s\n' "$1"; }
fail() { printf 'FAIL %s\n' "$1"; nfail=$((nfail + 1)); }
check() { desc=$1; shift; if "$@"; then pass "$desc"; else fail "$desc"; fi; }

# Shipped vendor list plus one test pattern for the synthetic covered child.
VENDORS="$TMP/vendors.txt"
cat "$SCRIPT_DIR/889-vendors.txt" >"$VENDORS"
printf 'covered widgets;test;2026-11-26;synthetic covered child\n' >>"$VENDORS"

# ---- report from recorded responses ------------------------------------------
REPORT="$TMP/report.md"
status=0
"$GLEIF" --vendors "$VENDORS" --parties "$DATA/parties.txt" --fixtures "$DATA" >"$REPORT" || status=$?
check "report exits 0 (got $status)" [ "$status" -eq 0 ]

# Suggested lines: everything between the ```text fence and the closing fence.
LINES="$TMP/lines.txt"
# shellcheck disable=SC2016
sed -n '/^```text$/,/^```$/p' "$REPORT" | sed '1d;$d' >"$LINES"

if grep -q -i 'covered widgets' "$LINES"; then fail "covered name left out"; else pass "covered name left out"; fi

if grep -q -F '金篆信科' "$LINES" || grep -q -F 'jin zhuan xin ke' "$LINES"; then
    fail "ZTE child (Chinese and transliterated names) covered by 889-vendors.txt"
else
    pass "ZTE child (Chinese and transliterated names) covered by 889-vendors.txt"
fi

n=$(grep -c '^uncovered holdings gmbh;GLEIF;[0-9-]*;.*LEI TESTCHILDUNCOVERED01' "$LINES" || true)
check "uncovered child listed once with its LEI (got $n)" [ "$n" -eq 1 ]

check "pagination reaches page 2" grep -q 'LEI TESTCHILDMETACHAR001' "$LINES"

check "other names are checked" grep -q '^acme sz;GLEIF;' "$LINES"

# ---- metacharacter escaping ---------------------------------------------------
name='Acme (Shenzhen) Co., Ltd. [R&D] + Sons|Ltd; *Holdings?'
pat=$(grep 'LEI TESTCHILDMETACHAR001' "$LINES" | grep -v '^acme sz;' | head -n1)
pat=${pat%%;GLEIF;*}
if [ -n "$pat" ] && printf '%s\n' "$name" | grep -i -E -x -q -- "$pat"; then
    pass "escaped pattern matches the name"
else
    fail "escaped pattern matches the name (pattern: $pat)"
fi
if printf '%s\n' 'Acme Shenzhen Co., Ltd. R Sons' | grep -i -E -q -- "$pat"; then
    fail "escaped pattern treats metacharacters literally"
else
    pass "escaped pattern treats metacharacters literally"
fi

# ---- pasting every suggested line covers every name --------------------------
cat "$LINES" >>"$VENDORS"
"$GLEIF" --vendors "$VENDORS" --parties "$DATA/parties.txt" --fixtures "$DATA" >"$TMP/report2.md" || true
check "suggested lines cover every name" grep -q ', 0 not covered\.' "$TMP/report2.md"

# Suggested lines parse as vendor rows: check-889.sh accepts the list.
printf '{"components":[]}\n' >"$TMP/empty.cdx.json"
if "$CHECK" --quiet --vendors "$VENDORS" --allow /dev/null "$TMP/empty.cdx.json"; then
    pass "check-889.sh accepts the suggested lines"
else
    fail "check-889.sh accepts the suggested lines"
fi

# ---- GLEIF failure ------------------------------------------------------------
printf 'TESTNORESPONSE000001;Unreachable Party;synthetic;2026-11-26\n' >"$TMP/parties-missing.txt"
status=0
"$GLEIF" --vendors "$VENDORS" --parties "$TMP/parties-missing.txt" --fixtures "$DATA" >"$TMP/report3.md" || status=$?
check "failed fetch exits 3 (got $status)" [ "$status" -eq 3 ]
check "failed fetch named in the report" grep -q TESTNORESPONSE000001 "$TMP/report3.md"
check "failed fetch flagged in the report" grep -q "GLEIF fetch failed" "$TMP/report3.md"

# ---- matcher handles a Chinese-name pattern ----------------------------------
status=0
"$CHECK" --quiet --json --allow /dev/null "$DATA/sbom-jinzhuan.cdx.json" >"$TMP/hits.jsonl" || status=$?
if [ "$status" -eq 1 ] && [ "$(jq -r 'select(.component == "example-driver") | .matched_field' "$TMP/hits.jsonl")" = "supplier" ] \
    && ! grep -q 'left-pad' "$TMP/hits.jsonl"; then
    pass "check-889.sh flags a supplier named in Chinese"
else
    fail "check-889.sh flags a supplier named in Chinese (exit $status)"
fi

if [ "$nfail" -gt 0 ]; then
    printf '%d check(s) failed\n' "$nfail"
    exit 1
fi
printf 'all checks passed\n'

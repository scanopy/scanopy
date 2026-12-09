#!/bin/sh
# ==============================================================================
# test-889-candidates.sh: offline self-test for 889-gleif.sh and 889-samgov.sh
# ==============================================================================
#
# Runs both candidate scripts against recorded responses in testdata/ (no
# network, no API key) and checks: covered names are left out, uncovered names
# come out once as rows citing their LEI or UEI, pagination reaches the last
# page, names with ERE metacharacters get literal patterns, a declined row is
# not proposed again, pasting every row leaves nothing new, SAM.gov records that
# aren't GSA Section 889 records are ignored, a missing response exits 3, a
# missing key exits 2, and check-889.sh matches a Chinese-name pattern.
#
# Dependencies: POSIX shell, jq. Exit 0 when every check passes.
# ==============================================================================

set -eu

SCRIPT_DIR=$(unset CDPATH; cd -- "$(dirname -- "$0")" && pwd)
GLEIF="$SCRIPT_DIR/889-gleif.sh"
SAMGOV="$SCRIPT_DIR/889-samgov.sh"
CHECK="$SCRIPT_DIR/check-889.sh"
GDATA="$SCRIPT_DIR/testdata/gleif"
SDATA="$SCRIPT_DIR/testdata/samgov"
TMP=$(mktemp -d "${TMPDIR:-/tmp}/test889cand.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM

nfail=0
pass() { printf 'ok   %s\n' "$1"; }
fail() { printf 'FAIL %s\n' "$1"; nfail=$((nfail + 1)); }
check() { desc=$1; shift; if "$@"; then pass "$desc"; else fail "$desc"; fi; }
lacks() { ! grep -q "$@"; }
misses() { ! printf '%s\n' "$1" | grep -i -E -q -- "$2"; }
matches_whole() { printf '%s\n' "$1" | grep -i -E -x -q -- "$2"; }

# Shipped vendor list plus one test pattern for the synthetic covered child.
VENDORS="$TMP/vendors.txt"
cat "$SCRIPT_DIR/889-vendors.txt" >"$VENDORS"
printf 'covered widgets;test;2026-11-26;synthetic covered child\n' >>"$VENDORS"
NODECLINED="$TMP/declined-empty.txt"
: >"$NODECLINED"

gleif() { "$GLEIF" --vendors "$VENDORS" --parties "$GDATA/parties.txt" --fixtures "$GDATA" "$@"; }
samgov() { "$SAMGOV" --vendors "$VENDORS" --fixtures "$SDATA" "$@"; }

# ---- GLEIF ---------------------------------------------------------------------
ROWS="$TMP/gleif-rows.txt"
status=0
gleif --declined "$NODECLINED" --rows "$ROWS" >"$TMP/gleif.md" || status=$?
check "gleif: exits 0 (got $status)" [ "$status" -eq 0 ]
check "gleif: covered name left out" lacks -i 'covered widgets' "$ROWS"
check "gleif: ZTE child (Chinese and transliterated) covered by 889-vendors.txt" \
    lacks -e '金篆信科' -e 'jin zhuan xin ke' "$ROWS"
n=$(grep -c '^uncovered holdings gmbh;GLEIF;[0-9-]*;.*LEI TESTCHILDUNCOVERED01' "$ROWS" || true)
check "gleif: uncovered child listed once with its LEI (got $n)" [ "$n" -eq 1 ]
check "gleif: pagination reaches page 2" grep -q 'LEI TESTCHILDMETACHAR001' "$ROWS"
check "gleif: other names are checked" grep -q '^acme sz;GLEIF;' "$ROWS"
check "gleif: report fences the same rows" grep -q -F "$(head -n1 "$ROWS")" "$TMP/gleif.md"

name='Acme (Shenzhen) Co., Ltd. [R&D] + Sons|Ltd; *Holdings?'
pat=$(grep 'LEI TESTCHILDMETACHAR001' "$ROWS" | grep -v '^acme sz;' | head -n1)
pat=${pat%%;GLEIF;*}
check "gleif: escaped pattern matches the name" \
    matches_whole "$name" "$pat"
check "gleif: escaped pattern treats metacharacters literally" \
    misses "Acme Shenzhen Co., Ltd. R Sons" "$pat"

# Declining a row: moved to the declined list unchanged, it isn't proposed again.
DECLINED="$TMP/declined.txt"
grep '^uncovered holdings gmbh;' "$ROWS" >"$DECLINED"
gleif --declined "$DECLINED" --rows "$TMP/gleif-rows2.txt" >"$TMP/gleif2.md" || true
check "gleif: declined row not proposed again" lacks '^uncovered holdings gmbh;' "$TMP/gleif-rows2.txt"
check "gleif: declined row counted" grep -q ', 1 declined in' "$TMP/gleif2.md"

# Parties with no LEI: searched by legal name; a live record replaces the row.
check "gleif: search finds a live LEI and skips the DUPLICATE" \
    grep -q '| Found Party | .* | LEI \[TESTFOUNDPARTY000001\]' "$TMP/gleif.md"
check "gleif: search with no record reports no LEI yet" grep -q '| Absent Party | .* | no LEI yet |' "$TMP/gleif.md"
cp "$GDATA/parties.txt" "$TMP/parties.txt"
"$GLEIF" --vendors "$VENDORS" --parties "$TMP/parties.txt" --fixtures "$GDATA" --update-parties >/dev/null || true
check "gleif: --update-parties writes the found LEI" \
    grep -q '^TESTFOUNDPARTY000001;Found Party;https://search.gleif.org/#/record/TESTFOUNDPARTY000001;' "$TMP/parties.txt"
check "gleif: --update-parties keeps the unfound row" grep -q '^-;Absent Party;' "$TMP/parties.txt"
check "gleif: --update-parties keeps every other line" \
    [ "$(grep -c -v 'Found Party' "$TMP/parties.txt")" -eq "$(grep -c -v 'Found Party' "$GDATA/parties.txt")" ]
check "gleif: without --update-parties the party list is untouched" \
    grep -q '^-;Found Party;' "$GDATA/parties.txt"

# ---- SAM.gov -------------------------------------------------------------------
SROWS="$TMP/sam-rows.txt"
status=0
samgov --declined "$NODECLINED" --rows "$SROWS" >"$TMP/sam.md" || status=$?
check "samgov: exits 0 with fixtures and no key (got $status)" [ "$status" -eq 0 ]
check "samgov: covered 889 record left out" lacks -i 'huawei' "$SROWS"
check "samgov: OFAC record ignored" lacks 'DAMUC456MZU6' "$TMP/sam.md"
check "samgov: GSA record without a Section 889 comment ignored" lacks 'TESTUEI00002' "$TMP/sam.md"
check "samgov: pagination reaches page 1" grep -q '^example radio \\(shenzhen\\) co\\., ltd\\.;SAM.gov;.*UEI TESTUEI00001' "$SROWS"
check "samgov: aka names are checked" grep -q '^example radio sz;SAM.gov;' "$SROWS"
check "samgov: cross references are not names" lacks -i 'unrelated cross ref' "$SROWS"

status=0
env -u SAM_GOV_API_KEY "$SAMGOV" --vendors "$VENDORS" >/dev/null 2>&1 || status=$?
check "samgov: missing key exits 2 (got $status)" [ "$status" -eq 2 ]

# ---- both: pasting every row leaves nothing new, and the rows parse ----------
cat "$ROWS" "$SROWS" >>"$VENDORS"
gleif --declined "$NODECLINED" >"$TMP/gleif3.md" || true
samgov --declined "$NODECLINED" >"$TMP/sam3.md" || true
check "gleif: pasted rows cover every name" grep -q ', 0 new\.' "$TMP/gleif3.md"
check "samgov: pasted rows cover every name" grep -q ', 0 new\.' "$TMP/sam3.md"
printf '{"components":[]}\n' >"$TMP/empty.cdx.json"
check "check-889.sh accepts the pasted rows" \
    "$CHECK" --quiet --vendors "$VENDORS" --allow /dev/null "$TMP/empty.cdx.json"

# ---- fetch failures -------------------------------------------------------------
printf 'TESTNORESPONSE000001;Unreachable Party;synthetic;2026-11-26\n' >"$TMP/parties-missing.txt"
status=0
"$GLEIF" --vendors "$VENDORS" --parties "$TMP/parties-missing.txt" --fixtures "$GDATA" >"$TMP/gleif4.md" || status=$?
check "gleif: failed fetch exits 3 (got $status)" [ "$status" -eq 3 ]
check "gleif: failed fetch named in the report" grep -q TESTNORESPONSE000001 "$TMP/gleif4.md"

mkdir "$TMP/sam-partial"
cp "$SDATA/page-0.json" "$TMP/sam-partial/"
status=0
"$SAMGOV" --vendors "$VENDORS" --fixtures "$TMP/sam-partial" >"$TMP/sam4.md" || status=$?
check "samgov: missing page exits 3 (got $status)" [ "$status" -eq 3 ]
check "samgov: missing page named in the report" grep -q '^page 1: no recorded response' "$TMP/sam4.md"

# ---- matcher handles a Chinese-name pattern ------------------------------------
status=0
"$CHECK" --quiet --json --allow /dev/null "$GDATA/sbom-jinzhuan.cdx.json" >"$TMP/hits.jsonl" || status=$?
check "check-889.sh exits 1 on a supplier named in Chinese (got $status)" [ "$status" -eq 1 ]
check "check-889.sh attributes the hit to the supplier field" \
    [ "$(jq -r 'select(.component == "example-driver") | .matched_field' "$TMP/hits.jsonl")" = "supplier" ]
check "check-889.sh leaves the unrelated component alone" lacks 'left-pad' "$TMP/hits.jsonl"

if [ "$nfail" -gt 0 ]; then
    printf '%d check(s) failed\n' "$nfail"
    exit 1
fi
printf 'all checks passed\n'

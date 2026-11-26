#!/bin/sh
# ==============================================================================
# 889-gleif.sh: GLEIF subsidiaries report for the 889 vendor-list review
# ==============================================================================
#
# For each named FAR 52.204-25 party's LEI (889-gleif-parties.txt), fetches the
# GLEIF Level 2 children (direct and ultimate) and lists every child name (legal
# name, other names, transliterated names) that no pattern in 889-vendors.txt
# matches, with a ready-to-paste `pattern;source;date;note` line citing the
# child's LEI. Prints a Markdown report on stdout for the quarterly review issue.
#
# The report is input for a maintainer. It never edits 889-vendors.txt, and the
# matcher (check-889.sh) stays offline. GLEIF needs no API key.
#
# Dependencies: POSIX shell, curl, jq.
#
# ------------------------------------------------------------------------------
# USAGE
# ------------------------------------------------------------------------------
#   889-gleif.sh [OPTIONS]
#
# OPTIONS
#   --vendors FILE   Vendor pattern list (default: 889-vendors.txt next to this
#                    script).
#   --parties FILE   Named-party LEI list (default: 889-gleif-parties.txt next to
#                    this script).
#   --fixtures DIR   Read recorded GLEIF responses from DIR instead of the
#                    network. File names: <lei>-<relation>-<page>.json, where
#                    relation is direct-children or ultimate-children.
#   -h, --help       Show this help and exit.
#
# EXIT STATUS
#   0   Report complete.
#   2   Usage error / missing dependency.
#   3   At least one GLEIF fetch failed. The report still prints, names the
#       failed fetches, and lists what the other fetches returned.
# ==============================================================================

# Backticks in the printf strings below are Markdown, not command substitution.
# shellcheck disable=SC2016

set -eu

PROG="889-gleif.sh"
SCRIPT_DIR=$(unset CDPATH; cd -- "$(dirname -- "$0")" && pwd)
VENDORS="$SCRIPT_DIR/889-vendors.txt"
PARTIES="$SCRIPT_DIR/889-gleif-parties.txt"
FIXTURES=""
API="https://api.gleif.org/api/v1"
PAGE_SIZE=200

usage() {
    sed -n '/^# USAGE$/,/^# ===/p' "$0" | sed 's/^# \{0,1\}//; s/^#$//'
}

err() { printf '%s: %s\n' "$PROG" "$1" >&2; }

while [ $# -gt 0 ]; do
    case "$1" in
        --vendors) [ $# -ge 2 ] || { err "--vendors needs a value"; exit 2; }; VENDORS="$2"; shift 2 ;;
        --vendors=*) VENDORS="${1#*=}"; shift ;;
        --parties) [ $# -ge 2 ] || { err "--parties needs a value"; exit 2; }; PARTIES="$2"; shift 2 ;;
        --parties=*) PARTIES="${1#*=}"; shift ;;
        --fixtures) [ $# -ge 2 ] || { err "--fixtures needs a value"; exit 2; }; FIXTURES="$2"; shift 2 ;;
        --fixtures=*) FIXTURES="${1#*=}"; shift ;;
        -h|--help) usage; exit 0 ;;
        *) err "unknown argument: $1"; exit 2 ;;
    esac
done

command -v jq >/dev/null 2>&1 || { err "jq is required but not found on PATH"; exit 2; }
if [ -z "$FIXTURES" ]; then
    command -v curl >/dev/null 2>&1 || { err "curl is required but not found on PATH"; exit 2; }
fi
[ -f "$VENDORS" ] || { err "vendor list not found: $VENDORS"; exit 2; }
[ -f "$PARTIES" ] || { err "party list not found: $PARTIES"; exit 2; }

US=$(printf '\037')
TMP=$(mktemp -d "${TMPDIR:-/tmp}/gleif889.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM

# ---- vendor patterns (same parsing as check-889.sh) --------------------------
PAT_FILE="$TMP/patterns"
: >"$PAT_FILE"
while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in ''|'#'*) continue ;; esac
    pattern=${line%%;*}
    [ -n "$pattern" ] || continue
    printf '%s\n' "$pattern" >>"$PAT_FILE"
done <"$VENDORS"
[ -s "$PAT_FILE" ] || { err "vendor list has no usable patterns: $VENDORS"; exit 2; }

covered() {
    # True if any vendor pattern matches $1 (case-insensitive ERE, per pattern,
    # as check-889.sh matches component fields).
    while IFS= read -r p; do
        if printf '%s\n' "$1" | grep -i -E -q -- "$p" 2>/dev/null; then
            return 0
        fi
    done <"$PAT_FILE"
    return 1
}

# ---- fetching ----------------------------------------------------------------
FAILURES="$TMP/failures"
: >"$FAILURES"

fetch() {
    # $1 lei  $2 relation  $3 page  $4 output file. Returns non-zero on failure
    # and records it in $FAILURES.
    if [ -n "$FIXTURES" ]; then
        src="$FIXTURES/$1-$2-$3.json"
        if [ ! -f "$src" ]; then
            printf '%s %s page %s: no recorded response (%s)\n' "$1" "$2" "$3" "$src" >>"$FAILURES"
            return 1
        fi
        cp "$src" "$4"
    else
        url="$API/lei-records/$1/$2?page%5Bsize%5D=$PAGE_SIZE&page%5Bnumber%5D=$3"
        if ! curl -sS -f --retry 2 --max-time 60 \
                -H 'Accept: application/vnd.api+json' -o "$4" "$url" 2>"$TMP/curl.err"; then
            printf '%s %s page %s: %s\n' "$1" "$2" "$3" "$(tr '\n' ' ' <"$TMP/curl.err")" >>"$FAILURES"
            return 1
        fi
    fi
    if ! jq -e '(.data | type) == "array"' "$4" >/dev/null 2>&1; then
        printf '%s %s page %s: response has no data array\n' "$1" "$2" "$3" >>"$FAILURES"
        return 1
    fi
}

# Rows: party_lei US party US relation US child_lei US name
NAMES="$TMP/names"
: >"$NAMES"
COUNTS="$TMP/counts"
: >"$COUNTS"
nparty=0

while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in ''|'#'*) continue ;; esac
    lei=${line%%;*}
    rest=${line#*;}
    party=${rest%%;*}
    [ -n "$lei" ] || continue
    nparty=$((nparty + 1))
    for rel in direct-children ultimate-children; do
        page=1
        last=1
        total="failed"
        while [ "$page" -le "$last" ]; do
            out="$TMP/resp"
            if ! fetch "$lei" "$rel" "$page" "$out"; then
                total="failed"
                break
            fi
            if [ "$page" -eq 1 ]; then
                last=$(jq -r '.meta.pagination.lastPage // 1' "$out")
                total=$(jq -r '.meta.pagination.total // (.data | length)' "$out")
            fi
            jq -r --arg plei "$lei" --arg party "$party" --arg rel "$rel" '
                .data[] | .id as $id | .attributes.entity as $e
                | ([$e.legalName.name?] + [$e.otherNames[]?.name] + [$e.transliteratedOtherNames[]?.name])
                | map(select(. != null and . != "")) | unique[]
                | [$plei, $party, $rel, $id, .] | join("\u001f")
            ' "$out" >>"$NAMES"
            page=$((page + 1))
        done
        printf '%s%s%s%s%s%s%s\n' "$lei" "$US" "$party" "$US" "$rel" "$US" "$total" >>"$COUNTS"
    done
done <"$PARTIES"
[ "$nparty" -gt 0 ] || { err "party list has no LEIs: $PARTIES"; exit 2; }

# ---- coverage ----------------------------------------------------------------
# One row per (party, child LEI, name); a child listed as both a direct and an
# ultimate child is checked once.
UNIQ="$TMP/uniq"
cut -d "$US" -f 1,2,4,5 "$NAMES" | sort -u >"$UNIQ"

today=$(date -u +%Y-%m-%d)
nnames=0
ncovered=0
UNCOVERED="$TMP/uncovered"
: >"$UNCOVERED"

while IFS="$US" read -r plei party clei name; do
    nnames=$((nnames + 1))
    if covered "$name"; then
        ncovered=$((ncovered + 1))
        continue
    fi
    # Literal pattern: lowercase, escape ERE metacharacters, and replace ';'
    # (the vendor-list delimiter) with '.' so the line still parses.
    pat=$(printf '%s\n' "$name" | tr '[:upper:]' '[:lower:]' \
        | sed 's/[][\\.*^$+?(){}|]/\\&/g; s/;/./g')
    printf '%s;GLEIF;%s;%s, LEI %s, GLEIF child of %s (LEI %s)\n' \
        "$pat" "$today" "$name" "$clei" "$party" "$plei" >>"$UNCOVERED"
done <"$UNIQ"
nuncovered=$((nnames - ncovered))

# ---- report ------------------------------------------------------------------
printf '## GLEIF subsidiaries report\n\n'
printf 'Generated %s by `tools/889/889-gleif.sh` from GLEIF Level 2 relationship data' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
if [ -n "$FIXTURES" ]; then
    printf ' (recorded responses in `%s`).\n\n' "$FIXTURES"
else
    printf ' (%s).\n\n' "$API"
fi

printf '| Party | LEI | Direct children | Ultimate children |\n'
printf '|---|---|---|---|\n'
while IFS="$US" read -r lei party rel total; do
    if [ "$rel" = "direct-children" ]; then
        dtotal=$total
    else
        printf '| %s | [%s](https://search.gleif.org/#/record/%s) | %s | %s |\n' \
            "$party" "$lei" "$lei" "$dtotal" "$total"
    fi
done <"$COUNTS"
printf '\n'

printf '%d child name(s) checked: %d covered by `tools/889/889-vendors.txt`, %d not covered.\n\n' \
    "$nnames" "$ncovered" "$nuncovered"

if [ -s "$UNCOVERED" ]; then
    printf 'Review each name below. Paste the lines you accept into `tools/889/889-vendors.txt`:\n\n'
    printf '```text\n'
    cat "$UNCOVERED"
    printf '```\n\n'
fi

status=0
if [ -s "$FAILURES" ]; then
    printf '**GLEIF fetch failed** for the requests below, so this report is incomplete. The manual checklist still applies.\n\n'
    printf '```text\n'
    cat "$FAILURES"
    printf '```\n\n'
    status=3
fi

printf 'GLEIF lists only the relationships a company reports. Children filed as reporting exceptions (non-consolidating, non-public) and parties with no LEI do not appear here. Parties searched and not found are recorded in `tools/889/889-gleif-parties.txt`.\n'

exit "$status"

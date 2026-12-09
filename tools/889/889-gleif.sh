#!/bin/sh
# ==============================================================================
# 889-gleif.sh: GLEIF subsidiary candidates for the 889 vendor list
# ==============================================================================
#
# For each named FAR 52.204-25 party's LEI (889-gleif-parties.txt), fetches the
# GLEIF Level 2 children (direct and ultimate) and lists every child name (legal
# name, other names, transliterated names) that no pattern in 889-vendors.txt
# matches and 889-declined.txt doesn't hold, as a ready-to-paste
# `pattern;GLEIF;date;note` row citing the child's LEI. Prints a Markdown report
# on stdout; 889-vendors-refresh.yml puts the rows in a pull request.
#
# The matcher (check-889.sh) stays offline. GLEIF needs no API key.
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
#   --declined FILE  Reviewed and rejected candidate rows (default:
#                    889-declined.txt next to this script, if present).
#   --parties FILE   Named-party LEI list (default: 889-gleif-parties.txt next to
#                    this script).
#   --rows FILE      Also write the new rows, one per line, to FILE.
#   --update-parties Replace a '-' row in the party list with the LEI a search
#                    found.
#   --fixtures DIR   Read recorded GLEIF responses from DIR instead of the
#                    network. File names: <lei>-<relation>-<page>.json, where
#                    relation is direct-children or ultimate-children;
#                    a name search reads search-<party>.json, with every
#                    character outside A-Z, a-z, 0-9 in the party name as '-'.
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
DECLINED="$SCRIPT_DIR/889-declined.txt"
PARTIES="$SCRIPT_DIR/889-gleif-parties.txt"
ROWS_OUT=""
UPDATE_PARTIES=""
FIXTURES=""
API="https://api.gleif.org/api/v1"
PAGE_SIZE=200

# shellcheck source=tools/889/lib-889.sh
. "$SCRIPT_DIR/lib-889.sh"

usage() {
    sed -n '/^# USAGE$/,/^# ===/p' "$0" | sed 's/^# \{0,1\}//; s/^#$//'
}

need() { [ $# -ge 2 ] || { lib_err "$1 needs a value"; exit 2; }; }

while [ $# -gt 0 ]; do
    case "$1" in
        --vendors) need "$@"; VENDORS="$2"; shift 2 ;;
        --declined) need "$@"; DECLINED="$2"; shift 2 ;;
        --parties) need "$@"; PARTIES="$2"; shift 2 ;;
        --rows) need "$@"; ROWS_OUT="$2"; shift 2 ;;
        --update-parties) UPDATE_PARTIES=1; shift ;;
        --fixtures) need "$@"; FIXTURES="$2"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) lib_err "unknown argument: $1"; exit 2 ;;
    esac
done

command -v jq >/dev/null 2>&1 || { lib_err "jq is required but not found on PATH"; exit 2; }
if [ -z "$FIXTURES" ]; then
    command -v curl >/dev/null 2>&1 || { lib_err "curl is required but not found on PATH"; exit 2; }
fi
[ -f "$PARTIES" ] || { lib_err "party list not found: $PARTIES"; exit 2; }

US=$(printf '\037')
TMP=$(mktemp -d "${TMPDIR:-/tmp}/gleif889.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM

lib_load "$VENDORS" "$DECLINED"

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

# Candidates: name US note. A child listed as both a direct and an ultimate
# child gets the same note, so lib_classify checks it once.
CANDIDATES="$TMP/candidates"
: >"$CANDIDATES"
COUNTS="$TMP/counts"
: >"$COUNTS"
nparty=0

SEARCHED="$TMP/searched"
: >"$SEARCHED"

search_lei() {
    # $1 party  $2 exact legal name. Prints the LEI of the first live record
    # with that legal name, or nothing. Returns non-zero on a fetch failure.
    out="$TMP/search"
    if [ -n "$FIXTURES" ]; then
        slug=$(printf '%s' "$1" | tr -c 'A-Za-z0-9' '-')
        src="$FIXTURES/search-$slug.json"
        if [ ! -f "$src" ]; then
            printf 'search "%s": no recorded response (%s)\n' "$2" "$src" >>"$FAILURES"
            return 1
        fi
        cp "$src" "$out"
    else
        q=$(jq -rn --arg s "$2" '$s | @uri')
        if ! curl -sS -f --retry 2 --max-time 60 -H 'Accept: application/vnd.api+json' \
                -o "$out" "$API/lei-records?filter%5Bentity.legalName%5D=$q" 2>"$TMP/curl.err"; then
            printf 'search "%s": %s\n' "$2" "$(tr '\n' ' ' <"$TMP/curl.err")" >>"$FAILURES"
            return 1
        fi
    fi
    if ! jq -e '(.data | type) == "array"' "$out" >/dev/null 2>&1; then
        printf 'search "%s": response has no data array\n' "$2" >>"$FAILURES"
        return 1
    fi
    # DUPLICATE, ANNULLED, RETIRED and MERGED records don't identify the party.
    jq -r '[.data[] | select(.attributes.registration.status as $s
            | ["ISSUED", "LAPSED", "PENDING_TRANSFER", "PENDING_ARCHIVAL"] | index($s))
            | .id][0] // empty' "$out"
}

while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in ''|'#'*) continue ;; esac
    lei=${line%%;*}
    rest=${line#*;}
    party=${rest%%;*}
    rest=${rest#*;}
    source=${rest%%;*}
    [ -n "$lei" ] || continue
    nparty=$((nparty + 1))
    if [ "$lei" = "-" ]; then
        if found=$(search_lei "$party" "$source"); then
            printf '%s%s%s%s%s\n' "$party" "$US" "$source" "$US" "${found:-none}" >>"$SEARCHED"
        else
            printf '%s%s%s%sfailed\n' "$party" "$US" "$source" "$US" >>"$SEARCHED"
        fi
        continue
    fi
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
            jq -r --arg plei "$lei" --arg party "$party" '
                .data[] | .id as $id | .attributes.entity as $e
                | ([$e.legalName.name?] + [$e.otherNames[]?.name] + [$e.transliteratedOtherNames[]?.name])
                | map(select(. != null and . != "")) | unique[]
                | [., "LEI \($id), GLEIF child of \($party) (LEI \($plei))"] | join("\u001f")
            ' "$out" >>"$CANDIDATES"
            page=$((page + 1))
        done
        printf '%s%s%s%s%s%s%s\n' "$lei" "$US" "$party" "$US" "$rel" "$US" "$total" >>"$COUNTS"
    done
done <"$PARTIES"
[ "$nparty" -gt 0 ] || { lib_err "party list has no LEIs: $PARTIES"; exit 2; }

ROWS="$TMP/rows"
lib_classify "$CANDIDATES" "$ROWS" GLEIF
[ -z "$ROWS_OUT" ] || cp "$ROWS" "$ROWS_OUT"

# A searched party now has an LEI: replace its '-' row so the next run reads its
# children.
nfound=0
while IFS="$US" read -r party name found; do
    case "$found" in none|failed) continue ;; esac
    nfound=$((nfound + 1))
done <"$SEARCHED"
if [ -n "$UPDATE_PARTIES" ] && [ "$nfound" -gt 0 ]; then
    today=$(date -u +%Y-%m-%d)
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in
            '-;'*)
                rest=${line#-;}
                party=${rest%%;*}
                found=""
                while IFS="$US" read -r p _ f; do
                    if [ "$p" = "$party" ]; then found=$f; fi
                done <"$SEARCHED"
                case "$found" in
                    ''|none|failed) printf '%s\n' "$line" ;;
                    *) printf '%s;%s;https://search.gleif.org/#/record/%s;%s\n' "$found" "$party" "$found" "$today" ;;
                esac
                ;;
            *) printf '%s\n' "$line" ;;
        esac
    done <"$PARTIES" >"$TMP/parties.new"
    cp "$TMP/parties.new" "$PARTIES"
fi

# ---- report ------------------------------------------------------------------
printf '## GLEIF subsidiaries\n\n'
printf 'Generated %s by `tools/889/889-gleif.sh` from GLEIF Level 2 relationship data' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
if [ -n "$FIXTURES" ]; then
    printf ' (recorded responses in `%s`).\n\n' "$FIXTURES"
else
    printf ' (%s).\n\n' "$API"
fi

printf '| Party | LEI | Direct children | Ultimate children |\n'
printf '|---|---|---|---|\n'
dtotal=""
while IFS="$US" read -r lei party rel total; do
    if [ "$rel" = "direct-children" ]; then
        dtotal=$total
    else
        printf '| %s | [%s](https://search.gleif.org/#/record/%s) | %s | %s |\n' \
            "$party" "$lei" "$lei" "$dtotal" "$total"
    fi
done <"$COUNTS"
printf '\n'

if [ -s "$SEARCHED" ]; then
    printf '| Party with no LEI on file | Legal name searched | Result |\n|---|---|---|\n'
    while IFS="$US" read -r party name found; do
        case "$found" in
            none) r="no LEI yet" ;;
            failed) r="search failed" ;;
            *)
                r="LEI [$found](https://search.gleif.org/#/record/$found) found"
                [ -z "$UPDATE_PARTIES" ] || r="$r, added to \`tools/889/889-gleif-parties.txt\`; its children are read from the next run"
                ;;
        esac
        printf '| %s | %s | %s |\n' "$party" "$name" "$r"
    done <"$SEARCHED"
    printf '\n'
fi

lib_report_summary "$ROWS"
lib_report_failures "$FAILURES"

printf 'GLEIF lists only the relationships a company reports. Children filed as reporting exceptions (non-consolidating, non-public) do not appear here.\n'

[ -s "$FAILURES" ] && exit 3
exit 0

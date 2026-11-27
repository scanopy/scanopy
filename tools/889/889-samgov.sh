#!/bin/sh
# ==============================================================================
# 889-samgov.sh: SAM.gov Section 889 candidates for the 889 vendor list
# ==============================================================================
#
# Fetches the GSA "Prohibition/Restriction" records from the SAM.gov Exclusions
# API and keeps those whose comments cite Section 889 (GSA records each covered
# entity with a comment citing "section 889(a)(1)(A) of Public Law 115-232").
# Lists every record name and alias that no pattern in 889-vendors.txt matches
# and 889-declined.txt doesn't hold, as a ready-to-paste
# `pattern;SAM.gov;date;note` row citing the record's UEI. Prints a Markdown
# report on stdout; 889-vendors-refresh.yml puts the rows in a pull request.
#
# Needs a SAM.gov API key in SAM_GOV_API_KEY (a personal key allows 10 requests
# a day; this script makes at most MAX_PAGES). The matcher (check-889.sh) stays
# offline.
#
# Dependencies: POSIX shell, curl, jq.
#
# ------------------------------------------------------------------------------
# USAGE
# ------------------------------------------------------------------------------
#   SAM_GOV_API_KEY=... 889-samgov.sh [OPTIONS]
#
# OPTIONS
#   --vendors FILE   Vendor pattern list (default: 889-vendors.txt next to this
#                    script).
#   --declined FILE  Reviewed and rejected candidate rows (default:
#                    889-declined.txt next to this script, if present).
#   --rows FILE      Also write the new rows, one per line, to FILE.
#   --fixtures DIR   Read recorded responses from DIR instead of the network
#                    (no key needed). File names: page-<n>.json, from 0.
#   -h, --help       Show this help and exit.
#
# EXIT STATUS
#   0   Report complete.
#   2   Usage error / missing dependency / no API key.
#   3   A SAM.gov fetch failed, or the records need more requests than
#       MAX_PAGES. The report still prints and names the failure.
# ==============================================================================

# Backticks in the printf strings below are Markdown, not command substitution.
# shellcheck disable=SC2016

set -eu

PROG="889-samgov.sh"
SCRIPT_DIR=$(unset CDPATH; cd -- "$(dirname -- "$0")" && pwd)
VENDORS="$SCRIPT_DIR/889-vendors.txt"
DECLINED="$SCRIPT_DIR/889-declined.txt"
ROWS_OUT=""
FIXTURES=""
API="https://api.sam.gov/entity-information/v4/exclusions"
QUERY="excludingAgencyCode=GSA&exclusionType=Prohibition%2FRestriction"
PAGE_SIZE=10   # the API's maximum
MAX_PAGES=8    # stays under a personal key's 10 requests a day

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
        --rows) need "$@"; ROWS_OUT="$2"; shift 2 ;;
        --fixtures) need "$@"; FIXTURES="$2"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) lib_err "unknown argument: $1"; exit 2 ;;
    esac
done

command -v jq >/dev/null 2>&1 || { lib_err "jq is required but not found on PATH"; exit 2; }
if [ -z "$FIXTURES" ]; then
    command -v curl >/dev/null 2>&1 || { lib_err "curl is required but not found on PATH"; exit 2; }
    [ -n "${SAM_GOV_API_KEY:-}" ] || { lib_err "SAM_GOV_API_KEY is not set"; exit 2; }
fi

US=$(printf '\037')
TMP=$(mktemp -d "${TMPDIR:-/tmp}/samgov889.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM

lib_load "$VENDORS" "$DECLINED"

# ---- fetching ----------------------------------------------------------------
FAILURES="$TMP/failures"
: >"$FAILURES"

fetch() {
    # $1 page  $2 output file. Returns non-zero on failure and records it in
    # $FAILURES. Messages never include the URL, which carries the key.
    if [ -n "$FIXTURES" ]; then
        src="$FIXTURES/page-$1.json"
        if [ ! -f "$src" ]; then
            printf 'page %s: no recorded response (%s)\n' "$1" "$src" >>"$FAILURES"
            return 1
        fi
        cp "$src" "$2"
    else
        # The key goes in through a curl config on stdin, not argv.
        if ! printf 'url = "%s?api_key=%s&size=%s&page=%s&%s"\n' \
                "$API" "$SAM_GOV_API_KEY" "$PAGE_SIZE" "$1" "$QUERY" \
                | curl -sS -f --retry 2 --max-time 120 -K - -o "$2" 2>"$TMP/curl.err"; then
            printf 'page %s: %s\n' "$1" "$(tr '\n' ' ' <"$TMP/curl.err")" >>"$FAILURES"
            return 1
        fi
    fi
    if ! jq -e '(.totalRecords | type) == "number"' "$2" >/dev/null 2>&1; then
        printf 'page %s: response has no totalRecords\n' "$1" >>"$FAILURES"
        return 1
    fi
}

# Section 889 records: name US UEI US activation date (one row per name,
# including "aka" references).
RECORDS="$TMP/records"
: >"$RECORDS"
total="?"
page=0
pages=1
while [ "$page" -lt "$pages" ]; do
    out="$TMP/resp"
    fetch "$page" "$out" || break
    if [ "$page" -eq 0 ]; then
        total=$(jq -r '.totalRecords' "$out")
        pages=$(( (total + PAGE_SIZE - 1) / PAGE_SIZE ))
        if [ "$pages" -gt "$MAX_PAGES" ]; then
            printf '%s GSA Prohibition/Restriction records need %s requests; this script stops at %s (MAX_PAGES)\n' \
                "$total" "$pages" "$MAX_PAGES" >>"$FAILURES"
            pages=$MAX_PAGES
        fi
    fi
    jq -r '
        .excludedEntity[]?
        | select(.exclusionDetails.excludingAgencyCode == "GSA")
        | select((.exclusionOtherInformation.additionalComments // "") | test("\\b889\\b"))
        | (.exclusionIdentification.ueiSAM // "no UEI") as $uei
        | (.exclusionActions.listOfActions[0].activateDate // "?") as $since
        | ([.exclusionIdentification.entityName]
           + [.exclusionOtherInformation.references.referencesList[]?
              | select(.type == "aka") | .exclusionName])
        | map(select(. != null and . != "")) | unique[]
        | [., $uei, $since] | join("\u001f")
    ' "$out" >>"$RECORDS"
    page=$((page + 1))
done

CANDIDATES="$TMP/candidates"
while IFS="$US" read -r name uei since; do
    printf '%s%sUEI %s, GSA Section 889 prohibition on SAM.gov since %s\n' "$name" "$US" "$uei" "$since"
done <"$RECORDS" >"$CANDIDATES"

ROWS="$TMP/rows"
lib_classify "$CANDIDATES" "$ROWS" SAM.gov
[ -z "$ROWS_OUT" ] || cp "$ROWS" "$ROWS_OUT"

# ---- report ------------------------------------------------------------------
printf '## SAM.gov Section 889 records\n\n'
printf 'Generated %s by `tools/889/889-samgov.sh` from the SAM.gov Exclusions API' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
if [ -n "$FIXTURES" ]; then
    printf ' (recorded responses in `%s`).\n\n' "$FIXTURES"
else
    printf ' (GSA Prohibition/Restriction records, %s in total).\n\n' "$total"
fi

if [ -s "$RECORDS" ]; then
    printf '| Name | UEI | Covered |\n|---|---|---|\n'
    sort -u "$RECORDS" | while IFS="$US" read -r name uei since; do
        if lib_covered "$name"; then c=yes; else c=no; fi
        printf '| %s | %s | %s |\n' "$name" "$uei" "$c"
    done
    printf '\n'
fi

lib_report_summary "$ROWS"
lib_report_failures "$FAILURES"

[ -s "$FAILURES" ] && exit 3
exit 0

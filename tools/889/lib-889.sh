# shellcheck shell=sh
# ==============================================================================
# lib-889.sh: shared candidate logic for 889-gleif.sh and 889-samgov.sh
# ==============================================================================
#
# Sourced, not run. The caller sets PROG (for messages), TMP (a scratch
# directory) and US (the 0x1F field separator) before calling any function.
#
# A candidate is a company name from a source (GLEIF, SAM.gov) plus a note that
# cites where it came from. lib_classify sorts candidates into covered (a
# pattern in 889-vendors.txt matches the name), declined (889-declined.txt holds
# the row a maintainer rejected) and new (written out as a ready-to-paste
# vendor row).
# ==============================================================================

lib_err() { printf '%s: %s\n' "$PROG" "$1" >&2; }

# Patterns from a vendor-format file (pattern;source;date;note), with the same
# parsing as check-889.sh: '#' lines and blank lines skipped, pattern is the
# text before the first ';'.
lib_patterns_from() {
    while IFS= read -r line || [ -n "$line" ]; do
        case "$line" in ''|'#'*) continue ;; esac
        p=${line%%;*}
        [ -n "$p" ] && printf '%s\n' "$p"
    done <"$1"
}

lib_load() {
    # $1 vendor list  $2 declined list (may be missing)
    [ -f "$1" ] || { lib_err "vendor list not found: $1"; exit 2; }
    lib_patterns_from "$1" >"$TMP/patterns"
    [ -s "$TMP/patterns" ] || { lib_err "vendor list has no usable patterns: $1"; exit 2; }
    : >"$TMP/declined"
    if [ -f "$2" ]; then
        lib_patterns_from "$2" >"$TMP/declined"
    fi
}

lib_covered() {
    # True if any vendor pattern matches $1 (case-insensitive ERE, one pattern at
    # a time, as check-889.sh matches component fields).
    while IFS= read -r p; do
        if printf '%s\n' "$1" | grep -i -E -q -- "$p" 2>/dev/null; then
            return 0
        fi
    done <"$TMP/patterns"
    return 1
}

lib_pattern() {
    # Literal ERE for a name: lowercased, ERE metacharacters escaped, and ';'
    # (the vendor-list delimiter) replaced by '.' so the row still parses.
    printf '%s\n' "$1" | tr '[:upper:]' '[:lower:]' \
        | sed 's/[][\\.*^$+?(){}|]/\\&/g; s/;/./g'
}

lib_classify() {
    # $1 candidates (name US note per line)  $2 rows out  $3 source label
    # Sets LIB_NAMES, LIB_COVERED, LIB_DECLINED, LIB_NEW. A name repeated with
    # the same note is checked once.
    today=$(date -u +%Y-%m-%d)
    LIB_NAMES=0; LIB_COVERED=0; LIB_DECLINED=0; LIB_NEW=0
    : >"$2"
    sort -u "$1" >"$TMP/classify.in"
    while IFS="$US" read -r name note; do
        LIB_NAMES=$((LIB_NAMES + 1))
        if lib_covered "$name"; then
            LIB_COVERED=$((LIB_COVERED + 1))
            continue
        fi
        pat=$(lib_pattern "$name")
        if grep -F -x -q -- "$pat" "$TMP/declined"; then
            LIB_DECLINED=$((LIB_DECLINED + 1))
            continue
        fi
        LIB_NEW=$((LIB_NEW + 1))
        printf '%s;%s;%s;%s, %s\n' "$pat" "$3" "$today" "$name" "$note" >>"$2"
    done <"$TMP/classify.in"
}

lib_report_summary() {
    # $1 rows file. Markdown: counts, then the new rows in a fence. The
    # backticks are Markdown, not command substitution.
    # shellcheck disable=SC2016
    printf '%d name(s) checked: %d covered by `tools/889/889-vendors.txt`, %d declined in `tools/889/889-declined.txt`, %d new.\n\n' \
        "$LIB_NAMES" "$LIB_COVERED" "$LIB_DECLINED" "$LIB_NEW"
    if [ -s "$1" ]; then
        printf 'New rows:\n\n```text\n'
        cat "$1"
        printf '```\n\n'
    fi
}

lib_report_failures() {
    # $1 failures file. Markdown block naming each failed request.
    if [ -s "$1" ]; then
        printf '**Fetch failed** for the requests below, so this report is incomplete.\n\n```text\n'
        cat "$1"
        printf '```\n\n'
    fi
}

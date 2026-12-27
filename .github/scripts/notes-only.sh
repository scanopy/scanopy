#!/usr/bin/env bash
# Print `true` when a pull request only adds release notes and bumps the version, which is
# what Prepare Release opens. Anything else, or a failed lookup, prints `false`, so the
# full checks run.
#
# Usage: notes-only.sh <pr number>. Needs GH_TOKEN and GH_REPO.
#        notes-only.sh - reads the pull request's files as JSON from stdin, for testing.
set -euo pipefail

files() {
    if [ "$1" = "-" ]; then
        cat
    else
        gh api --paginate "repos/$GH_REPO/pulls/$1/files?per_page=100" | jq -s 'add'
    fi
}

files "$1" | jq -r '
    def notes: test("^backend/release-notes/v[0-9]+\\.[0-9]+\\.[0-9]+\\.md$");
    def versioned: IN("backend/Cargo.toml", "backend/Cargo.lock", "ui/package.json", "ui/package-lock.json");
    # GitHub leaves the patch out of a large diff, which then counts as a code change.
    def only_version_lines:
        (.patch // "") as $patch
        | [$patch | split("\n")[] | select(test("^[+-]"))]
        | length > 0 and all(test("^[+-]\\s*(version = \"[0-9.]+\"|\"version\": \"[0-9.]+\",)$"));
    any(.[]; .filename | notes)
    and all(.[];
        (.status | IN("added", "modified"))
        and ((.filename | notes) or ((.filename | versioned) and only_version_lines)))
' || {
    echo "::warning::Looking up the release notes scope failed, so the full checks run" >&2
    echo false
}

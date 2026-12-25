#!/usr/bin/env bash
# Print `true` when an open pull request from dev to main has this commit as its head and merges
# cleanly, so its own run tests the commit. GitHub starts no run for one with a merge conflict.
#
# Usage: release-pr-covers.sh <commit>. Needs GH_TOKEN and GH_REPO.
set -euo pipefail

# GitHub works out `mergeable` after each push and reports UNKNOWN until then.
for _ in 1 2 3 4 5 6; do
    state=$(gh pr list --head dev --base main --state open \
        --json headRefOid,isCrossRepository,mergeable |
        jq -r --arg commit "$1" '[.[] | select(.isCrossRepository | not)]
            | if length == 0 then "NONE"
              elif .[0].headRefOid != $commit then "UNKNOWN"
              else .[0].mergeable end')
    [ "$state" = "UNKNOWN" ] || break
    sleep 10
done
if [ "$state" = "MERGEABLE" ]; then echo true; else echo false; fi

#!/usr/bin/env bash
# Print `true` when the checked-out merge commit changes a file in the workflow's `on.push.paths`,
# otherwise `false`. Git's glob pathspecs match like GitHub's path filters: `*` stops at a slash,
# `**` doesn't. An exclusion applies wherever it stands in the list. An error prints nothing.
#
# Usage: paths-changed.sh <workflow file>. Needs the merge commit and its first parent.
set -euo pipefail

paths=$(yq '.on.push.paths[]' "$1")
[ -n "$paths" ] || { echo "$1 has no on.push.paths" >&2; exit 1; }

pathspecs=()
while IFS= read -r path; do
    case "$path" in
        '!'*) pathspecs+=(":(exclude,glob)${path#!}") ;;
        *) pathspecs+=(":(glob)$path") ;;
    esac
done <<< "$paths"

# --no-renames lists a moved file under its old path too.
changed=$(git diff --name-only --no-renames HEAD^1 HEAD -- "${pathspecs[@]}")
if [ -n "$changed" ]; then echo true; else echo false; fi

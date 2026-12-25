#!/usr/bin/env bash
# Print a Markdown table of a release run's job times next to the previous successful release's, and
# warn (on stderr, as a GitHub annotation) about each job that grew by more than 20% and 3 minutes.
#
# Usage: release-timings.sh <run id> [run id to compare with]. Needs GH_TOKEN and GH_REPO.
set -euo pipefail

run=$1

# A re-run's times mix two attempts, so only releases that passed on the first one count.
previous=${2:-$(gh api "repos/$GH_REPO/actions/workflows/release.yml/runs?event=release&status=success&per_page=30" |
    jq -r --argjson run "$run" 'first(.workflow_runs[] | select(.id < $run and .run_attempt == 1) | .id) // empty')}
if [ -z "$previous" ]; then
    echo "No earlier release to compare job times with."
    exit 0
fi

run_jobs() {
    gh api --paginate "repos/$GH_REPO/actions/runs/$1/jobs?per_page=100" | jq -s 'map(.jobs[])'
}

# Files, not <(...), which would hide a failed API call.
files=$(mktemp -d)
trap 'rm -rf "$files"' EXIT
run_jobs "$run" > "$files/now.json"
run_jobs "$previous" > "$files/before.json"

comparison=$(jq -n --slurpfile now "$files/now.json" --slurpfile before "$files/before.json" '
    def seconds: (.completed_at | fromdateiso8601) - (.started_at | fromdateiso8601);
    def finished: map(select(.conclusion == "success" or .conclusion == "failure"));
    def total: if length == 0 then null
        else (map(.completed_at | fromdateiso8601) | max) - (map(.started_at | fromdateiso8601) | min) end;
    ($now[0] | finished) as $now | ($before[0] | finished) as $before
    | ($before | map({(.name): seconds}) | add // {}) as $old
    | [{name: "**Whole run**", now: ($now | total), before: ($before | total)}]
        + ($now | map({name, now: seconds, before: $old[.name]}) | sort_by(-.now))
    | map(. + {grew: (.now != null and .before != null and .now > .before * 1.2 and .now - .before > 180)})')

jq -r --arg repo "$GH_REPO" --arg previous "$previous" '
    def minutes: if . == null then "" else (. / 6 | round / 10 | tostring) end;
    "## Job times in minutes",
    "",
    "Compared with [the previous release](https://github.com/\($repo)/actions/runs/\($previous)).",
    "",
    "| Job | This run | Previous | Change |",
    "|---|---|---|---|",
    (.[] | "| \(.name) | \(.now | minutes) | \(if .before == null then "new" else (.before | minutes) end) | \(
        if .before == null or .now == null then "" else (.now - .before | (if . > 0 then "+" else "" end) + minutes) end
        )\(if .grew then " ⚠️" else "" end) |")' <<<"$comparison"

jq -r 'def minutes: . / 60 | round;
    .[] | select(.grew)
    | "::warning::\(.name | gsub("\\*"; "")) took \(.now | minutes) min, up from \(.before | minutes) in the previous release."' <<<"$comparison" >&2

#!/usr/bin/env bash
# Publishes a release's scanopy CLI to npm, from the binaries attached to that GitHub release.
#
#   npm/cli/publish.sh v0.20.6                          # publishes 0.20.6
#   npm/cli/publish.sh v0.20.6 --version 0.20.6-rc.1    # the same binaries as a test version
#   npm/cli/publish.sh v0.20.6 --dry-run                # packs and checks, publishes nothing
#
# Versions already on npm are skipped, so a run that stopped partway can be repeated.
set -euo pipefail

usage() {
	echo "Usage: $0 <release tag> [--version <npm version>] [--dry-run]" >&2
	exit 1
}

TAG="${1:-}"
[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+ ]] || usage
shift
VERSION="${TAG#v}"
DRY_RUN=()
while [ $# -gt 0 ]; do
	case "$1" in
		--version) VERSION="${2:?--version needs a value}"; shift 2 ;;
		--dry-run) DRY_RUN=(--dry-run); shift ;;
		*) usage ;;
	esac
done
# The npm version says which binaries it holds, so it is the release's own or a prerelease of it.
if [[ "$VERSION" != "${TAG#v}" && "$VERSION" != "${TAG#v}-"* ]]; then
	echo "Error: npm version $VERSION doesn't belong to release $TAG." >&2
	exit 1
fi

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir "$WORK/assets"

echo "Downloading the $TAG binaries"
for asset in SHA256SUMS $(node -p "require('$HERE/platforms.json').map((p) => p.asset).join(' ')"); do
	curl -fsSL --retry 3 -o "$WORK/assets/$asset" \
		"https://github.com/scanopy/scanopy/releases/download/$TAG/$asset"
done
node "$HERE/pack.mjs" "$WORK/assets" "$VERSION" "$WORK/packages"

# npm refuses a prerelease without a tag, and `npm install scanopy` must not pick one up.
DIST_TAG=latest
[[ "$VERSION" == *-* ]] && DIST_TAG=rc

# The launcher goes last, so it is never installable before the binaries it depends on.
for package in "$WORK"/packages/cli-* "$WORK/packages/scanopy"; do
	name="$(node -p "require('$package/package.json').name")"
	if [ -n "$(npm view "$name@$VERSION" version 2>/dev/null)" ]; then
		echo "$name@$VERSION is already published"
		continue
	fi
	npm publish "$package" --access public --tag "$DIST_TAG" ${DRY_RUN[@]+"${DRY_RUN[@]}"}
done

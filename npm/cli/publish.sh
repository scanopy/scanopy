#!/usr/bin/env bash
# Publishes a release's scanopy CLI to npm, from the binaries attached to that GitHub release.
#
#   npm/cli/publish.sh v0.20.6                          # publishes 0.20.6
#   npm/cli/publish.sh v0.20.6 --version 0.20.6-rc.1    # the same binaries as a test version
#   npm/cli/publish.sh v0.20.6 --dry-run                # packs and checks, publishes nothing
#
# Versions already on npm are skipped, so a run that stopped partway can be repeated. npm's `latest`
# follows the GitHub release marked latest, so promoting an older release rolls npm back too, and
# publishing any other release leaves `latest` where it is.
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
for asset in SHA256SUMS THIRD-PARTY-NOTICES.txt $(node -p "require('$HERE/platforms.json').map((p) => p.asset).join(' ')"); do
	curl -fsSL --retry 3 -o "$WORK/assets/$asset" \
		"https://github.com/scanopy/scanopy/releases/download/$TAG/$asset"
done
node "$HERE/pack.mjs" "$WORK/assets" "$VERSION" "$WORK/packages"

# npm refuses a prerelease without a tag, and `npm install scanopy` must not pick one up, nor a
# release that isn't GitHub's latest.
GITHUB_LATEST="$(curl -fsSL --retry 3 -o /dev/null -w '%{url_effective}' https://github.com/scanopy/scanopy/releases/latest)"
GITHUB_LATEST="${GITHUB_LATEST##*/}"
[[ "$GITHUB_LATEST" =~ ^v[0-9]+\.[0-9]+\.[0-9]+ ]] || { echo "Error: couldn't read which GitHub release is latest." >&2; exit 1; }
if [[ "$VERSION" == *-* ]]; then
	DIST_TAG=rc
elif [ "$TAG" = "$GITHUB_LATEST" ]; then
	DIST_TAG=latest
else
	DIST_TAG=not-latest
	echo "$TAG isn't GitHub's latest release ($GITHUB_LATEST), so npm's latest tag stays where it is."
fi

# The launcher goes last, so it is never installable before the binaries it depends on.
UNTAGGED=()
PUBLISHED=()
for package in "$WORK"/packages/cli-* "$WORK/packages/scanopy"; do
	name="$(node -p "require('$package/package.json').name")"
	if [ -n "$(npm view "$name@$VERSION" version 2>/dev/null)" ]; then
		echo "$name@$VERSION is already published"
		if [ ${#DRY_RUN[@]} -eq 0 ] && [ "$(npm view "$name" "dist-tags.$DIST_TAG")" != "$VERSION" ]; then
			npm dist-tag add "$name@$VERSION" "$DIST_TAG" || UNTAGGED+=("$name@$VERSION")
		fi
		continue
	fi
	npm publish "$package" --access public --tag "$DIST_TAG" ${DRY_RUN[@]+"${DRY_RUN[@]}"}
	PUBLISHED+=("$name@$VERSION")
done

# npm holds the first version of a new package until a maintainer approves it.
if [ ${#PUBLISHED[@]} -gt 0 ] && [ ${#DRY_RUN[@]} -eq 0 ]; then
	sleep 15
	for version in "${PUBLISHED[@]}"; do
		[ -n "$(npm view "$version" version --prefer-online 2>/dev/null)" ] ||
			echo "$version isn't live yet. If it doesn't appear in a few minutes, approve it under Staged Packages in your npm account settings."
	done
fi

if [ ${#UNTAGGED[@]} -gt 0 ]; then
	echo "Error: npm's $DIST_TAG tag still points at another version. Log in to npm and run:" >&2
	printf "  npm dist-tag add %s $DIST_TAG\n" "${UNTAGGED[@]}" >&2
	exit 1
fi

#!/bin/sh
# Installs the `scanopy` installer CLI to /usr/local/bin. Run the command your Scanopy server shows:
#   curl -fsSL https://get.scanopy.net/latest/cli.sh | sudo sh
# then `sudo scanopy daemon install ...`.
#
# --no-download-gateway: download from GitHub only, skipping get.scanopy.net. Commands from a
# Community Edition server, or a server with the download gateway off, pass it:
#   curl -fsSL https://github.com/scanopy/scanopy/releases/latest/download/cli.sh | sudo sh -s -- --no-download-gateway
set -eu

REPO="scanopy/scanopy"
GATEWAY_BASE="https://get.scanopy.net/latest"
GITHUB_BASE="https://github.com/${REPO}/releases/latest/download"
DEST="/usr/local/bin/scanopy"

USE_GATEWAY=true
for arg in "$@"; do
    case "$arg" in
        --no-download-gateway) USE_GATEWAY=false ;;
    esac
done

OS=$(uname -s | tr '[:upper:]' '[:lower:]')
case "$OS" in
    linux|darwin|freebsd) ;;
    mingw*|msys*|cygwin*)
        echo "On Windows, run this in PowerShell as Administrator instead:"
        echo "  irm https://get.scanopy.net/latest/cli.ps1 | iex"
        exit 1
        ;;
    *)
        echo "Error: no Scanopy release for $OS. Supported: Linux, macOS, FreeBSD, Windows."
        exit 1
        ;;
esac

case "$(uname -m)" in
    x86_64|amd64) ARCH="amd64" ;;
    aarch64|arm64) ARCH="arm64" ;;
    *)
        echo "Error: no Scanopy release for $(uname -m). Supported: x86_64 (amd64), aarch64 (arm64)."
        exit 1
        ;;
esac

ASSET="scanopy-${OS}-${ARCH}"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

# Fetch the CLI and the release's checksums from one source, so both come from the same release.
fetch() {
    base="$1"
    curl -fsSL --connect-timeout 10 "${base}/SHA256SUMS" -o "$TMP/SHA256SUMS" &&
        curl -fsSL --connect-timeout 10 "${base}/${ASSET}" -o "$TMP/${ASSET}"
}

if [ "$USE_GATEWAY" = true ] && fetch "$GATEWAY_BASE"; then
    :
else
    if [ "$USE_GATEWAY" = true ]; then
        echo "get.scanopy.net unreachable, downloading from GitHub instead"
    fi
    if ! fetch "$GITHUB_BASE"; then
        echo "Error: couldn't download ${ASSET} from GitHub."
        echo "Check this host's internet access and proxy, then run the command again."
        echo "Help: https://scanopy.net/docs/troubleshooting/daemon-setup/#docker-pull-or-download-fails"
        exit 1
    fi
fi

EXPECTED=$(awk -v asset="$ASSET" '{ name = $2; sub(/^\*/, "", name); if (name == asset) print $1 }' "$TMP/SHA256SUMS")
if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL=$(sha256sum "$TMP/${ASSET}" | awk '{ print $1 }')
elif command -v shasum >/dev/null 2>&1; then
    ACTUAL=$(shasum -a 256 "$TMP/${ASSET}" | awk '{ print $1 }')
else
    ACTUAL=$(sha256 -q "$TMP/${ASSET}")
fi
if [ -z "$EXPECTED" ] || [ "$EXPECTED" != "$ACTUAL" ]; then
    echo "Error: ${ASSET} doesn't match the release's checksum. Something on the network altered it."
    echo "Run the command again. If it keeps failing, download from GitHub with --no-download-gateway."
    exit 1
fi

mkdir -p "$(dirname "$DEST")"
chmod +x "$TMP/${ASSET}"
mv -f "$TMP/${ASSET}" "$DEST"
echo "Installed scanopy to ${DEST}."

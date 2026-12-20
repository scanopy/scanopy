#!/usr/bin/env bash
# `make daemon`: the daemon installed as a service on this Mac, and builds of it from this
# checkout. DO=<action> answers what to do; `stall` also takes PHASE=<phase>.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=ask.sh
. "$ROOT/tools/dev/ask.sh"

# Where `scanopy-daemon install` puts things on macOS (see daemon/install/macos.rs).
LABEL=com.scanopy.daemon
PLIST=/Library/LaunchDaemons/$LABEL.plist
BIN=/usr/local/bin/scanopy-daemon
CONFIG_DIR="/Library/Application Support/Scanopy/daemon/scanopy-daemon"
LOG=/var/log/scanopy/scanopy-daemon.log
BUILT="$ROOT/backend/target/debug/daemon"
STALL_PHASES=(self_report localhost_integrations network mdns icmp_sweep arp_sweep deep_scan)

usage="Usage: make daemon DO=<dev|rebuild|build|logs|restart|stop|start|config|uninstall|purge|stall|stall-clear|fix-perms|remove-old-config>"
action=$(choose "${DO:-}" "What should happen to this Mac's daemon?" "$usage" \
	$'dev\tStop the service, run your build in the foreground with logs, restore it on Ctrl-C' \
	$'rebuild\tBuild, install into the service, restart it and follow the log' \
	$'build\tBuild the daemon binary only' \
	$'logs\tShow the last 40 lines of the log' \
	$'restart\tRestart the service' \
	$'stop\tStop the service' \
	$'start\tStart the service' \
	$'config\tOpen config.json in VS Code' \
	$'uninstall\tUninstall the service and its config' \
	$'purge\tUninstall, also removing the binary' \
	$'stall\tMake the next scan hang at a phase, to test the watchdog' \
	$'stall-clear\tRemove a stall no scan has reached yet' \
	$'fix-perms\tHand backend/target back to you after a sudo cargo run' \
	$'remove-old-config\tRemove the pre-install config folder in your Library')

phase=
if [ "$action" = stall ]; then
	phase=$(choose "${PHASE:-}" "Stall at which phase?" "Usage: make daemon DO=stall PHASE=<phase>" \
		"${STALL_PHASES[@]}")
fi

# As you, never as root: `sudo cargo` leaves root-owned files through backend/target, and every
# later build then fails with "Permission denied" on a fingerprint file. The actions below elevate
# only to move or run the finished binary.
build() {
	(cd "$ROOT/backend" && ${SCANOPY_BUILD_WRAPPER:-} cargo build --bin daemon)
}

case "$action" in
dev)
	# The installed daemon's own config dir keeps its identity and API key, so the server sees one
	# daemon rather than two fighting over one registration. Root, for the raw sockets ARP needs.
	build
	echo "Stopping the service so it doesn't race the foreground daemon..."
	sudo launchctl bootout "system/$LABEL" 2>/dev/null || true
	trap 'echo; echo "Restoring the service..."; sudo launchctl bootstrap system "$PLIST" 2>/dev/null || true' EXIT INT TERM
	sudo "$BUILT" --config-dir "$CONFIG_DIR" --log-level debug
	;;
rebuild)
	build
	sudo cp "$BUILT" "$BIN"
	sudo launchctl kickstart -k "system/$LABEL"
	echo "The service restarted on the new binary. Following the log, Ctrl-C to stop:"
	sleep 1
	sudo tail -f "$LOG"
	;;
build) build ;;
logs) sudo tail -n 40 "$LOG" ;;
restart) sudo launchctl kickstart -k "system/$LABEL" ;;
# bootout unloads the service, so launchd doesn't restart it until `start` loads it again.
stop) sudo launchctl bootout "system/$LABEL" ;;
start) sudo launchctl bootstrap system "$PLIST" ;;
config) open -a "Visual Studio Code" "$CONFIG_DIR/config.json" ;;
uninstall) sudo "$BIN" uninstall ;;
purge) sudo "$BIN" uninstall --purge ;;
stall)
	# A debug daemon's next scan spins forever when it reaches the phase, so the watchdog restarts
	# it. The daemon deletes the file when it stalls, so the restarted daemon scans normally.
	# Release builds ignore it.
	echo "$phase" | sudo tee "$CONFIG_DIR/debug-stall-phase" >/dev/null
	echo "Stall armed at $phase. When the next scan starts, the daemon log shows \"Debug stall armed\"."
	;;
stall-clear) sudo rm -f "$CONFIG_DIR/debug-stall-phase" ;;
fix-perms)
	echo "Reclaiming root-owned build artifacts under backend/target..."
	sudo chown -R "$(id -un)":"$(id -gn)" "$ROOT/backend/target"
	echo "Done. make daemon DO=build works again."
	;;
remove-old-config) rm -rf "$HOME/Library/Application Support/com.scanopy.daemon" ;;
esac

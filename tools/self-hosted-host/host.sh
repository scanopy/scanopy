#!/usr/bin/env bash
# A stand-in customer machine for running the server setup wizard end to end against the dev
# Cloud on this Mac. One container plays the machine the self-hosted server installs on:
#   compose  Docker-in-Docker, for the Docker Compose command
#   binary   Debian 12 with systemd, for the Linux binary command
# The dev Cloud keeps port 60072 on the Mac. The self-hosted server's UI is at
# http://localhost:60082. Run `make dev-server-selfhosted` so the commands the wizard builds tell
# the server to check in with the dev Cloud.
set -euo pipefail

NAME=scanopy-selfhosted-host
UI_PORT=60082

usage() {
	cat <<EOF
Usage: $0 <command>
  up compose|binary   Start the stand-in machine (replaces a running one)
  shell               Open a shell on it, to paste the wizard's command into
  copy <dir>          Copy an air-gapped download folder (scanopy/) into /root on it
  offline             Cut its internet access, keeping the UI reachable from the Mac
  load [what...]      Build from this checkout and load into it: the scanopy CLI always, plus
                      any of daemon, server-binary, server-image (asks when none are given).
                      Pasted install commands then use these builds in place of the release.
  down                Remove it and everything installed on it
  cloud-url           The dev Cloud's address, which this Mac and the stand-in both reach
EOF
	exit 1
}

# The Mac's LAN address, which its browser and the stand-in both reach, so a command the dev Cloud
# builds works pasted into either. Off a network, what host.docker.internal resolves to inside a
# container, which only containers reach.
cloud_url() {
	local ip
	ip=$(ipconfig getifaddr en0 2>/dev/null || ipconfig getifaddr en1 2>/dev/null || true)
	[ -n "$ip" ] || ip=$(docker run --rm alpine:3 getent hosts host.docker.internal | awk '{print $1}')
	echo "http://${ip}:60072"
}

running() {
	docker ps --format '{{.Names}}' | grep -qx "$NAME"
}

up() {
	docker rm -f "$NAME" >/dev/null 2>&1 || true
	case "${1:-}" in
	compose)
		docker run -d --name "$NAME" --privileged --hostname scanopy-host \
			-p "$UI_PORT:60072" docker:27-dind >/dev/null
		until docker exec "$NAME" docker info >/dev/null 2>&1; do sleep 1; done
		# The wizard's commands use bash, curl, sed and sudo.
		docker exec "$NAME" apk add --no-cache bash curl iptables sudo >/dev/null
		;;
	binary)
		docker run -d --name "$NAME" --privileged --cgroupns=host --hostname scanopy-host \
			-v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run --tmpfs /run/lock --tmpfs /tmp \
			-p "$UI_PORT:60072" geerlingguy/docker-debian12-ansible:latest >/dev/null
		until docker exec "$NAME" systemctl is-system-running 2>/dev/null | grep -qE 'running|degraded'; do sleep 1; done
		# The command expects curl, iptables and sudo, which this image leaves out.
		docker exec "$NAME" bash -c 'apt-get update -qq && apt-get install -y -qq curl ca-certificates iptables sudo >/dev/null'
		# The image stops installed packages from starting services, which a real server doesn't.
		docker exec "$NAME" rm -f /usr/sbin/policy-rc.d
		;;
	*) usage ;;
	esac
	install_curl_wrapper
	local arch
	arch=$(docker exec "$NAME" uname -m)
	echo "Stand-in machine is up ($1, $arch)."
	echo "  Paste the wizard's command into: make selfhosted-host-shell"
	echo "  Its UI, once installed:          http://localhost:$UI_PORT"
	[ "$arch" = aarch64 ] && echo "  Air-gapped: pick ARM64 (and Debian 12 for the binary) in the wizard."
	true
}

shell() {
	running || { echo "No stand-in machine is running. Start one with: make selfhosted-host-compose"; exit 1; }
	# A login shell, so the release folder `load` sets applies.
	docker exec -it -w /root "$NAME" bash -l
}

copy() {
	local dir="${1:-}"
	# zsh leaves a ~ after `DIR=` unexpanded, so expand it here.
	dir="${dir/#\~/$HOME}"
	[ -d "$dir" ] || { echo "Pass the scanopy folder the download command created."; exit 1; }
	running || { echo "No stand-in machine is running. Start one with: make selfhosted-host-compose (or selfhosted-host-binary)"; exit 1; }
	docker cp "$dir" "$NAME:/root/"
	echo "Copied to /root/$(basename "$dir") on the stand-in machine."
}

# Where `load` puts local builds on the stand-in, under their release asset names.
LOCAL_DIR=/opt/scanopy-local

# Release downloads come from the local builds when there are some. Every install command fetches
# through curl from get.scanopy.net/latest or GitHub's latest release. This wrapper sits ahead of
# the real curl on PATH and on sudo's secure_path, and serves a file `load` placed in place of its
# URL. Anything not built locally downloads as usual.
install_curl_wrapper() {
	docker exec -i "$NAME" sh -c 'cat > /usr/local/sbin/curl && chmod +x /usr/local/sbin/curl' <<WRAPPER
#!/bin/sh
n=\$#
i=0
while [ "\$i" -lt "\$n" ]; do
	arg=\$1
	shift
	name=
	case "\$arg" in
	https://get.scanopy.net/latest/*) name=\${arg#https://get.scanopy.net/latest/} ;;
	https://github.com/scanopy/scanopy/releases/latest/download/*) name=\${arg#https://github.com/scanopy/scanopy/releases/latest/download/} ;;
	esac
	if [ -n "\$name" ] && [ -f "$LOCAL_DIR/\$name" ]; then
		arg="file://$LOCAL_DIR/\$name"
	fi
	set -- "\$@" "\$arg"
	i=\$((i + 1))
done
exec /usr/bin/curl "\$@"
WRAPPER
}

# Builds from this checkout and loads them into the stand-in: the scanopy CLI always, and whichever
# of the daemon, the server binary and the server image are picked. The Linux binaries build in one
# cargo run in a container, as static musl builds for this Mac's architecture, which is the
# stand-in's too. Its target directory is a Docker volume, so the build neither clobbers
# backend/target nor starts cold each time. It uses the dev profile: the release profile's LTO and
# single codegen unit run Docker's VM out of memory.
load() {
	running || { echo "No stand-in machine is running. Start one with: make selfhosted-host-compose (or selfhosted-host-binary)"; exit 1; }
	local picks=("$@")
	if [ ${#picks[@]} -eq 0 ]; then
		echo "Build and load into the stand-in (the CLI is always built):"
		echo "  1) daemon   2) server-binary   3) server-image"
		read -r -p "Pick any, separated by spaces (Enter for none): " -a picks || true
	fi
	local daemon=false server_binary=false server_image=false pick
	for pick in ${picks[@]+"${picks[@]}"}; do
		case "$pick" in
		1 | daemon) daemon=true ;;
		2 | server-binary) server_binary=true ;;
		3 | server-image) server_image=true ;;
		cli) ;;
		*) echo "Unknown pick: $pick (daemon, server-binary or server-image)"; exit 1 ;;
		esac
	done

	local root stage arch wrap=${SCANOPY_BUILD_WRAPPER:-}
	root="$(cd "$(dirname "$0")/../.." && pwd)"
	arch=$(docker exec "$NAME" uname -m | sed 's/x86_64/amd64/;s/aarch64/arm64/')

	# The server binary embeds the UI, which builds on the Mac.
	if $server_binary; then
		(cd "$root/ui" && $wrap npm run build)
	fi

	local bins="--bin scanopy" features=""
	if $daemon; then bins="$bins --bin daemon"; fi
	if $server_binary; then
		bins="$bins --bin server"
		features="--features embed-ui"
	fi
	stage=$(mktemp -d)
	$wrap docker run --rm -v "$root":/src -w /src/backend -v "$stage":/out \
		-v scanopy-cli-target:/src/backend/target -v scanopy-cli-cargo:/usr/local/cargo/registry \
		rust:alpine sh -c "apk add --no-cache musl-dev build-base perl >/dev/null &&
			cargo build $bins $features &&
			cp target/debug/scanopy /out/scanopy-linux-$arch &&
			{ ! $daemon || cp target/debug/daemon /out/scanopy-daemon-linux-$arch; } &&
			{ ! $server_binary || cp target/debug/server /out/scanopy-server-linux-$arch; }"
	cp "$root/cli.sh" "$stage/cli.sh"

	# A stand-in started before the wrapper existed gets it here.
	install_curl_wrapper
	# A fresh folder each time, so a build not picked now downloads from the release again.
	docker exec "$NAME" sh -c "rm -rf $LOCAL_DIR /etc/profile.d/scanopy-local.sh /etc/sudoers.d/scanopy-local && mkdir -p $LOCAL_DIR"
	docker cp "$stage/." "$NAME:$LOCAL_DIR/"
	rm -rf "$stage"
	docker exec "$NAME" sh -c "cd $LOCAL_DIR && sha256sum * > /tmp/SHA256SUMS && mv /tmp/SHA256SUMS SHA256SUMS"

	# `scanopy daemon install` downloads through its own client, not curl, so it is pointed at the
	# folder directly, under the command's sudo too.
	if $daemon; then
		docker exec "$NAME" sh -c "
			echo 'export SCANOPY_RELEASE_DIR=$LOCAL_DIR' > /etc/profile.d/scanopy-local.sh
			echo 'Defaults env_keep += \"SCANOPY_RELEASE_DIR\"' > /etc/sudoers.d/scanopy-local
			chmod 440 /etc/sudoers.d/scanopy-local"
	fi

	# The compose file names docker.scanopy.net/scanopy/scanopy/server:latest and the install runs
	# `up` without pulling, so the image loaded here is the one that starts.
	if $server_image; then
		local image=docker.scanopy.net/scanopy/scanopy/server:latest
		$wrap docker build -f "$root/backend/Dockerfile" -t "$image" "$root"
		docker save "$image" | docker exec -i "$NAME" docker load
	fi

	local loaded="CLI"
	if $daemon; then loaded="$loaded, daemon"; fi
	if $server_binary; then loaded="$loaded, server binary"; fi
	if $server_image; then loaded="$loaded, server image"; fi
	echo "Loaded into the stand-in: $loaded."
	echo "Paste the wizard's command, unchanged, into: make selfhosted-host-shell"
}

# New outbound connections are dropped for the machine and for any container it runs. Replies to
# the Mac's requests to the UI port still leave, since those connections are already established.
offline() {
	running || { echo "No stand-in machine is running. Start one with: make selfhosted-host-compose (or selfhosted-host-binary)"; exit 1; }
	docker exec "$NAME" sh -c '
		iptables -A OUTPUT -o eth0 -m conntrack --ctstate NEW -j DROP
		iptables -N DOCKER-USER 2>/dev/null || true
		iptables -I DOCKER-USER -o eth0 -m conntrack --ctstate NEW -j DROP
	'
	if docker exec "$NAME" curl -s -m 5 -o /dev/null https://get.scanopy.net; then
		echo "Still online: the block didn't take."
		exit 1
	fi
	echo "The stand-in machine is offline. Its UI stays at http://localhost:$UI_PORT."
}

case "${1:-}" in
up) up "${2:-}" ;;
shell) shell ;;
copy) copy "${2:-}" ;;
offline) offline ;;
load) shift; load "$@" ;;
down) docker rm -f "$NAME" >/dev/null 2>&1 && echo "Removed." || echo "Nothing to remove." ;;
cloud-url) cloud_url ;;
*) usage ;;
esac

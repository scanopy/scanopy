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
  cli                 Build the scanopy installer CLI from this checkout and put it on the PATH
  server-image        Build the server image from this checkout and load it into the compose
                      machine, in place of the released one its compose file names
  down                Remove it and everything installed on it
  cloud-url           The address the stand-in reaches the dev Cloud at
EOF
	exit 1
}

# What host.docker.internal resolves to inside a container: the Mac, as containers see it.
cloud_url() {
	local ip
	ip=$(docker run --rm alpine:3 getent hosts host.docker.internal | awk '{print $1}')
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
		# The wizard's commands use bash, curl and sed.
		docker exec "$NAME" apk add --no-cache bash curl iptables >/dev/null
		;;
	binary)
		docker run -d --name "$NAME" --privileged --cgroupns=host --hostname scanopy-host \
			-v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run --tmpfs /run/lock --tmpfs /tmp \
			-p "$UI_PORT:60072" geerlingguy/docker-debian12-ansible:latest >/dev/null
		until docker exec "$NAME" systemctl is-system-running 2>/dev/null | grep -qE 'running|degraded'; do sleep 1; done
		# The command expects curl and iptables, which this image leaves out.
		docker exec "$NAME" bash -c 'apt-get update -qq && apt-get install -y -qq curl ca-certificates iptables >/dev/null'
		# The image stops installed packages from starting services, which a real server doesn't.
		docker exec "$NAME" rm -f /usr/sbin/policy-rc.d
		;;
	*) usage ;;
	esac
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
	docker exec -it -w /root "$NAME" bash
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

# A static musl build runs on both machines (Alpine and Debian). The container builds for this
# Mac's architecture, which is the stand-in's too. Its target directory is a Docker volume, so the
# Linux build neither clobbers backend/target nor starts cold each time. It uses the dev profile:
# the release profile's LTO and single codegen unit run Docker's VM out of memory.
cli() {
	running || { echo "No stand-in machine is running. Start one with: make selfhosted-host-compose (or selfhosted-host-binary)"; exit 1; }
	local root
	root="$(cd "$(dirname "$0")/../.." && pwd)"
	docker run --rm -v "$root/backend":/src -w /src \
		-v scanopy-cli-target:/src/target -v scanopy-cli-cargo:/usr/local/cargo/registry \
		rust:alpine sh -c 'apk add --no-cache musl-dev build-base perl >/dev/null &&
			cargo build --bin scanopy && cp target/debug/scanopy /src/.scanopy-cli'
	docker cp "$root/backend/.scanopy-cli" "$NAME:/usr/local/bin/scanopy"
	rm -f "$root/backend/.scanopy-cli"
	echo "Installed scanopy on the stand-in machine. Run the wizard's command from its second line."
}

# The compose file names docker.scanopy.net/scanopy/scanopy/server:latest and the install runs
# `up` without pulling, so the image loaded here is the one that starts.
server_image() {
	running || { echo "No stand-in machine is running. Start one with: make selfhosted-host-compose (or selfhosted-host-binary)"; exit 1; }
	local root image=docker.scanopy.net/scanopy/scanopy/server:latest
	root="$(cd "$(dirname "$0")/../.." && pwd)"
	docker build -f "$root/backend/Dockerfile" -t "$image" "$root"
	docker save "$image" | docker exec -i "$NAME" docker load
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
cli) cli ;;
server-image) server_image ;;
down) docker rm -f "$NAME" >/dev/null 2>&1 && echo "Removed." || echo "Nothing to remove." ;;
cloud-url) cloud_url ;;
*) usage ;;
esac

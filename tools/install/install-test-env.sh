#!/usr/bin/env bash
# A stand-in customer machine for running the server and daemon install commands end to end
# against the dev server on this Mac, with builds from this checkout. The machine is one of:
#   linux    a Debian 12 container with systemd, and Docker Engine and Compose when picked
#   windows  the Windows VM in VMware Fusion, for the Windows commands
# `start` asks which, and whether the Linux machine has Docker, builds what you pick, starts the dev server when it isn't running, and opens
# a shell on the machine to paste the wizard's command into, unchanged. The dev server keeps port
# 60072 on the Mac. A self-hosted server's UI on a container is at http://localhost:60082, and a
# Server Poll daemon on it at http://localhost:60083 (`daemon-url` prints the URL for each machine).
set -euo pipefail

NAME=scanopy-install-test
UI_PORT=60082
# The stand-in's daemon port 60073, published so the dev server on this Mac can poll a Server Poll
# daemon on it.
DAEMON_PORT=60083
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=../dev/ask.sh
. "$ROOT/tools/dev/ask.sh"

# The dev server `start` runs in the background: its process group and its log.
DEV_SERVER_PID="${TMPDIR:-/tmp}/scanopy-dev-server.pid"
DEV_SERVER_LOG="${TMPDIR:-/tmp}/scanopy-dev-server.log"

# The Linux machine's release: debian12 or ubuntu2404.
DISTRO="${DISTRO:-debian12}"

usage() {
	cat <<EOF
Usage: $0 <command>
  start               Ask which machine and builds, then set everything up and open its shell
  up [docker]         Start the Linux stand-in machine, with Docker when given (replaces a
                      running one). DISTRO=ubuntu2404 starts Ubuntu 24.04 in place of Debian 12
  docker              Add Docker to the running machine, keeping what is installed on it
  shell               Open a shell on it, to paste the wizard's command into
  copy <dir>          Copy an air-gapped download folder (scanopy/) into /root on it
  offline             Cut its internet access, keeping the UI reachable from the Mac
  load [what...]      Build from this checkout and load into it: the scanopy CLI always, plus
                      any of daemon, server-binary, server-image (asks when none are given;
                      server-image needs Docker on the machine).
                      Pasted install commands then use these builds in place of the release.
  windows-shell       Open PowerShell on the Windows VM
  down                Remove the container and everything installed on it, and stop the dev
                      server `start` ran
  dev-server-url      The dev server's address, which this Mac and the stand-ins all reach
  daemon-url [windows]  The Daemon URL to enter for a Server Poll daemon on the stand-in, or on
                      the Windows VM
EOF
	exit 1
}

# The Mac's LAN address, which its browser and the stand-in both reach, so a command the dev server
# builds works pasted into either. Off a network, what host.docker.internal resolves to inside a
# container, which only containers reach. SCANOPY_DEV_SERVER_IP overrides it, such as with the VM network's
# address of this Mac, which containers and the VM both reach.
dev_server_url() {
	local ip=${SCANOPY_DEV_SERVER_IP:-}
	[ -n "$ip" ] || ip=$(ipconfig getifaddr en0 2>/dev/null || ipconfig getifaddr en1 2>/dev/null || true)
	# IPv4 only: an IPv6 address would need brackets in the URL.
	[ -n "$ip" ] || ip=$(docker run --rm alpine:3 getent ahostsv4 host.docker.internal | awk 'NR == 1 {print $1}')
	echo "http://${ip}:60072"
}

# The Daemon URL to enter in the Create Daemon wizard for a Server Poll daemon, for each server that
# polls it. `windows` gives the Windows VM's, which the Mac reaches at its own address.
daemon_url() {
	if [ "${1:-}" = windows ]; then
		[ -n "$WIN_HOST" ] || win_find
		echo "Server Poll Daemon URL for the dev server: http://$WIN_HOST:60073"
		echo "The VM's firewall blocks the port until you allow it, in an administrator PowerShell:"
		echo "  New-NetFirewallRule -DisplayName \"Scanopy daemon\" -Direction Inbound -Protocol TCP -LocalPort 60073 -Action Allow"
		return
	fi
	echo "Server Poll Daemon URL for the dev server: http://localhost:$DAEMON_PORT"
	echo "For a self-hosted server on the stand-in itself: http://127.0.0.1:60073"
	if running && ! docker port "$NAME" 60073 >/dev/null 2>&1; then
		echo "This stand-in predates the daemon port. Run make install-test FRESH=1 to publish it."
	fi
}

running() {
	docker ps --format '{{.Names}}' | grep -qx "$NAME"
}

# Named volumes for Docker's storage on the machine. The container's own root is overlayfs, which
# can't hold Docker's overlay layers, so Docker gets real filesystems from the start.
DOCKER_VOLUMES=(-v scanopy-install-test-docker:/var/lib/docker -v scanopy-install-test-containerd:/var/lib/containerd)

# Whether the running machine was created with Docker's storage volumes.
has_docker_storage() {
	docker inspect -f '{{range .Mounts}}{{.Destination}} {{end}}' "$NAME" 2>/dev/null | grep -q /var/lib/docker
}

# Starts the machine container from `image`, with Docker's storage volumes when `docker` is true,
# and waits for systemd.
run_machine() {
	local image=$1 docker=$2 volumes=()
	if $docker; then volumes=("${DOCKER_VOLUMES[@]}"); fi
	docker run -d --name "$NAME" --label scanopy.machine=linux --privileged --cgroupns=host --hostname scanopy-host \
		-v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run --tmpfs /run/lock --tmpfs /tmp \
		${volumes[@]+"${volumes[@]}"} -p "$UI_PORT:60072" -p "$DAEMON_PORT:60073" "$image" >/dev/null
	until docker exec "$NAME" systemctl is-system-running 2>/dev/null | grep -qE 'running|degraded'; do sleep 1; done
}

# Docker Engine and Compose from Docker's apt repository, started by systemd.
install_docker() {
	echo "Installing Docker Engine and Compose on the machine."
	docker exec "$NAME" bash -c '
		set -e
		install -m 0755 -d /etc/apt/keyrings
		. /etc/os-release
		curl -fsSL "https://download.docker.com/linux/$ID/gpg" -o /etc/apt/keyrings/docker.asc
		chmod a+r /etc/apt/keyrings/docker.asc
		echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/$ID $VERSION_CODENAME stable" >/etc/apt/sources.list.d/docker.list
		apt-get update -qq
		apt-get install -y -qq docker-ce docker-ce-cli containerd.io docker-compose-plugin >/dev/null
		systemctl enable --now docker >/dev/null 2>&1
		until docker info >/dev/null 2>&1; do sleep 1; done'
}

# Starts a fresh machine: $DISTRO with systemd, and with Docker when `docker` is true. Replaces a
# running one, and with it Docker's storage.
up() {
	local docker=${1:-false}
	docker rm -f "$NAME" >/dev/null 2>&1 || true
	docker volume rm scanopy-install-test-docker scanopy-install-test-containerd >/dev/null 2>&1 || true
	local holder
	local port
	for port in "$UI_PORT" "$DAEMON_PORT"; do
		holder=$(docker ps --filter "publish=$port" --format '{{.Names}}' | head -1)
		if [ -n "$holder" ]; then
			echo "Container $holder holds port $port, which the test machine needs."
			echo "Remove it, with everything installed on it, to go on: docker rm -f $holder"
			exit 1
		fi
	done
	run_machine "geerlingguy/docker-$DISTRO-ansible:latest" "$docker"
	# The command expects curl, iptables and sudo, which this image leaves out.
	docker exec "$NAME" bash -c 'apt-get update -qq && apt-get install -y -qq curl ca-certificates iptables sudo netcat-openbsd >/dev/null'
	# The image stops installed packages from starting services, which a real server doesn't.
	docker exec "$NAME" rm -f /usr/sbin/policy-rc.d
	if $docker; then install_docker; fi
	install_curl_wrapper
	local arch
	arch=$(docker exec "$NAME" uname -m)
	local parts
	parts="$(docker exec "$NAME" sh -c '. /etc/os-release; echo "$PRETTY_NAME"'), systemd"
	if $docker; then parts="$parts, Docker"; fi
	echo "Stand-in machine is up ($parts, $arch)."
	echo "  Paste the wizard's command into: make install-test-shell"
	echo "  Its UI, once installed:          http://localhost:$UI_PORT"
}

# Adds Docker to the running machine, keeping what is installed on it. A machine created without
# Docker's storage volumes is saved as an image and started again from it with them, since a
# running container takes no new mounts. Its services start again with it.
add_docker() {
	running || { echo "No stand-in machine is running. Start one with: make install-test"; exit 1; }
	if docker exec "$NAME" docker info >/dev/null 2>&1; then
		echo "The machine already runs Docker."
		return
	fi
	if ! has_docker_storage; then
		echo "Restarting the machine with Docker's storage volumes. What's installed on it stays."
		local image=scanopy-install-test:with-installs
		docker commit "$NAME" "$image" >/dev/null
		docker rm -f "$NAME" >/dev/null
		run_machine "$image" true
		docker image rm "$image" >/dev/null 2>&1 || true
	fi
	install_docker
	echo "Docker runs on the stand-in machine."
}

shell() {
	running || { echo "No stand-in machine is running. Start one with: make install-test"; exit 1; }
	# A login shell, so the release folder `load` sets applies.
	docker exec -it -w /root "$NAME" bash -l
}

copy() {
	local dir="${1:-}"
	# zsh leaves a ~ after `DIR=` unexpanded, so expand it here.
	dir="${dir/#\~/$HOME}"
	[ -d "$dir" ] || { echo "Pass the scanopy folder the download command created."; exit 1; }
	running || { echo "No stand-in machine is running. Start one with: make install-test"; exit 1; }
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

# Builds the UI the server embeds, unless no file it builds from is newer than the last build. A
# rebuild rewrites every file in ui/build, which makes cargo recompile the server crate.
build_ui() {
	if [ -f "$ROOT/ui/build/index.html" ] && [ -z "$(find "$ROOT/ui" "$ROOT/messages" "$ROOT/backend/THIRD-PARTY-NOTICES.txt" \
		\( -name node_modules -o -name build -o -name .svelte-kit -o -name paraglide -o -name tests -o -name tests-support \) -prune \
		-o -type f -newer "$ROOT/ui/build/index.html" -print -quit)" ]; then
		echo "The UI build is current."
		return
	fi
	(cd "$ROOT/ui" && ${SCANOPY_BUILD_WRAPPER:-} npm run build)
}

# Builds from this checkout and loads them into the stand-in: the scanopy CLI always, and whichever
# of the daemon, the server binary and the server image are picked. The Linux binaries build on this
# Mac in one `cargo zigbuild` run under the build wrapper, as static musl builds for the stand-in's
# architecture. A compile inside Docker needs a VM larger than this Mac can spare. The build has
# its own target directory, backend/target/install-test, so it neither clobbers the dev server's
# backend/target/debug nor starts cold each time. It uses the dev profile: the release profile's
# LTO and single codegen unit take several times the memory.
load() {
	running || { echo "No stand-in machine is running. Start one with: make install-test"; exit 1; }
	local picks=("$@")
	if [ ${#picks[@]} -eq 0 ]; then
		local picked
		picked=$(choose_many "" \
			"Build and load into the test machine (the CLI is always built):" \
			"Usage: make install-test-load WHAT=\"<daemon server-binary server-image>\"" \
			daemon server-binary server-image)
		while IFS= read -r pick; do if [ -n "$pick" ]; then picks+=("$pick"); fi; done <<<"$picked"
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

	local root=$ROOT stage arch machine target wrap=${SCANOPY_BUILD_WRAPPER:-}
	machine=$(docker exec "$NAME" uname -m)
	arch=$(echo "$machine" | sed 's/x86_64/amd64/;s/aarch64/arm64/')
	target=$machine-unknown-linux-musl
	command -v cargo-zigbuild >/dev/null || { echo "The build needs cargo-zigbuild and zig: cargo install cargo-zigbuild && brew install zig"; exit 1; }
	rustup target list --installed | grep -qx "$target" || rustup target add "$target"

	# The server binary embeds the UI, and the server image serves it. Both build on the Mac.
	local server=false
	if $server_binary || $server_image; then server=true; fi
	if $server; then
		build_ui
	fi

	local bins="--bin scanopy" features="" out="$root/backend/target/install-test/$target/debug"
	if $daemon; then bins="$bins --bin daemon"; fi
	if $server; then
		bins="$bins --bin server"
		features="--features embed-ui"
	fi
	# shellcheck disable=SC2086 # bins and features are word lists
	(cd "$root/backend" && CARGO_TARGET_DIR="$root/backend/target/install-test" \
		$wrap cargo zigbuild --target "$target" $bins $features)
	stage=$(mktemp -d)
	cp "$out/scanopy" "$stage/scanopy-linux-$arch"
	if $daemon; then cp "$out/daemon" "$stage/scanopy-daemon-linux-$arch"; fi
	if $server_binary; then cp "$out/server" "$stage/scanopy-server-linux-$arch"; fi
	cp "$root/cli.sh" "$stage/cli.sh"

	# The Compose images file a release attaches: every image the compose file names, under its
	# names, as the release job saves it. The server image is this checkout's when server-image is
	# picked, else the latest release's; the daemon is the latest release's.
	local image=docker.scanopy.net/scanopy/scanopy/server:latest
	local daemon_image=docker.scanopy.net/scanopy/scanopy/daemon:latest
	if $server_image; then
		# backend/Dockerfile's runtime stage, with the two stages that compile inside Docker replaced
		# by the Mac's builds: the server at the path the runtime stage copies from rust-builder, and
		# the UI at the path it copies from ui-builder. The dev build sits at the release path.
		local ctx
		ctx=$(mktemp -d)
		mkdir -p "$ctx/rust/app/target/release" "$ctx/ui/app/ui"
		cp "$out/server" "$ctx/rust/app/target/release/server"
		cp -R "$root/ui/build" "$ctx/ui/app/ui/build"
		docker build -f "$root/backend/Dockerfile" --target runtime \
			--build-context rust-builder="$ctx/rust" --build-context ui-builder="$ctx/ui" \
			-t "$image" "$root"
		rm -rf "$ctx"
	else
		docker pull --platform "linux/$arch" ghcr.io/scanopy/scanopy/server:latest
		docker tag ghcr.io/scanopy/scanopy/server:latest "$image"
	fi
	docker pull --platform "linux/$arch" ghcr.io/scanopy/scanopy/daemon:latest
	docker tag ghcr.io/scanopy/scanopy/daemon:latest "$daemon_image"
	docker pull --platform "linux/$arch" postgres:17-alpine
	docker save -o "$stage/scanopy-compose-images-$arch.tar" "$image" "$daemon_image" postgres:17-alpine

	# Every other file a release attaches gets a placeholder, so a download from this folder
	# finds each one. A placeholder installs nothing: an install that reads one fails.
	local asset
	for asset in scanopy-daemon-linux-amd64 scanopy-daemon-linux-arm64 scanopy-daemon-darwin-amd64 \
		scanopy-daemon-darwin-arm64 scanopy-daemon-freebsd-amd64 scanopy-daemon-windows-amd64.exe \
		scanopy-daemon-windows-amd64.msi scanopy-daemon-image-amd64.tar scanopy-daemon-image-arm64.tar \
		scanopy-compose-images-amd64.tar scanopy-compose-images-arm64.tar; do
		[ -e "$stage/$asset" ] || echo "placeholder for $asset" >"$stage/$asset"
	done

	# A stand-in started before the wrapper existed gets it here.
	install_curl_wrapper
	# A fresh folder each time, so a build not picked now downloads from the release again.
	docker exec "$NAME" sh -c "rm -rf $LOCAL_DIR /etc/profile.d/scanopy-local.sh /etc/sudoers.d/scanopy-local && mkdir -p $LOCAL_DIR"
	docker cp "$stage/." "$NAME:$LOCAL_DIR/"
	rm -rf "$stage"
	# Where cli.sh installs it, so a command pasted without the cli.sh line runs the local CLI too.
	docker exec "$NAME" install -m 755 "$LOCAL_DIR/scanopy-linux-$arch" /usr/local/bin/scanopy
	# PostgreSQL's packages for an air-gapped binary install, collected by the command the release
	# job runs. It needs Docker on the machine; without it, placeholders stand in.
	if $server_binary && docker exec "$NAME" sh -c 'command -v docker >/dev/null'; then
		docker exec "$NAME" scanopy server package-postgresql --out "$LOCAL_DIR"
	else
		docker exec "$NAME" sh -c "for d in debian12 debian13 ubuntu2204 ubuntu2404; do for a in amd64 arm64; do f=$LOCAL_DIR/scanopy-postgresql-\$d-\$a.tar; [ -e \$f ] || echo placeholder > \$f; done; done"
		if $server_binary; then
			echo "The machine has no Docker, so PostgreSQL's packages are placeholders. Run make install-test-docker, then load again, to test an air-gapped binary install."
		fi
	fi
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
	if $server_image && docker exec "$NAME" sh -c 'command -v docker >/dev/null'; then
		docker save docker.scanopy.net/scanopy/scanopy/server:latest | docker exec -i "$NAME" docker load
	fi

	local loaded="CLI"
	if $daemon; then loaded="$loaded, daemon"; fi
	if $server_binary; then loaded="$loaded, server binary"; fi
	if $server_image; then loaded="$loaded, server image"; fi
	echo "Loaded into the stand-in: $loaded."
	echo "Paste the wizard's command, unchanged, into: make install-test-shell"
}

# New outbound connections are dropped for the machine and for any container it runs. Replies to
# the Mac's requests to the UI port still leave, since those connections are already established.
offline() {
	running || { echo "No stand-in machine is running. Start one with: make install-test"; exit 1; }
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

# The Windows VM in VMware Fusion: Windows 11 ARM64 with the Visual Studio Build Tools, the Npcap
# SDK and Rust. It builds x64, the architecture of the released Windows binaries, which it runs
# under emulation. Its sshd runs PowerShell as the shell.
WIN_USER=mayaf
WIN_SSH=(-i "$HOME/.ssh/scanopy-vm" -o IdentitiesOnly=yes -o ServerAliveInterval=30 -o ConnectTimeout=5
	-o BatchMode=yes -o StrictHostKeyChecking=accept-new)
WIN_HOST=
WIN_LOCAL_DIR='C:\scanopy-local'

# Its address. VMware's NAT leases it a new one now and then, so this tries each address vmnet8 has
# leased, newest first, then each address the ARP table holds for a VMware network card (the VM on
# a bridged or other VMware network, whose leases vmnet8 doesn't keep), and takes the one where the
# key signs in to Windows. SCANOPY_WIN_HOST skips the search.
win_find() {
	if [ -n "${SCANOPY_WIN_HOST:-}" ]; then WIN_HOST=$SCANOPY_WIN_HOST; return; fi
	local ip
	for ip in $(awk '/^lease /{ip=$2} /^[[:space:]]+starts /{print $3, $4, ip}' \
		/var/db/vmware/vmnet-dhcpd-vmnet8.leases 2>/dev/null | sort -r | awk '!seen[$3]++ {print $3}') \
		$(arp -an 2>/dev/null | awk '$4 ~ /^0:(c:29|50:56):/ {gsub(/[()]/, "", $2); print $2}'); do
		nc -z -G 2 "$ip" 22 >/dev/null 2>&1 || continue
		if ssh "${WIN_SSH[@]}" "$WIN_USER@$ip" 'echo $env:OS' 2>/dev/null | grep -q Windows_NT; then
			WIN_HOST=$ip
			return
		fi
	done
	echo "The Windows VM isn't answering. Start it in VMware Fusion and wait for the sign-in screen, then run this again."
	echo "If it is running, set SCANOPY_WIN_HOST to its address (arp -an | grep 172.16.173)."
	exit 1
}

# Runs the PowerShell script on stdin on the VM. An encoded command, because quotes nested inside
# an ssh command don't survive the trip.
win_ps() {
	local b64
	b64=$(iconv -f UTF-8 -t UTF-16LE | base64 | tr -d '\n')
	ssh "${WIN_SSH[@]}" "$WIN_USER@$WIN_HOST" "powershell -NoProfile -NonInteractive -EncodedCommand $b64" 2>&1 |
		tr -d '\r' | { grep -iv 'clixml\|<objs\|progress\|preparing' || true; }
}

# `load` for the Windows VM: the source goes over, and the VM builds the scanopy CLI plus the
# picked binaries into C:\scanopy-local under their release names, with cli.ps1 and SHA256SUMS. A
# profile script for every PowerShell session then serves those files in place of their release
# URLs, the way the curl wrapper does on Linux. The server install sets up the integrated daemon
# from the same folder, so picking the server also builds the daemon.
win_load() {
	local daemon=false server=false pick
	for pick in "$@"; do
		case "$pick" in
		1 | daemon) daemon=true ;;
		2 | server-binary) server=true daemon=true ;;
		cli) ;;
		*) echo "Unknown pick: $pick (daemon or server-binary)"; exit 1 ;;
		esac
	done
	if $server; then
		build_ui
	fi

	local stage paths=(backend cli.ps1) bins="--bin scanopy"
	if $daemon; then bins="$bins --bin daemon"; fi
	if $server; then
		paths+=(ui/build)
		bins="$bins --bin server --features embed-ui"
	fi
	stage=$(mktemp -d)
	COPYFILE_DISABLE=1 tar czf "$stage/src.tgz" -C "$ROOT" --exclude backend/target "${paths[@]}"
	echo "Copying the source to the Windows VM ($WIN_HOST)..."
	echo "put $stage/src.tgz scanopy-src.tgz" | sftp -b - "${WIN_SSH[@]}" "$WIN_USER@$WIN_HOST" >/dev/null
	rm -rf "$stage"

	echo "Building on the Windows VM. A first build takes about 10 minutes."
	{
		echo "\$bins = '$bins'; \$daemon = \$$daemon; \$server = \$$server; \$dir = '$WIN_LOCAL_DIR'"
		cat <<'PS'
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$src = "$env:USERPROFILE\scanopy-src"
if (Test-Path $src) { Remove-Item -Recurse -Force $src }
New-Item -ItemType Directory $src | Out-Null
# -m stamps every file with now, so cargo rebuilds what changed even when the Mac's copy is older
# than the last build.
tar -xzmf "$env:USERPROFILE\scanopy-src.tgz" -C $src
if ($LASTEXITCODE) { exit 1 }
$bat = "$env:USERPROFILE\scanopy-local-build.bat"
# The Build Tools installer puts them under Program Files or Program Files (x86), by version.
$vcvars = @("${env:ProgramFiles}", "${env:ProgramFiles(x86)}") |
    ForEach-Object { "$_\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvarsall.bat" } |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $vcvars) { Write-Output 'No Visual Studio 2022 Build Tools on the VM.'; exit 1 }
Set-Content -Encoding ascii $bat @"
@echo off
call "$vcvars" arm64_amd64 >nul || exit /b 1
set LIB=C:\npcap-sdk\Lib\x64;%LIB%
set CARGO_TARGET_DIR=%USERPROFILE%\scanopy-target
set CARGO_PROFILE_DEV_DEBUG=0
cd /d %USERPROFILE%\scanopy-src\backend
"%USERPROFILE%\.cargo\bin\rustup.exe" target add x86_64-pc-windows-msvc >nul 2>&1
"%USERPROFILE%\.cargo\bin\cargo.exe" build --target x86_64-pc-windows-msvc $bins
"@
cmd /c $bat
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$out = "$env:USERPROFILE\scanopy-target\x86_64-pc-windows-msvc\debug"
if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
New-Item -ItemType Directory $dir | Out-Null
Copy-Item "$out\scanopy.exe" "$dir\scanopy-windows-amd64.exe"
if ($daemon) { Copy-Item "$out\daemon.exe" "$dir\scanopy-daemon-windows-amd64.exe" }
if ($server) { Copy-Item "$out\server.exe" "$dir\scanopy-server-windows-amd64.exe" }
Copy-Item "$src\cli.ps1" "$dir\cli.ps1"
$sums = Get-ChildItem $dir | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 $_.FullName).Hash.ToLower(), $_.Name
}
Set-Content -Encoding ascii "$dir\SHA256SUMS" $sums
# Where cli.ps1 installs it, so a command pasted without the cli.ps1 line runs the local CLI too.
New-Item -ItemType Directory -Force "$env:ProgramFiles\Scanopy" | Out-Null
Copy-Item "$dir\scanopy-windows-amd64.exe" "$env:ProgramFiles\Scanopy\scanopy.exe"

# Every PowerShell session loads this, through the all-users profile.
$hook = 'C:\ProgramData\scanopy-local.ps1'
$body = @'
# Written by tools/install/install-test-env.sh in the Scanopy repo. A release download of a file that
# C:\scanopy-local holds reads that file instead, so a pasted install command uses the local build.
function Get-ScanopyLocal($Arguments) {
    $uri = $Arguments | Where-Object { $_ -is [string] -and $_ -match '^https?://' } | Select-Object -First 1
    foreach ($base in 'https://get.scanopy.net/latest/', 'https://github.com/scanopy/scanopy/releases/latest/download/') {
        if ($uri -and $uri.StartsWith($base)) {
            $file = Join-Path 'C:\scanopy-local' $uri.Substring($base.Length)
            if (Test-Path -PathType Leaf $file) { return $file }
        }
    }
}
function Copy-ScanopyLocal($File, $Arguments) {
    $i = [array]::IndexOf(@($Arguments), '-OutFile')
    if ($i -ge 0) { Copy-Item $File $Arguments[$i + 1] } else { Get-Content -Raw $File }
}
function Invoke-WebRequest {
    $local = Get-ScanopyLocal $args
    if ($local) { return Copy-ScanopyLocal $local $args }
    Microsoft.PowerShell.Utility\Invoke-WebRequest @args
}
function Invoke-RestMethod {
    $local = Get-ScanopyLocal $args
    if ($local) { return Copy-ScanopyLocal $local $args }
    Microsoft.PowerShell.Utility\Invoke-RestMethod @args
}
'@
# `scanopy daemon install` and the server install's own script download without PowerShell's
# cmdlets, so the CLI reads the folder from this variable.
if ($daemon) { $body += "`n`$env:SCANOPY_RELEASE_DIR = '$dir'`n" }
Set-Content -Encoding utf8 $hook $body
$all = "$PSHOME\Profile.ps1"
$line = "if (Test-Path '$hook') { . '$hook' }"
if (-not ((Test-Path $all) -and (Select-String -Quiet -SimpleMatch $line $all))) { Add-Content $all $line }
# A profile runs only where scripts may, which Windows' default policy refuses.
try { Set-ExecutionPolicy -Scope LocalMachine RemoteSigned -Force } catch {}
PS
	} | win_ps

	local loaded="CLI"
	if $daemon; then loaded="$loaded, daemon"; fi
	if $server; then loaded="$loaded, server binary"; fi
	echo "Loaded into the Windows VM: $loaded."
}

# PowerShell on the Windows VM, signed in over SSH. An administrator's SSH session runs elevated,
# as the install commands need.
win_shell() {
	[ -n "$WIN_HOST" ] || win_find
	ssh -t "${WIN_SSH[@]/BatchMode=yes/BatchMode=no}" "$WIN_USER@$WIN_HOST"
}

dev_server_up() {
	curl -s -m 2 -o /dev/null http://localhost:60072/api/health
}

# Set by `start` when the running dev server's commands name an address the test machines can't
# reach.
RESTART_DEV_SERVER=false

# Whether the dev server on 60072 builds commands for an address the test machines reach. Only
# `make dev-server TEST_MACHINES=1` sets its public URL to one.
dev_server_reachable() {
	curl -s -m 2 http://localhost:60072/api/config | grep -qF "\"public_url\":\"$(dev_server_url)\""
}

# Starts `make dev-server TEST_MACHINES=1` in the background when nothing answers on 60072, and waits
# for it. It keeps running after the shell closes, so the next `start` reuses it, and `down` stops
# it.
ensure_dev_server() {
	if dev_server_up && $RESTART_DEV_SERVER; then
		echo "Stopping the dev server on 60072, to start it with the test machines' address."
		kill -TERM $(lsof -ti tcp:60072 -sTCP:LISTEN) 2>/dev/null || true
		while dev_server_up; do sleep 1; done
	fi
	if dev_server_up; then
		echo "Using the dev server already running on localhost:60072."
		return
	fi
	echo "Starting the dev server (make dev-server TEST_MACHINES=1). Its log: $DEV_SERVER_LOG"
	# Job control puts it in its own process group, which `down` stops as a whole.
	set -m
	(cd "$ROOT" && exec nohup make dev-server TEST_MACHINES=1) >"$DEV_SERVER_LOG" 2>&1 </dev/null &
	echo $! >"$DEV_SERVER_PID"
	set +m
	local waited=0
	until dev_server_up; do
		if ! kill -0 "$(cat "$DEV_SERVER_PID")" 2>/dev/null; then
			rm -f "$DEV_SERVER_PID"
			echo "The dev server exited. The end of its log:"
			tail -20 "$DEV_SERVER_LOG"
			exit 1
		fi
		sleep 3
		waited=$((waited + 3))
		if [ $((waited % 60)) -eq 0 ]; then echo "  Still starting ($((waited / 60)) min)..."; fi
	done
	echo "The dev server is up: http://localhost:60072"
}

stop_dev_server() {
	[ -f "$DEV_SERVER_PID" ] || return 0
	kill -TERM -- "-$(cat "$DEV_SERVER_PID")" 2>/dev/null && echo "Stopped the dev server." || true
	rm -f "$DEV_SERVER_PID"
}

# A macOS notification with a sound.
notify() {
	osascript -e "display notification \"$2\" with title \"$1\" sound name \"Glass\"" >/dev/null 2>&1 || true
}

# The one command: asks which machine and which builds, then starts the machine, loads the builds,
# starts the dev server and opens a shell on the machine.
#
# MACHINE, FRESH, BUILDS and RESTART answer its questions, so it runs without a terminal:
#   make install-test MACHINE=linux DOCKER=1 FRESH=1 BUILDS="daemon server-binary" RESTART=1
start() {
	local usage='Usage: make install-test MACHINE=<linux|ubuntu|windows> [DOCKER=1] [FRESH=1] [BUILDS="<builds>"|none] [RESTART=1]'
	# `binary` and `compose` name the two Linux machines this replaced. The compose one had Docker.
	local machine_answer=${MACHINE:-} docker_answer=${DOCKER:-}
	case "$machine_answer" in
	binary) machine_answer=linux ;;
	compose) machine_answer=linux docker_answer=${docker_answer:-1} ;;
	esac
	local machine
	machine=$(choose "$machine_answer" "Which machine?" "$usage" \
		$'linux\tLinux (Debian 12 with systemd)' \
		$'ubuntu\tLinux (Ubuntu 24.04 with systemd)' \
		$'windows\tWindows (the VMware VM)')
	if [ "$machine" = ubuntu ]; then machine=linux DISTRO=ubuntu2404; fi

	# Every question comes first, so the rest runs unattended.
	local docker=false
	if [ "$machine" = linux ]; then
		if confirm "$docker_answer" "Install Docker Engine and Compose on it?" "$usage" n; then docker=true; fi
	fi
	local fresh=true
	if [ "$machine" = linux ] && running; then
		confirm "${FRESH:-}" "A test machine is already running. Start it fresh, removing what's installed on it?" "$usage" ||
			fresh=false
	fi
	local options=(daemon server-binary) picks=() pick
	if $docker; then options+=(server-image); fi
	local picked
	picked=$(choose_many "${BUILDS:-}" \
		"Build from this checkout (the scanopy CLI is always built):" "$usage" "${options[@]}")
	while IFS= read -r pick; do if [ -n "$pick" ]; then picks+=("$pick"); fi; done <<<"$picked"
	if dev_server_up && ! dev_server_reachable; then
		local url
		url=$(dev_server_url)
		echo "The dev server running on 60072 puts localhost in install commands, which the test machine can't reach."
		if confirm "${RESTART:-}" "Restart it for test machines, at $url?" "$usage" y; then
			RESTART_DEV_SERVER=true
		else
			echo "Keeping it. Replace localhost:60072 in pasted commands with ${url#http://}."
		fi
	fi
	echo "Setting up. Nothing else to answer until the shell opens. A notification says when it's ready."
	# A failure from here on is reported the same way, since nobody is watching the terminal.
	trap 'notify "Install test setup failed" "See the terminal for the error."' EXIT

	if [ "$machine" = windows ]; then
		win_find
		echo "Windows VM: $WIN_HOST"
		win_load cli ${picks[@]+"${picks[@]}"}
		ensure_dev_server
		trap - EXIT
		daemon_url windows
		notify "Install test ready" "PowerShell on the Windows VM is open. Paste the wizard's command."
		echo "Opening PowerShell on the VM. Paste the wizard's Windows command."
		win_shell
		return
	fi

	if $fresh; then
		up "$docker"
	elif $docker; then
		add_docker
	fi
	load cli ${picks[@]+"${picks[@]}"}
	ensure_dev_server
	trap - EXIT
	daemon_url
	notify "Install test ready" "The $machine machine's shell is open. Paste the wizard's command."
	echo "Opening a shell on the stand-in. Paste the wizard's command."
	shell
}

case "${1:-}" in
start) start ;;
up) if [ "${2:-}" = docker ]; then up true; else up false; fi ;;
docker) add_docker ;;
shell) shell ;;
windows-shell) win_shell ;;
copy) copy "${2:-}" ;;
offline) offline ;;
load) shift; load "$@" ;;
down)
	docker rm -f "$NAME" >/dev/null 2>&1 && echo "Removed the stand-in machine." || echo "No stand-in machine to remove."
	docker volume rm scanopy-install-test-docker scanopy-install-test-containerd >/dev/null 2>&1 || true
	stop_dev_server
	;;
dev-server-url) dev_server_url ;;
daemon-url) daemon_url "${2:-}" ;;
*) usage ;;
esac

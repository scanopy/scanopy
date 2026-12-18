#!/usr/bin/env bash
# Boots an old Linux kernel in QEMU and runs the release's Linux binaries on it, to check the
# kernel floor DaemonOs::minimum_version states. Nothing in a static musl binary records the kernel
# it needs, so running it is the only check.
#
# The kernel is Debian's oldest packaged one at or below the floor: 3.2 (wheezy) for amd64, and
# 3.16 (jessie) for arm64, whose floor is 4.1. A kernel above the stated floor would prove nothing,
# so the script refuses one.
#
# Usage: kernel-floor-boot-test.sh <amd64|arm64> <binaries-dir> <daemon-os.json>
# Needs: curl, dpkg-deb, cpio, jq, docker (for a static busybox), and qemu-system-x86_64 or
# qemu-system-aarch64.
set -euo pipefail

arch=$1
bin_dir=$(cd "$2" && pwd)
fixture=$3

debian=https://archive.debian.org/debian/pool/main/l/linux
case "$arch" in
amd64)
    deb=linux-image-3.2.0-4-amd64_3.2.78-1_amd64.deb
    # KVM where the runner exposes it, emulation otherwise.
    qemu=(qemu-system-x86_64 -M pc -cpu qemu64 -accel kvm -accel tcg)
    console=ttyS0
    ;;
arm64)
    deb=linux-image-3.16.0-6-arm64_3.16.56-1+deb8u1_arm64.deb
    qemu=(qemu-system-aarch64 -M virt -cpu cortex-a57)
    console=ttyAMA0
    ;;
*)
    echo "unknown architecture: $arch" >&2
    exit 2
    ;;
esac
# The package name holds the kernel: linux-image-<release>_<version>-<debian rev>_<arch>.deb.
release=${deb#linux-image-}
release=${release%%_*}
image=boot/vmlinuz-$release
kernel_version=${deb#*_}
kernel_version=${kernel_version%%-*}

floor=$(jq -r --arg arch "$arch" \
    '.[] | select(.id == "linux") | .metadata.minimum_versions[] | select(.target == "daemon" and .arch == $arch) | .version' "$fixture")
if [ -z "$floor" ] || [ "$floor" = null ]; then
    echo "$fixture states no Linux $arch floor" >&2
    exit 1
fi
# Compare release series (3.2), since a distribution kernel carries stable patches (3.2.78).
series=${kernel_version%.*}
floor_series=$(echo "$floor" | cut -d. -f1-2)
if [ "$(printf '%s\n%s\n' "$series" "$floor_series" | sort -V | tail -1)" != "$floor_series" ]; then
    echo "kernel $kernel_version is above the stated floor $floor, so booting it checks nothing" >&2
    exit 1
fi
echo "Stated Linux $arch floor: $floor. Booting kernel $kernel_version."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

curl -fsSL -o "$work/kernel.deb" "$debian/$deb"
dpkg-deb -x "$work/kernel.deb" "$work/kernel"

root=$work/root
mkdir -p "$root/bin" "$root/proc" "$root/sys" "$root/dev" "$root/tmp" "$root/scanopy"

# The official busybox image's musl build is static, so it runs on any kernel the binaries do.
# BUSYBOX names a copy already taken from it, for a host without Docker.
if [ -n "${BUSYBOX:-}" ]; then
    cp "$BUSYBOX" "$root/bin/busybox"
else
    container=$(docker create --platform "linux/$arch" busybox:1.36.1-musl)
    docker cp "$container:/bin/busybox" "$root/bin/busybox"
    docker rm "$container" >/dev/null
fi

binaries=()
for name in "scanopy-linux-$arch" "scanopy-daemon-linux-$arch" "scanopy-server-linux-$arch"; do
    if [ -f "$bin_dir/$name" ]; then
        cp "$bin_dir/$name" "$root/scanopy/$name"
        chmod +x "$root/scanopy/$name"
        binaries+=("$name")
    fi
done
if [ "${#binaries[@]}" -eq 0 ]; then
    echo "no Linux $arch binaries in $bin_dir" >&2
    exit 1
fi

cat >"$root/init" <<EOF
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sys /sys
mount -t devtmpfs dev /dev 2>/dev/null
ip link set lo up
echo "KERNEL \$(uname -r)"
for binary in ${binaries[*]}; do
    /scanopy/\$binary --help >/tmp/out 2>&1
    echo "RESULT \$binary --help exit=\$? \$(head -c 120 /tmp/out | tr '\n' ' ')"
done
daemon=/scanopy/scanopy-daemon-linux-$arch
if [ -x \$daemon ]; then
    \$daemon --server-url http://127.0.0.1:9 --daemon-api-key floor-check >/tmp/daemon.log 2>&1 &
    pid=\$!
    sleep 15
    if kill -0 \$pid 2>/dev/null; then
        echo "RESULT daemon running after 15s exit=0"
    else
        wait \$pid
        echo "RESULT daemon stopped within 15s exit=stopped-\$?"
    fi
    tail -5 /tmp/daemon.log
fi
echo BOOT-TEST-DONE
poweroff -f
EOF
chmod +x "$root/init"
(cd "$root" && find . | cpio -o -H newc --quiet) >"$work/initramfs.cpio"

log=$work/console.log
timeout 900 "${qemu[@]}" -m 1024 -nographic -no-reboot \
    -kernel "$work/kernel/$image" -initrd "$work/initramfs.cpio" \
    -append "console=$console panic=-1 rdinit=/init" | tee "$log" || true

grep -aq "^KERNEL $series\." "$log" || {
    echo "the kernel didn't boot to the test" >&2
    exit 1
}
grep -aq BOOT-TEST-DONE "$log" || {
    echo "the test didn't finish" >&2
    exit 1
}
if grep -a "^RESULT" "$log" | grep -v "exit=0"; then
    echo "a binary failed on kernel $kernel_version" >&2
    exit 1
fi
echo "Every Linux $arch binary ran on kernel $kernel_version."

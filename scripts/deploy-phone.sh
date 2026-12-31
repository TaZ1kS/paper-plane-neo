#!/usr/bin/env bash
set -euo pipefail

# Cross-compile ARM64 .deb on PC and deploy straight to a Droidian phone over SSH.
# Usage:
#   PHONE_HOST=droidian@192.168.3.96 PHONE_SUDO_PASS=xxxx ./scripts/deploy-phone.sh [--skip-build]

PHONE_HOST="${PHONE_HOST:-droidian@192.168.3.96}"
PHONE_SUDO_PASS="${PHONE_SUDO_PASS:-}"
SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
    SKIP_BUILD=1
fi

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
    ./scripts/build-arm64-cross.sh deb
fi

DEB="$(ls -t out/deb/paper-plane-neo_*_arm64.deb | head -n 1)"
echo "=== Uploading $DEB to $PHONE_HOST ==="
scp -o BatchMode=yes "$DEB" "$PHONE_HOST:/tmp/paper-plane-neo.deb"

echo "=== Installing on $PHONE_HOST ==="
if [[ -n "$PHONE_SUDO_PASS" ]]; then
    printf '%s\n' "$PHONE_SUDO_PASS" | ssh -o BatchMode=yes "$PHONE_HOST" \
        'sudo -S -p "" sh -c "DEBIAN_FRONTEND=noninteractive apt-get install -y --reinstall /tmp/paper-plane-neo.deb && apt-get clean" && rm -f /tmp/paper-plane-neo.deb'
else
    ssh -t "$PHONE_HOST" \
        'sudo sh -c "DEBIAN_FRONTEND=noninteractive apt-get install -y --reinstall /tmp/paper-plane-neo.deb && apt-get clean" && rm -f /tmp/paper-plane-neo.deb'
fi

echo "=== Restarting Paper Plane Neo on $PHONE_HOST ==="
ssh -o BatchMode=yes "$PHONE_HOST" '
pkill -x paper-plane-neo 2>/dev/null || true
sleep 1
UID_NUM="$(id -u)"
export XDG_RUNTIME_DIR="/run/user/$UID_NUM"
export WAYLAND_DISPLAY=wayland-0
export DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$UID_NUM/bus"
export EGL_PLATFORM=wayland
export GDK_GL=gles
export GSK_RENDERER=gl
export GST_GL_API=gles2
export HYBRIS_EGLPLATFORM=null
export HYBRIS_LD_LIBRARY_PATH=/vendor/lib64/egl:/system/lib64:/vendor/lib64:/apex/com.android.i18n/lib64:/apex/com.android.vndk.v33/lib64:/apex/com.android.runtime/lib64/bionic:/apex/com.android.media/lib64
export __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/10_libhybris.json
export XDG_CURRENT_DESKTOP=Phosh:GNOME

rm -f /tmp/ppn-live.log
setsid nohup /usr/bin/paper-plane-neo -l warn > /tmp/ppn-live.log 2>&1 < /dev/null &
PID=$!
sleep 3
ps -p "$PID" -o pid,stat,rss,comm || echo "EXITED!"
echo "=== Warnings/Errors ==="
grep -iE "warn|error|crit|gtk|css|assert|fail|invalid|missing|gstreamer|media" /tmp/ppn-live.log | head -n 30 || echo "ZERO WARNINGS"
df -h /
'

#!/usr/bin/env bash
set -euo pipefail

# Native ARM64 build script for Paper Plane Neo on Debian Trixie / Droidian.
# Zero C++ TDLib compilation — uses prebuilt tdlib-1.8.61-linux-aarch64.zip.

export DEBIAN_FRONTEND=noninteractive
export CARGO_HOME="${CARGO_HOME:-/cargo-home}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/target-cache}"
export CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export DEB_VERSION="${DEB_VERSION:-0.2.0-neo1}"
export WORK_DIR="${WORK_DIR:-/work}"

echo "=== Paper Plane Neo ARM64 build (Debian Trixie) ==="
echo "Arch: $(dpkg --print-architecture), CPUs: $(nproc), Version: $DEB_VERSION"

apt-get update
apt-get install -y --no-install-recommends \
    build-essential clang lld pkg-config meson ninja-build git curl unzip ca-certificates \
    blueprint-compiler gettext desktop-file-utils appstream libxml2-utils \
    libgtk-4-dev libadwaita-1-dev libshumate-dev librlottie-dev libglib2.0-dev \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-gtk4 \
    libssl-dev zlib1g-dev libc++1 libc++abi1 libunwind-19 dpkg-dev patchelf librsvg2-common

# Install current stable Rust via rustup (required by tdlib-rs 1.4.0 / let_chains).
export RUSTUP_HOME=/opt/rustup
if [[ ! -x /opt/cargo/bin/rustc ]]; then
    CARGO_HOME=/opt/cargo RUSTUP_HOME=/opt/rustup sh -c \
        'curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable'
fi
export PATH="/opt/cargo/bin:$PATH"
rustc --version && cargo --version

git config --global --add safe.directory '*'

# Download prebuilt TDLib 1.8.61 (arm64).
TDLIB_DIR=/opt/tdlib
if [[ ! -f "$TDLIB_DIR/lib/libtdjson.so.1.8.61" ]]; then
    echo "=== Downloading prebuilt TDLib 1.8.61 (aarch64) ==="
    curl -fsSL -o /tmp/tdlib.zip \
        https://github.com/FedericoBruzzone/tdlib-rs/releases/download/v1.4.0/tdlib-1.8.61-linux-aarch64.zip
    mkdir -p "$TDLIB_DIR"
    unzip -q /tmp/tdlib.zip -d /tmp/tdlib-extract
    cp -a /tmp/tdlib-extract/tdlib/. "$TDLIB_DIR/"
    rm -rf /tmp/tdlib.zip /tmp/tdlib-extract
    sed -i "s|^prefix=.*|prefix=$TDLIB_DIR|" "$TDLIB_DIR"/lib/pkgconfig/*.pc
    echo "$TDLIB_DIR/lib" > /etc/ld.so.conf.d/tdlib.conf
    ldconfig
fi

export PKG_CONFIG_PATH="$TDLIB_DIR/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"

cd "$WORK_DIR"
mkdir -p "$CARGO_HOME" "$CARGO_TARGET_DIR" out/deb

API_ID="${TG_API_ID:-611335}"
API_HASH="${TG_API_HASH:-d524b414d21f4d37f08684c1df41ac9c}"

rm -rf _build-arm64 out/install
meson setup _build-arm64 \
    -Dprofile=default \
    -Dtg_api_id="$API_ID" \
    -Dtg_api_hash="$API_HASH" \
    --prefix=/usr

echo "=== Compiling Paper Plane Neo (ARM64 release) ==="
meson compile -C _build-arm64

echo "=== Staging install tree ==="
DESTDIR="$WORK_DIR/out/install" meson install -C _build-arm64

echo "=== Packaging Droidian ARM64 .deb ==="
chmod +x packaging/droidian/paper-plane-neo-droidian packaging/droidian/build-droidian-deb.sh
./packaging/droidian/build-droidian-deb.sh out/install "$DEB_VERSION" arm64 out/deb "$TDLIB_DIR"

echo "=== Verifying .deb contents ==="
dpkg-deb -c out/deb/*.deb | sed -n '1,60p'
ls -lh out/deb/*.deb

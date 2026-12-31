#!/usr/bin/env bash
set -euo pipefail

# Fast native x86_64 -> ARM64 (aarch64) cross-compilation for Paper Plane Neo.
# Runs entirely on amd64 Debian Trixie Docker (NO QEMU!).
# Usage:
#   ./scripts/build-arm64-cross.sh [debug|release|deb]

MODE="${1:-deb}"
if [[ "$MODE" == "debug" ]]; then
    MESON_PROFILE="development"
    BUILD_DIR="_build-arm64-cross"
else
    MESON_PROFILE="default"
    BUILD_DIR="_build-arm64-cross-rel"
fi

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IMAGE="paper-plane-neo-arm64-cross:latest"
CACHE_DIR="${PPN_CACHE_DIR:-$REPO_ROOT/../paper-plane-neo-cargo-cache}"
DEB_VERSION="${DEB_VERSION:-0.2.0-neo1}"

mkdir -p "$CACHE_DIR/cargo-home" "$CACHE_DIR/target-arm64-cross"

if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
    echo "=== Building cross-compiler Docker image ($IMAGE, amd64 -> arm64, NO QEMU) ==="
    TMP_DF="$(mktemp)"
    cat > "$TMP_DF" <<'EOF'
FROM --platform=linux/amd64 debian:trixie
ENV DEBIAN_FRONTEND=noninteractive
RUN dpkg --add-architecture arm64 \
    && apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential gcc-aarch64-linux-gnu g++-aarch64-linux-gnu clang lld \
        pkg-config meson ninja-build git curl unzip ca-certificates file \
        blueprint-compiler gettext desktop-file-utils libxml2-utils dpkg-dev patchelf \
        libglib2.0-bin librsvg2-common \
        libgtk-4-dev:arm64 libadwaita-1-dev:arm64 libshumate-dev:arm64 \
        librlottie-dev:arm64 libglib2.0-dev:arm64 \
        libgstreamer1.0-dev:arm64 libgstreamer-plugins-base1.0-dev:arm64 \
        libssl-dev:arm64 zlib1g-dev:arm64 \
        libc++1:arm64 libc++abi1:arm64 libunwind-19:arm64 \
    && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
ENV PATH="/opt/cargo/bin:${PATH}"
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable \
    && rustup target add aarch64-unknown-linux-gnu
RUN curl -fsSL -o /tmp/tdlib.zip \
        https://github.com/FedericoBruzzone/tdlib-rs/releases/download/v1.4.0/tdlib-1.8.61-linux-aarch64.zip \
    && mkdir -p /opt/tdlib-arm64 \
    && unzip -q /tmp/tdlib.zip -d /tmp/tdlib-extract \
    && cp -a /tmp/tdlib-extract/tdlib/. /opt/tdlib-arm64/ \
    && rm -rf /tmp/tdlib.zip /tmp/tdlib-extract \
    && sed -i 's|^prefix=.*|prefix=/opt/tdlib-arm64|' /opt/tdlib-arm64/lib/pkgconfig/*.pc
ENV CARGO_BUILD_TARGET=aarch64-unknown-linux-gnu \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
    CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++ \
    AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar \
    PKG_CONFIG_ALLOW_CROSS=1 \
    PKG_CONFIG_LIBDIR=/opt/tdlib-arm64/lib/pkgconfig:/usr/lib/aarch64-linux-gnu/pkgconfig:/usr/share/pkgconfig \
    PKG_CONFIG_PATH=/opt/tdlib-arm64/lib/pkgconfig:/usr/lib/aarch64-linux-gnu/pkgconfig:/usr/share/pkgconfig \
    STRIP=aarch64-linux-gnu-strip \
    GI_TYPELIB_PATH=/usr/lib/aarch64-linux-gnu/girepository-1.0:/usr/lib/girepository-1.0 \
    CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse \
    CARGO_NET_GIT_FETCH_WITH_CLI=true
WORKDIR /work
EOF
    docker build --platform linux/amd64 -t "$IMAGE" -f "$TMP_DF" /tmp
    rm -f "$TMP_DF"
fi

echo "=== Cross-compiling Paper Plane Neo (amd64 -> arm64, mode=$MODE) ==="
docker run --rm --platform linux/amd64 \
    -v "$REPO_ROOT:/work" \
    -v "$CACHE_DIR/cargo-home:/cargo-home" \
    -v "$CACHE_DIR/target-arm64-cross:/target-cache" \
    -e CARGO_HOME=/cargo-home \
    -e CARGO_TARGET_DIR=/target-cache \
    -e GI_TYPELIB_PATH=/usr/lib/aarch64-linux-gnu/girepository-1.0:/usr/lib/girepository-1.0 \
    -e DEB_VERSION="$DEB_VERSION" \
    -e MODE="$MODE" \
    -e BUILD_DIR="$BUILD_DIR" \
    -e MESON_PROFILE="$MESON_PROFILE" \
    "$IMAGE" \
    bash -euo pipefail -c '
        git config --global --add safe.directory "*"
        if [[ ! -d "$BUILD_DIR" ]]; then
            meson setup "$BUILD_DIR" -Dprofile="$MESON_PROFILE" --prefix=/usr
        fi
        time meson compile -C "$BUILD_DIR"
        file "$BUILD_DIR/src/paper-plane-neo"
        if [[ "$MODE" == "deb" ]]; then
            rm -rf out/install-cross out/deb
            mkdir -p out/deb
            DESTDIR=/work/out/install-cross meson install -C "$BUILD_DIR"
            chmod +x packaging/droidian/paper-plane-neo-droidian packaging/droidian/build-droidian-deb.sh
            ./packaging/droidian/build-droidian-deb.sh out/install-cross "$DEB_VERSION" arm64 out/deb /opt/tdlib-arm64
            ls -lh out/deb/*.deb
        fi
    '

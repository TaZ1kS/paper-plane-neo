#!/usr/bin/env bash
set -euo pipefail

# Fast local x86_64 build for Paper Plane Neo.
# Uses native tools if installed, or runs inside Debian Trixie Docker (native amd64, NO QEMU).
# Usage:
#   ./scripts/build-x86.sh [debug|release]

PROFILE="${1:-debug}"
if [[ "$PROFILE" == "release" ]]; then
    MESON_PROFILE="default"
    BUILD_DIR="_build-x86-rel"
else
    MESON_PROFILE="development"
    BUILD_DIR="_build-x86"
fi

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

if command -v cargo >/dev/null 2>&1 \
    && command -v meson >/dev/null 2>&1 \
    && command -v blueprint-compiler >/dev/null 2>&1 \
    && pkg-config --exists 'gtk4 >= 4.14' 'libadwaita-1 >= 1.6' 'shumate-1.0 >= 1.2' 'tdjson >= 1.8.61' 2>/dev/null; then
    echo "=== Building natively on host ($PROFILE) ==="
    export CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse
    export CARGO_NET_GIT_FETCH_WITH_CLI=true
    if [[ ! -d "$BUILD_DIR" ]]; then
        meson setup "$BUILD_DIR" -Dprofile="$MESON_PROFILE" --prefix=/usr
    fi
    time meson compile -C "$BUILD_DIR"
    echo "Binary: $REPO_ROOT/$BUILD_DIR/src/paper-plane-neo"
else
    echo "=== Building in Docker x86_64 (debian:trixie, $PROFILE) ==="
    IMAGE="paper-plane-neo-x86-builder:latest"
    CACHE_DIR="${PPN_CACHE_DIR:-$REPO_ROOT/../paper-plane-neo-cargo-cache}"
    mkdir -p "$CACHE_DIR/cargo-home" "$CACHE_DIR/target-cache"

    if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
        TMP_DF="$(mktemp)"
        cat > "$TMP_DF" <<'EOF'
FROM debian:trixie
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential clang lld pkg-config meson ninja-build git curl unzip ca-certificates \
    blueprint-compiler gettext desktop-file-utils appstream libxml2-utils \
    libgtk-4-dev libadwaita-1-dev libshumate-dev librlottie-dev libglib2.0-dev \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-gtk4 \
    libssl-dev zlib1g-dev libc++1 libc++abi1 libunwind-19 dpkg-dev patchelf librsvg2-common \
    && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
ENV PATH="/opt/cargo/bin:${PATH}"
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable
RUN curl -fsSL -o /tmp/tdlib.zip \
      https://github.com/FedericoBruzzone/tdlib-rs/releases/download/v1.4.0/tdlib-1.8.61-linux-x86_64.zip \
    && mkdir -p /opt/tdlib \
    && unzip -q /tmp/tdlib.zip -d /tmp/tdlib-extract \
    && cp -a /tmp/tdlib-extract/tdlib/. /opt/tdlib/ \
    && rm -rf /tmp/tdlib.zip /tmp/tdlib-extract \
    && sed -i 's|^prefix=.*|prefix=/opt/tdlib|' /opt/tdlib/lib/pkgconfig/*.pc \
    && echo "/opt/tdlib/lib" > /etc/ld.so.conf.d/tdlib.conf \
    && ldconfig
ENV PKG_CONFIG_PATH=/opt/tdlib/lib/pkgconfig
ENV CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse
ENV CARGO_NET_GIT_FETCH_WITH_CLI=true
WORKDIR /work
EOF
        docker build --platform linux/amd64 -t "$IMAGE" -f "$TMP_DF" /tmp
        rm -f "$TMP_DF"
    fi

    docker run --rm --platform linux/amd64 \
        -v "$REPO_ROOT:/work" \
        -v "$CACHE_DIR/cargo-home:/cargo-home" \
        -v "$CACHE_DIR/target-cache:/target-cache" \
        -e CARGO_HOME=/cargo-home \
        -e CARGO_TARGET_DIR=/target-cache \
        "$IMAGE" \
        bash -euo pipefail -c "
            git config --global --add safe.directory '*'
            if [[ ! -d '$BUILD_DIR' ]]; then
                meson setup '$BUILD_DIR' -Dprofile='$MESON_PROFILE' --prefix=/usr
            fi
            time meson compile -C '$BUILD_DIR'
        "
    echo "Binary: $REPO_ROOT/$BUILD_DIR/src/paper-plane-neo"
fi

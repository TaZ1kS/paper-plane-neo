#!/usr/bin/env bash
set -euo pipefail

# Build a Droidian / Debian Trixie .deb from a Meson DESTDIR install tree.
# Usage:
#   ./packaging/droidian/build-droidian-deb.sh <stage_dir> <version> <arch> <out_dir> [tdlib_dir]

STAGE_DIR="${1:?stage_dir required}"
VERSION="${2:?version required}"
ARCH="${3:-arm64}"
OUT_DIR="${4:-out/deb}"
TDLIB_DIR="${5:-/opt/tdlib}"

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PKG_ROOT="$(mktemp -d)"
trap 'rm -rf "$PKG_ROOT"' EXIT

mkdir -p "$PKG_ROOT/DEBIAN" "$OUT_DIR"
cp -a "$STAGE_DIR/." "$PKG_ROOT/"

# Bundle libtdjson.so.1.8.61 privately so no system tdlib package is needed.
if [[ -d "$TDLIB_DIR/lib" ]]; then
    mkdir -p "$PKG_ROOT/usr/lib/paper-plane-neo"
    cp -a "$TDLIB_DIR"/lib/libtdjson.so* "$PKG_ROOT/usr/lib/paper-plane-neo/"
fi

# Strip and set private rpath on main binary.
BIN="$PKG_ROOT/usr/bin/paper-plane-neo"
if [[ -f "$BIN" ]]; then
    if command -v patchelf >/dev/null 2>&1; then
        patchelf --set-rpath '$ORIGIN/../lib/paper-plane-neo' "$BIN"
    fi
    "${STRIP:-strip}" --strip-unneeded "$BIN" || true
fi

# Install mobile Wayland/Phosh launcher wrapper.
install -m 0755 "$SCRIPT_DIR/paper-plane-neo-droidian" "$PKG_ROOT/usr/bin/paper-plane-neo-droidian"

# Compute runtime dependencies via dpkg-shlibdeps when available.
DEPENDS=""
if command -v dpkg-shlibdeps >/dev/null 2>&1; then
    SHLIB_TARGETS=("$BIN")
    if ls "$PKG_ROOT/usr/lib/paper-plane-neo"/libtdjson.so.* >/dev/null 2>&1; then
        SHLIB_TARGETS+=("$PKG_ROOT/usr/lib/paper-plane-neo"/libtdjson.so.*)
    fi
    SHLIB_TMP="$(mktemp -d)"
    mkdir -p "$SHLIB_TMP/debian"
    cat > "$SHLIB_TMP/debian/control" <<'EOF'
Source: paper-plane-neo

Package: paper-plane-neo
Architecture: any
EOF
    LD_PATH="$PKG_ROOT/usr/lib/paper-plane-neo"
    if (cd "$SHLIB_TMP" && LD_LIBRARY_PATH="$LD_PATH" dpkg-shlibdeps -O "${SHLIB_TARGETS[@]}" > substvars 2>/dev/null); then
        DEPENDS="$(sed -n 's/^shlibs:Depends=//p' "$SHLIB_TMP/substvars")"
    fi
    rm -rf "$SHLIB_TMP"
fi

if [[ -z "$DEPENDS" ]]; then
    DEPENDS="libgtk-4-1, libadwaita-1-0, libshumate-1.0-1, librlottie0-1, libglib2.0-0t64, libssl3t64, zlib1g, libc++1, libc++abi1, libc6"
fi

sed \
    -e "s|@VERSION@|$VERSION|g" \
    -e "s|@ARCH@|$ARCH|g" \
    -e "s|@DEPENDS@|$DEPENDS|g" \
    "$SCRIPT_DIR/control.in" > "$PKG_ROOT/DEBIAN/control"

cat > "$PKG_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v glib-compile-schemas >/dev/null 2>&1; then
    glib-compile-schemas /usr/share/glib-2.0/schemas >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 0755 "$PKG_ROOT/DEBIAN/postinst"

DEB_FILE="$OUT_DIR/paper-plane-neo_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$PKG_ROOT" "$DEB_FILE"
echo "Built: $DEB_FILE"
dpkg-deb -I "$DEB_FILE"

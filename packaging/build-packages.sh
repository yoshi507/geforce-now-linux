#!/usr/bin/env bash
# Build .deb + AppImage from target/release/geforce-now-linux
# Usage: packaging/build-packages.sh [version]   (default: Cargo.toml version)
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:-$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')}"
BIN="target/release/geforce-now-linux"
# Architecture of the binary being packaged (build natively per arch:
# x86_64 host -> amd64, aarch64 host -> arm64). Refuse anything else
# rather than mislabel a package.
DEB_ARCH="$(dpkg --print-architecture 2>/dev/null || echo unknown)"
case "$DEB_ARCH" in
  amd64) APPIMAGE_ARCH="x86_64"; ELF_ARCH="x86-64" ;;
  arm64) APPIMAGE_ARCH="aarch64"; ELF_ARCH="ARM aarch64" ;;
  *) echo "unsupported build architecture: $DEB_ARCH (need amd64 or arm64)" >&2; exit 1 ;;
esac
if command -v file >/dev/null 2>&1; then
  file "$BIN"
  file "$BIN" | grep -q "$ELF_ARCH" || { echo "binary ELF arch does not match $DEB_ARCH" >&2; exit 1; }
fi
[ -x "$BIN" ] || { echo "missing $BIN — run cargo build --release first" >&2; exit 1; }
mkdir -p dist

# ---------- .deb ----------
DEB_ROOT="$(mktemp -d)"
trap 'rm -rf "$DEB_ROOT"' EXIT
install -Dm755 "$BIN" "$DEB_ROOT/usr/bin/geforce-now-linux"
install -Dm644 packaging/geforce-now-linux.desktop \
  "$DEB_ROOT/usr/share/applications/geforce-now-linux.desktop"
for size in 32 48 64 128 256 512; do
  install -Dm644 "assets/icon-$size.png" \
    "$DEB_ROOT/usr/share/icons/hicolor/${size}x${size}/apps/geforce-now-linux.png"
done
install -Dm644 README.md "$DEB_ROOT/usr/share/doc/geforce-now-linux/README.md"
install -Dm644 LICENSE "$DEB_ROOT/usr/share/doc/geforce-now-linux/copyright"
mkdir -p "$DEB_ROOT/DEBIAN"
INSTALLED_KB=$(du -sk "$DEB_ROOT/usr" | cut -f1)
cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: geforce-now-linux
Version: $VERSION
Section: games
Priority: optional
Architecture: $DEB_ARCH
Installed-Size: $INSTALLED_KB
Depends: xdg-utils
Maintainer: Oliver (yoshi507) <yoshi507@users.noreply.github.com>
Homepage: https://github.com/yoshi507/geforce-now-linux
Description: Tiny Rust launcher for GeForce NOW web
 Opens play.geforcenow.com in your default browser (detected via
 xdg-settings/xdg-mime), fullscreen, with a persistent login profile
 for Chromium- and Firefox-family browsers. No browser dependency.
 Unofficial, not affiliated with NVIDIA.
EOF
chmod 755 "$DEB_ROOT" "$DEB_ROOT/DEBIAN"
chmod -R a+rX "$DEB_ROOT/usr"
dpkg-deb --build --root-owner-group "$DEB_ROOT" \
  "dist/geforce-now-linux_${VERSION}_${DEB_ARCH}.deb"

# ---------- AppImage ----------
APPDIR="$(mktemp -d)/GeForceNOW.AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/icons/hicolor/256x256/apps"
install -Dm755 "$BIN" "$APPDIR/usr/bin/geforce-now-linux"
install -Dm644 packaging/geforce-now-linux.desktop \
  "$APPDIR/usr/share/applications/geforce-now-linux.desktop"
cp packaging/geforce-now-linux.desktop "$APPDIR/geforce-now-linux.desktop"
install -Dm644 assets/icon-256.png \
  "$APPDIR/usr/share/icons/hicolor/256x256/apps/geforce-now-linux.png"
cp assets/icon-256.png "$APPDIR/geforce-now-linux.png"
ln -sf geforce-now-linux.png "$APPDIR/.DirIcon"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/geforce-now-linux" "$@"
EOF
chmod +x "$APPDIR/AppRun"
chmod -R a+rX "$APPDIR"

APPIMAGETOOL="${APPIMAGETOOL:-appimagetool}"
if ! command -v "$APPIMAGETOOL" >/dev/null 2>&1; then
  echo "appimagetool not found; downloading it..." >&2
  curl -fsSL -o /tmp/appimagetool \
    https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${APPIMAGE_ARCH}.AppImage
  chmod +x /tmp/appimagetool
  APPIMAGETOOL=/tmp/appimagetool
fi
ARCH="$APPIMAGE_ARCH" "$APPIMAGETOOL" --appimage-extract-and-run "$APPDIR" \
  "dist/GeForce-NOW-Linux-${VERSION}-${APPIMAGE_ARCH}.AppImage"

(cd dist && sha256sum geforce-now-linux_${VERSION}_${DEB_ARCH}.deb GeForce-NOW-Linux-${VERSION}-${APPIMAGE_ARCH}.AppImage > SHA256SUMS-${APPIMAGE_ARCH}.txt)
ls -lh dist

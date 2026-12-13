#!/usr/bin/env bash
# Build .deb + AppImage from target/release/geforce-now-linux
# Usage: packaging/build-packages.sh [version]   (default: Cargo.toml version)
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION="${1:-$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')}"
BIN="target/release/geforce-now-linux"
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
Architecture: amd64
Installed-Size: $INSTALLED_KB
Depends: chromium | chromium-browser | google-chrome-stable | google-chrome | brave-browser | microsoft-edge-stable | vivaldi-stable
Maintainer: Oliver (yoshi507) <yoshi507@users.noreply.github.com>
Homepage: https://github.com/yoshi507/geforce-now-linux
Description: Tiny Rust launcher for GeForce NOW web
 Opens play.geforcenow.com in a dedicated fullscreen Chromium app window
 with a persistent login profile. Requires a Chromium-based browser for
 WebRTC streaming. Unofficial, not affiliated with NVIDIA.
EOF
chmod 755 "$DEB_ROOT" "$DEB_ROOT/DEBIAN"
chmod -R a+rX "$DEB_ROOT/usr"
dpkg-deb --build --root-owner-group "$DEB_ROOT" \
  "dist/geforce-now-linux_${VERSION}_amd64.deb"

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
    https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
  chmod +x /tmp/appimagetool
  APPIMAGETOOL=/tmp/appimagetool
fi
ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run "$APPDIR" \
  "dist/GeForce-NOW-Linux-${VERSION}-x86_64.AppImage"

(cd dist && sha256sum ./* > SHA256SUMS.txt)
ls -lh dist

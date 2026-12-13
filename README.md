# GeForce NOW Linux

A self-contained **Rust** app for [GeForce NOW web](https://play.geforcenow.com)
— Tauri v2 with an embedded WebKitGTK webview. The Rust binary itself does
the work: no installed Chrome/Chromium/Brave is required, and no
Electron/Chromium is bundled.

![icon](assets/icon-128.png)

> Unofficial app. Not affiliated with or endorsed by NVIDIA.
> GeForce NOW is a trademark of NVIDIA Corporation.

## ⚠️ Read this first: streaming is currently blocked by WebKitGTK

v2 was built because v1 depended on an installed Chromium-based browser.
The app itself works — it launches, loads GeForce NOW fullscreen and keeps a
persistent login — **but on a stock Ubuntu/Debian WebKitGTK the GeForce NOW
web app crashes on its loading splash and never reaches login**, because:

- GeForce NOW streaming needs **WebRTC (`RTCPeerConnection`) with H.264**
  (NVIDIA's codecs are AV1 / H.265 / H.264 — no VP9).
- Distro WebKitGTK builds (what Tauri uses on Linux) ship WebRTC
  disabled/incomplete: `RTCPeerConnection` is `undefined` even with the
  `enable-webrtc` setting turned on, which this app does.
- Verified 2026-12-13 in a VM (Ubuntu 24.04, WebKitGTK 2.52.6): the page
  loads (`play.geforcenow.com/mall/`, title “GeForce NOW”), then throws
  `ReferenceError: Can't find variable: RTCPeerConnection` and stays on the
  NVIDIA splash. Gamepad API, pointer lock, `getUserMedia`, MediaSource,
  H.264 `canPlayType: "probably"` and WebGL2 are all present — WebRTC is
  the one missing piece, and it's the piece streaming is made of.

Run `geforce-now-linux --probe` on your machine to see exactly what your
WebKitGTK supports before judging. If a future distro WebKitGTK (or the
in-progress libwebrtc backend) enables WebRTC, this app should start
working with no code change.

Alternatives considered, honestly:

- **CEF (embedded Chromium, ~150 MB+):** WebRTC works, but stock CEF
  builds have proprietary codecs disabled, so **no H.264/AAC** — GeForce
  NOW's baseline codec. Fixing that means building Chromium from source
  (16 GB+ RAM, ~120 GB disk, hours, codec licensing). Not shipped silently.
- **Servo:** no WebRTC. Not viable.
- **v1.0.0 launcher** (still the latest release): tiny Rust binary that
  opens GeForce NOW in your installed Chromium app window. It depends on
  Chromium — that was the complaint — but it actually streams.
- **NVIDIA's official Linux client** (Ubuntu 24.04, Flatpak) if your
  hardware meets its Vulkan video-decode requirements.

## What v2 does

- Embedded WebKitGTK webview loading `https://play.geforcenow.com`,
  **fullscreen by default** (`--windowed` for a normal window)
- **Persistent session** at `~/.local/share/geforce-now-linux/webview` —
  sign in once, stay signed in. (Separate from v1's Chromium profile,
  which WebKit can't read, so v2 asks you to sign in once more.)
- Rust-side WebKit settings: media stream, WebRTC, MediaSource, encrypted
  media, fullscreen, autoplay, hardware acceleration all enabled;
  media/pointer-lock permission requests auto-allowed **only** for
  `geforcenow.com` / `nvidia.com` pages, denied elsewhere
- Chrome user-agent so GeForce NOW serves its web client;
  `--spoof-windows` for settings hidden from Linux user agents
- Native menu/shortcuts handled by Rust: **F11** fullscreen,
  **Ctrl+R** reload, **Ctrl+Q** quit
- `--probe` diagnostics (JSON: WebRTC, mediaDevices, gamepad, pointer
  lock, H.264/VP9/Opus, page errors) and `--reset-profile`

## Install

> v2.0.0 is **not released yet** — because of the streaming blocker above,
> v1.0.0 remains the latest release until a decision is made (ship v2
> anyway, do a CEF build, or keep v1). The commands below are for when
> v2 is released; until then, build from source.

### .deb (Debian/Ubuntu/Mint)

```bash
curl -LO https://github.com/yoshi507/geforce-now-linux/releases/download/v2.0.0/geforce-now-linux_2.0.0_amd64.deb
sudo apt install ./geforce-now-linux_2.0.0_amd64.deb
```

The .deb depends on the **system** `libwebkit2gtk-4.1-0` + GTK3 +
GStreamer plugin libraries — a system library, not a browser. apt pulls
them in if missing; no Chrome/Chromium/Brave is needed or installed.

### AppImage (any distro)

```bash
curl -LO https://github.com/yoshi507/geforce-now-linux/releases/download/v2.0.0/GeForce-NOW-Linux-2.0.0-x86_64.AppImage
chmod +x GeForce-NOW-Linux-2.0.0-x86_64.AppImage
./GeForce-NOW-Linux-2.0.0-x86_64.AppImage
```

The AppImage bundles WebKitGTK/GTK/GStreamer itself, so it needs no
installed browser or webview library — at the cost of size (see below).

## Usage

```bash
geforce-now-linux              # fullscreen (default)
geforce-now-linux --windowed   # normal window
geforce-now-linux --spoof-windows
geforce-now-linux --probe      # print webview capability JSON, then exit
geforce-now-linux --reset-profile   # log out (session kept as backup)
```

## Sizes (v2 vs v1)

| | v1.0.0 (Chromium launcher) | v2.0.0 (Tauri/WebKitGTK) |
|---|---|---|
| Binary | ~370 KB | ~4.2 MB |
| .deb | 244 KB | 1.7 MB (built locally) |
| AppImage | 1.1 MB | ~70–90 MB expected (bundles WebKitGTK; local bundling hit a VM linuxdeploy fault, CI builds it) |
| Needs installed browser | **Yes** (Chromium-based) | **No** |
| Streams on stock Ubuntu | Yes (via Chromium) | **No — WebKitGTK has no WebRTC** |

## Known limits

- **Streaming blocked on stock WebKitGTK** — see the warning above. This
  is verified, not theoretical: `--probe` shows `rtcPeerConnection:
  "undefined"` and the page error that kills the app.
- NVIDIA does not officially support GeForce NOW web on Linux browsers;
  the official route is their native Linux client.
- On very old hardware (e.g. a Pentium-era laptop) 720p is the sensible
  target if/when streaming works; NVIDIA recommends 15 Mbps for 720p60,
  25 Mbps for 1080p60, wired Ethernet or 5 GHz Wi-Fi.

## Build from source

```bash
# System deps (Debian/Ubuntu):
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm install --no-save @tauri-apps/cli@2.8.4
npx tauri build --bundles deb,appimage
```

Note: `src-tauri/Cargo.lock` is committed and builds use `--locked` on
purpose — newer `tauri-macros`/`wry` patch releases fail to compile
against Tauri 2.8, and Tauri 2.11.6's own menu plugin doesn't compile.
The lockfile pins the era-matched set that builds clean.

## Changelog

- **2.0.0** — Reworked from a Chromium launcher into a self-contained
  Rust app (Tauri v2 + embedded WebKitGTK): persistent session, fullscreen,
  native shortcuts, permission handling, `--probe` diagnostics.
  No installed browser needed. Streaming verified blocked on stock
  Ubuntu WebKitGTK (no `RTCPeerConnection`) — see warning above.
- **1.0.0** — Tiny Rust launcher opening GeForce NOW in an installed
  Chromium-based browser's app window with a persistent profile.

## Licence

MIT. The icon is original artwork, not NVIDIA's logo.

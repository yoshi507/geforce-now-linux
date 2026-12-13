# GeForce NOW Linux

A tiny **Rust** launcher that opens [GeForce NOW web](https://play.geforcenow.com)
in a dedicated fullscreen window on Linux — with a persistent login, gamepad
and pointer-lock support, and no Electron.

![icon](assets/icon-128.png)

> Unofficial launcher. Not affiliated with or endorsed by NVIDIA.
> GeForce NOW is a trademark of NVIDIA Corporation.

## Why a launcher instead of Tauri/WebKitGTK?

GeForce NOW web streaming needs **WebRTC with H.264 decode, the Gamepad API
and pointer lock**. Chromium-based browsers are NVIDIA's supported web route
and do all of that well. WebKitGTK (what Tauri uses on Linux) frequently
ships with WebRTC disabled or incomplete, and codec support depends on your
distro's GStreamer plugins — a Tauri wrapper would likely show the login page
and then fail to stream.

So this app does the honest thing: it's a ~few-hundred-KB Rust binary that
finds your installed **Chrome / Chromium / Brave / Edge** (including Flatpak
installs) and launches GeForce NOW in a Chromium *app window* with:

- **Persistent profile** at `~/.local/share/geforce-now-linux/profile` —
  sign in once, stay signed in across restarts, separate from your normal
  browser profile
- **Fullscreen by default** (`--windowed` and `--kiosk` available)
- **Gamepad + pointer lock** through the browser, as NVIDIA intends
- GPU rasterisation / zero-copy flags for lower-latency decode
- A proper desktop entry and icon, so it sits in your app menu like a
  native client
- `--spoof-windows` if you need GeForce NOW settings that are hidden from
  Linux user agents (e.g. keyboard layout)

Shortcuts in the window: **F11** fullscreen, **Ctrl+R** reload,
**Alt+Left** back, **Ctrl+W** quit.

## Install

### .deb (Debian/Ubuntu/Mint)

```bash
curl -LO https://github.com/yoshi507/geforce-now-linux/releases/download/v1.0.0/geforce-now-linux_1.0.0_amd64.deb
sudo apt install ./geforce-now-linux_1.0.0_amd64.deb
```

The .deb depends on a Chromium-based browser package, so apt will pull in
Chromium if you don't already have Chrome/Brave/Edge.

### AppImage (any distro)

```bash
curl -LO https://github.com/yoshi507/geforce-now-linux/releases/download/v1.0.0/GeForce-NOW-Linux-1.0.0-x86_64.AppImage
chmod +x GeForce-NOW-Linux-1.0.0-x86_64.AppImage
./GeForce-NOW-Linux-1.0.0-x86_64.AppImage
```

The AppImage does **not** bundle a browser (that would make it a ~150 MB
Electron-style download). You still need Chrome/Chromium/Brave/Edge
installed — e.g. `sudo apt install chromium`.

## Usage

```bash
geforce-now-linux              # fullscreen (default)
geforce-now-linux --windowed   # normal window
geforce-now-linux --kiosk      # kiosk mode
geforce-now-linux --check      # show detected browser/profile/command
geforce-now-linux --spoof-windows
geforce-now-linux --reset-profile   # log out (profile kept as backup)
geforce-now-linux -- --force-device-scale-factor=1.25   # extra browser flags
```

Environment: `GFN_BROWSER=/path/to/browser` overrides browser detection.

## Known limits

- **Requires a Chromium-based browser.** Firefox/WebKit are not supported
  by GeForce NOW web streaming.
- Streaming quality/latency depends on your browser, GPU hardware decode
  and network. NVIDIA recommends 15 Mbps for 720p60, 25 Mbps for 1080p60,
  wired Ethernet or 5 GHz Wi-Fi. On very old hardware (e.g. a Pentium-era
  laptop) expect 720p to be the sensible target.
- Linux Chrome is not an officially supported GeForce NOW browser
  combination; NVIDIA also offers an official native Linux beta client
  (Ubuntu 24.04, Flatpak) if you prefer that route.
- This launcher was verified for browser detection, profile handling and
  loading the GeForce NOW web app; an actual game stream needs your
  account and hardware, so test it with a free-tier session first.

## Build from source

```bash
cargo build --release
./target/release/geforce-now-linux --check
packaging/build-packages.sh   # .deb + AppImage into dist/
```

## Licence

MIT. The icon is original artwork, not NVIDIA's logo.

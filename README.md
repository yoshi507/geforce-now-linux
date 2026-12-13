# GeForce NOW Linux

A tiny **Rust** launcher that opens [GeForce NOW web](https://play.geforcenow.com)
in **your default browser** — whatever it is — fullscreen, with a
persistent login. No Electron, no bundled browser, and (since v1.1.0)
**no Chromium dependency**.

![icon](assets/icon-128.png)

> Unofficial launcher. Not affiliated with or endorsed by NVIDIA.
> GeForce NOW is a trademark of NVIDIA Corporation.

## How it works

Detection order: `--browser` / `GFN_BROWSER`, then
`xdg-settings get default-web-browser`, then
`xdg-mime query default x-scheme-handler/https`, then `$BROWSER`,
then a scan of well-known browsers (PATH + Flatpak). The default
browser's `.desktop` file is resolved to its real `Exec` line,
including Flatpak defaults.

What you get depends on your default:

| Default browser | Behaviour |
|---|---|
| Chromium-family (Chrome, Chromium, Brave, Edge, Vivaldi…) | Dedicated app window (`--app=`), own persistent profile at `~/.local/share/geforce-now-linux/profile`, fullscreen |
| Opera | Kiosk app window (no tabs/address bar) + own profile at `~/.local/share/geforce-now-linux/profile-opera` — Opera ignores Chromium's `--app=` switch, so the URL is passed positionally with startup prefs pre-seeded to GeForce NOW |
| Firefox-family (Firefox, LibreWolf, Waterfox…) | Dedicated profile at `~/.local/share/geforce-now-linux/profile-firefox` (your normal profile is untouched, `--no-remote`), kiosk mode for fullscreen |
| Anything else | Plain open of `https://play.geforcenow.com` in that browser |

Sign in once; the dedicated profile keeps you signed in across restarts.

### Why not a self-contained Rust/Tauri app?

Tried it — see the [`tauri-experiment`](../../tree/tauri-experiment)
branch. Stock WebKitGTK (what Tauri uses on Linux) ships with WebRTC
disabled/incomplete: GeForce NOW's page crashes on the NVIDIA splash
(`RTCPeerConnection` is undefined) and never reaches login. Streaming
needs WebRTC + H.264 decode + Gamepad API + pointer lock, which your
default browser already has. So the Rust binary (~400 KB) detects and
drives that browser instead of bundling ~150 MB of Chromium.

**Honest limit:** streaming quality is whatever your default browser
supports. Chrome/Chromium/Brave/Edge and Firefox all do WebRTC + H.264
and should stream; an exotic default browser might load the page but
fail to stream. `--check` shows exactly what will be launched.

## Install

### .deb (Debian/Ubuntu/Mint)

```bash
curl -LO https://github.com/yoshi507/geforce-now-linux/releases/download/v1.1.1/geforce-now-linux_1.1.1_amd64.deb
sudo apt install ./geforce-now-linux_1.1.1_amd64.deb
geforce-now-linux --check   # see your detected default browser + command
geforce-now-linux
```

The .deb depends only on `xdg-utils` — no browser is pulled in.

### AppImage (any distro)

```bash
curl -LO https://github.com/yoshi507/geforce-now-linux/releases/download/v1.1.0/GeForce-NOW-Linux-1.1.1-x86_64.AppImage
chmod +x GeForce-NOW-Linux-1.1.1-x86_64.AppImage
./GeForce-NOW-Linux-1.1.1-x86_64.AppImage --check
./GeForce-NOW-Linux-1.1.1-x86_64.AppImage
```

## Usage

```bash
geforce-now-linux              # default browser, fullscreen
geforce-now-linux --windowed   # normal window
geforce-now-linux --kiosk      # kiosk mode
geforce-now-linux --check      # detected browser/source/profile/command
geforce-now-linux --browser firefox   # override the default for this run
geforce-now-linux --spoof-windows     # Windows UA (unlocks some GFN settings)
geforce-now-linux --reset-profile     # log out (profiles kept as backups)
geforce-now-linux -- --force-device-scale-factor=1.25   # extra browser flags
```

Environment: `GFN_BROWSER=<name|path|flatpak-id>` overrides detection.

Shortcuts in the window: **F11** fullscreen, **Ctrl+R** reload,
**Alt+Left** back, **Ctrl+W** quit (Chromium-family). Firefox kiosk:
**F11** or **Alt+F4** to leave.

## Changelog

- **v1.1.1** — Opera fix: Opera ignores Chromium's `--app=` switch, so
  v1.1.0 opened Opera's start page instead of GeForce NOW. Opera now
  gets kiosk mode + positional URL + dedicated `profile-opera` with
  startup prefs pre-seeded. Firefox dedicated profile is likewise
  pre-seeded (homepage = GeForce NOW, welcome/first-run off, `-url`).
  `.desktop` Exec parsing now ignores `[Desktop Action]` sections.

- **v1.1.0** — uses your default browser (xdg-settings → xdg-mime →
  $BROWSER → fallback scan); Firefox-family dedicated profile + kiosk;
  plain open for other browsers; .deb no longer depends on Chromium
  (only `xdg-utils`); Tauri experiment moved to `tauri-experiment` branch.
- **v1.0.0** — Rust launcher, Chromium-family only, .deb pulled in Chromium.

## Known limits

- Streaming depends on your default browser's WebRTC/H.264 support.
- Old hardware: expect 720p60 to be the sensible target; wired/5 GHz
  networking recommended.
- Linux x86_64 only. Unofficial; NVIDIA's own client is separate.

## Licence

MIT. GeForce NOW is a trademark of NVIDIA Corporation.

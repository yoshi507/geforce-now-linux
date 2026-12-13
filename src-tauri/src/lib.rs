//! GeForce NOW Linux v2 — the Rust app does the work itself.
//!
//! v1 was a launcher that depended on an installed Chrome/Chromium/Brave.
//! v2 is a self-contained Tauri v2 application: the Rust binary embeds a
//! WebKitGTK webview (system library on Linux, bundled into the AppImage),
//! loads https://play.geforcenow.com fullscreen, keeps a persistent
//! session/data directory, answers media/pointer-lock permission requests,
//! and provides native fullscreen/reload/quit shortcuts. No installed
//! browser is required and no Electron/Chromium is bundled.
//!
//! Honest caveat: whether a game actually streams depends on the distro's
//! WebKitGTK build having working WebRTC + H.264 (GStreamer). Many distro
//! builds ship WebRTC disabled/incomplete. `--probe` prints what the
//! embedded webview on *this* machine actually supports so that is
//! measurable instead of guessed. See README.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::exit;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

const DEFAULT_URL: &str = "https://play.geforcenow.com";
const APP_ID: &str = "geforce-now-linux";
/// Chrome UA so GeForce NOW serves its web client to the embedded webview
/// instead of an "unsupported browser" page. The engine underneath is
/// WebKitGTK; this only changes what the site decides to serve.
const LINUX_CHROME_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// Windows Chrome UA, only with --spoof-windows. Some GeForce NOW settings
/// (e.g. keyboard layout) are hidden from Linux user agents.
const WINDOWS_CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
struct Options {
    url: String,
    fullscreen: bool,
    spoof_windows: bool,
    probe: bool,
    reset_profile: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            url: DEFAULT_URL.to_string(),
            fullscreen: true,
            spoof_windows: false,
            probe: false,
            reset_profile: false,
        }
    }
}

fn print_help() {
    println!(
        "\
GeForce NOW Linux {version} — self-contained Rust app for GeForce NOW web
(Tauri v2 + embedded WebKitGTK webview; no installed browser needed)

Usage: geforce-now-linux [options]

Options:
  --fullscreen     Start fullscreen (default)
  --windowed       Start in a normal window
  --url <url>      URL to open (default: {DEFAULT_URL})
  --spoof-windows  Present as Windows Chrome (unlocks some GFN settings
                   hidden from Linux, e.g. keyboard layout)
  --probe          Load the page, print a JSON diagnostics report of what
                   the embedded webview supports (WebRTC, mediaDevices,
                   gamepad, H.264, pointer lock), then exit
  --reset-profile  Move the saved session aside (kept as a backup) so the
                   next launch starts logged out
  -h, --help       This help
  -V, --version    Version

Shortcuts: F11 fullscreen, Ctrl+R reload, Ctrl+Q quit.
Session data: ~/.local/share/geforce-now-linux/webview
Unofficial app, not affiliated with NVIDIA.",
        version = env!("CARGO_PKG_VERSION")
    );
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "--fullscreen" => opts.fullscreen = true,
            "--windowed" => opts.fullscreen = false,
            "--spoof-windows" => opts.spoof_windows = true,
            "--probe" => opts.probe = true,
            "--reset-profile" => opts.reset_profile = true,
            "--url" => {
                i += 1;
                opts.url = args
                    .get(i)
                    .cloned()
                    .ok_or_else(|| "--url needs a value".to_string())?;
            }
            other if other.starts_with("--url=") => {
                opts.url = other["--url=".len()..].to_string();
            }
            other => return Err(format!("unknown option: {other} (try --help)")),
        }
        i += 1;
    }
    if !(opts.url.starts_with("https://") || opts.url.starts_with("http://")) {
        return Err(format!(
            "--url must start with http:// or https://: {}",
            opts.url
        ));
    }
    Ok(opts)
}

/// Persistent webview data (cookies/localStorage/cache = the login session).
/// Deliberately separate from v1's Chromium profile, which WebKit cannot
/// read — v2 users sign in once more, then stay signed in.
fn data_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join(APP_ID).join("webview");
        }
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".local/share")
        .join(APP_ID)
        .join("webview")
}

fn reset_profile() {
    let dir = data_dir();
    if dir.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = dir.with_file_name(format!("webview-backup-{stamp}"));
        match fs::rename(&dir, &backup) {
            Ok(()) => println!(
                "Session moved aside to {} (next launch starts logged out).",
                backup.display()
            ),
            Err(e) => {
                eprintln!("geforce-now-linux: could not reset profile: {e}");
                exit(1);
            }
        }
    } else {
        println!("No session at {} — nothing to reset.", dir.display());
    }
}

/// JS evaluated in the page for `--probe`. Returns a JSON string describing
/// exactly the APIs GeForce NOW streaming needs, on this machine's webview.
const PROBE_JS: &str = r#"
(() => {
  const v = document.createElement('video');
  let rtcCodecs = null;
  try {
    if (window.RTCRtpReceiver && RTCRtpReceiver.getCapabilities) {
      rtcCodecs = RTCRtpReceiver.getCapabilities('video').codecs.map(c => c.mimeType);
    }
  } catch (e) { rtcCodecs = 'error: ' + e; }
  return JSON.stringify({
    href: location.href,
    title: document.title,
    bodyTextStart: (document.body ? document.body.innerText : '').slice(0, 300),
    bodyHtmlLength: document.body ? document.body.innerHTML.length : 0,
    readyState: document.readyState,
    pageErrors: (window.__gfnErrors || []).slice(0, 10),
    userAgent: navigator.userAgent,
    rtcPeerConnection: typeof RTCPeerConnection,
    mediaDevices: typeof navigator.mediaDevices,
    getUserMedia: !!(navigator.mediaDevices && navigator.mediaDevices.getUserMedia),
    getGamepads: typeof navigator.getGamepads,
    pointerLock: typeof document.body.requestPointerLock,
    mediaSource: typeof MediaSource,
    encryptedMedia: typeof navigator.requestMediaKeySystemAccess,
    h264CanPlayType: v.canPlayType('video/mp4; codecs="avc1.42E01E"'),
    vp9CanPlayType: v.canPlayType('video/webm; codecs="vp9"'),
    opusCanPlayType: v.canPlayType('audio/ogg; codecs="opus"'),
    rtcVideoCodecs: rtcCodecs,
    webgl: (() => { try { return !!document.createElement('canvas').getContext('webgl2'); } catch(e) { return false; } })()
  });
})()
"#;

/// Captures page console errors so `--probe` can report why the GeForce
/// NOW SPA did or did not render, instead of just showing a splash screen.
const INIT_SCRIPT: &str = r#"
window.__gfnErrors = [];
(() => {
  const push = (kind, msg) => { if (window.__gfnErrors.length < 20) window.__gfnErrors.push(kind + ': ' + String(msg).slice(0, 300)); };
  const origError = console.error.bind(console);
  console.error = (...a) => { push('console.error', a.join(' ')); origError(...a); };
  window.addEventListener('error', e => push('error', e.message));
  window.addEventListener('unhandledrejection', e => push('unhandledrejection', e.reason && e.reason.message || e.reason));
})();
"#;

/// Turn on everything streaming needs in the embedded WebKitGTK webview and
/// answer its permission requests from Rust. Only GeForce NOW / NVIDIA
/// pages get media permissions auto-allowed; anything else is denied.
#[cfg(target_os = "linux")]
fn configure_webkit(window: &tauri::WebviewWindow) {
    use webkit2gtk::{PermissionRequestExt, SettingsExt, WebViewExt};

    let _ = window.with_webview(|webview| {
        let wv = webview.inner();
        if let Some(settings) = wv.settings() {
            settings.set_enable_media_stream(true);
            settings.set_enable_webrtc(true);
            settings.set_enable_mediasource(true);
            settings.set_enable_encrypted_media(true);
            settings.set_enable_media(true);
            settings.set_enable_media_capabilities(true);
            settings.set_enable_fullscreen(true);
            settings.set_media_playback_requires_user_gesture(false);
            settings.set_javascript_can_access_clipboard(true);
            settings.set_enable_page_cache(true);
            settings
                .set_hardware_acceleration_policy(webkit2gtk::HardwareAccelerationPolicy::Always);
        }
        wv.connect_permission_request(|wv, request| {
            let uri = wv.uri().unwrap_or_default();
            let trusted = uri.contains("geforcenow.com") || uri.contains("nvidia.com");
            if trusted {
                request.allow();
            } else {
                request.deny();
            }
            true
        });
    });
}

#[cfg(not(target_os = "linux"))]
fn configure_webkit(_window: &tauri::WebviewWindow) {}

pub fn run() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return;
    }
    if raw_args.iter().any(|a| a == "-V" || a == "--version") {
        println!("geforce-now-linux {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let opts = match parse_args(&raw_args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("geforce-now-linux: {e}");
            exit(2);
        }
    };
    if opts.reset_profile {
        reset_profile();
        return;
    }

    let dir = data_dir();
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!(
            "geforce-now-linux: could not create data directory {}: {e}",
            dir.display()
        );
        exit(1);
    }

    let probe_done = Arc::new(AtomicBool::new(false));
    let opts_for_setup = opts.clone();

    tauri::Builder::default()
        .setup(move |app| {
            let opts = opts_for_setup.clone();
            let url: tauri::Url = opts.url.parse().expect("validated URL");
            let ua = if opts.spoof_windows {
                WINDOWS_CHROME_UA
            } else {
                LINUX_CHROME_UA
            };

            // Minimal native menu: fullscreen / reload / quit, with the
            // shortcuts handled by Rust, not by the web page.
            let fullscreen_item =
                MenuItem::with_id(app, "fullscreen", "Fullscreen", true, Some("F11"))?;
            let reload_item =
                MenuItem::with_id(app, "reload", "Reload", true, Some("CmdOrCtrl+R"))?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, Some("CmdOrCtrl+Q"))?;
            let app_menu = Submenu::with_items(
                app,
                "GeForce NOW",
                true,
                &[
                    &fullscreen_item,
                    &reload_item,
                    &PredefinedMenuItem::separator(app)?,
                    &quit_item,
                ],
            )?;
            let menu = Menu::with_items(app, &[&app_menu])?;
            app.set_menu(menu)?;

            let probe_done = probe_done.clone();
            let probe = opts.probe;
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("GeForce NOW")
                .inner_size(1280.0, 720.0)
                .fullscreen(opts.fullscreen && !opts.probe)
                .user_agent(ua)
                .initialization_script(INIT_SCRIPT)
                .data_directory(dir.clone())
                .on_page_load(move |window, payload| {
                    eprintln!(
                        "geforce-now-linux: page load {:?} {}",
                        payload.event(),
                        payload.url()
                    );
                    if probe
                        && matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
                        && !probe_done.swap(true, Ordering::SeqCst)
                    {
                        // Give the SPA a few seconds to render, then ask the
                        // page itself what it can do and exit with the answer.
                        let window = window.clone();
                        std::thread::spawn(move || {
                            let delay = std::env::var("GFN_PROBE_DELAY_SECS")
                                .ok()
                                .and_then(|v| v.parse::<u64>().ok())
                                .unwrap_or(8);
                            std::thread::sleep(std::time::Duration::from_secs(delay));
                            run_probe(&window);
                        });
                    }
                })
                .build()?;

            configure_webkit(&window);
            Ok(())
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "fullscreen" => {
                if let Some(window) = app.get_webview_window("main") {
                    let is_full = window.is_fullscreen().unwrap_or(false);
                    let _ = window.set_fullscreen(!is_full);
                }
            }
            "reload" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.eval("location.reload()");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running GeForce NOW Linux");
}

/// `--probe`: evaluate PROBE_JS in the loaded page via WebKitGTK directly,
/// print the JSON it returns, and exit. This is the evidence for what the
/// embedded webview on this machine can actually do.
#[cfg(target_os = "linux")]
fn run_probe(window: &tauri::WebviewWindow) {
    use javascriptcore::ValueExt;
    use webkit2gtk::WebViewExt;
    let app = window.app_handle().clone();
    let result = window.with_webview(move |webview| {
        let wv = webview.inner();
        wv.evaluate_javascript(
            PROBE_JS,
            None,
            None,
            None::<&gtk::gio::Cancellable>,
            move |res| {
                match res {
                    Ok(value) => {
                        let text = value
                            .to_json(0)
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| "\"<unserialisable>\"".to_string());
                        // value is a JSON string containing JSON; unwrap one level.
                        let inner: String =
                            serde_json::from_str(&text).unwrap_or_else(|_| text.clone());
                        println!("GFN_PROBE {inner}");
                    }
                    Err(e) => println!("GFN_PROBE_ERROR {e}"),
                }
                app.exit(0);
            },
        );
    });
    if result.is_err() {
        println!("GFN_PROBE_ERROR with_webview failed");
        window.app_handle().exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn run_probe(window: &tauri::WebviewWindow) {
    println!("GFN_PROBE_ERROR probe is Linux-only");
    window.app_handle().exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_fullscreen_gfn() {
        let opts = parse_args(&[]).unwrap();
        assert_eq!(opts.url, DEFAULT_URL);
        assert!(opts.fullscreen);
        assert!(!opts.probe);
    }

    #[test]
    fn windowed_probe_and_spoof() {
        let opts = parse_args(&[
            "--windowed".into(),
            "--probe".into(),
            "--spoof-windows".into(),
        ])
        .unwrap();
        assert!(!opts.fullscreen);
        assert!(opts.probe);
        assert!(opts.spoof_windows);
    }

    #[test]
    fn url_forms_and_bad_input() {
        assert_eq!(
            parse_args(&["--url=https://example.com".into()])
                .unwrap()
                .url,
            "https://example.com"
        );
        assert_eq!(
            parse_args(&["--url".into(), "https://example.com".into()])
                .unwrap()
                .url,
            "https://example.com"
        );
        assert!(parse_args(&["--nope".into()]).is_err());
        assert!(parse_args(&["--url".into()]).is_err());
        assert!(parse_args(&["--url".into(), "ftp://x".into()]).is_err());
        // v1's browser-dependency flags are gone.
        assert!(parse_args(&["--browser".into(), "chromium".into()]).is_err());
        assert!(parse_args(&["--check".into()]).is_err());
    }

    #[test]
    fn data_dir_is_persistent_session_path() {
        let dir = data_dir();
        assert!(dir.ends_with("geforce-now-linux/webview"), "{dir:?}");
    }
}

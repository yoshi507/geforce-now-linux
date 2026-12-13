//! GeForce NOW Linux — a tiny Rust launcher for https://play.geforcenow.com
//!
//! Why not Tauri/WebKitGTK? GeForce NOW web streaming needs WebRTC with
//! H.264 decode, the Gamepad API and pointer lock. Chromium-based browsers
//! are NVIDIA's supported web route and do all of that well; WebKitGTK
//! builds frequently ship with WebRTC disabled or incomplete and codec
//! support depends on distro GStreamer plugins. So this launcher finds an
//! installed Chromium-based browser and opens GeForce NOW in a dedicated
//! app window with its own persistent profile (login survives restarts),
//! fullscreen by default. No Electron, no bundled browser: the binary is
//! a few hundred KB and the browser you already have does the streaming.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const DEFAULT_URL: &str = "https://play.geforcenow.com";
const APP_ID: &str = "geforce-now-linux";
/// Windows Chrome UA, only used with --spoof-windows. Some GeForce NOW
/// settings (e.g. keyboard layout) are hidden from Linux user agents.
const WINDOWS_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const BROWSER_CANDIDATES: &[&str] = &[
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "brave-browser",
    "brave",
    "microsoft-edge-stable",
    "microsoft-edge",
    "vivaldi-stable",
    "vivaldi",
    "opera",
    "ungoogled-chromium",
    "thorium-browser",
    "thorium",
];

/// Flatpak app ids for Chromium-based browsers, tried after PATH lookup.
const FLATPAK_CANDIDATES: &[&str] = &[
    "com.google.Chrome",
    "org.chromium.Chromium",
    "com.brave.Browser",
    "com.microsoft.Edge",
];

#[derive(Debug, Clone, PartialEq)]
enum Browser {
    /// Direct executable path.
    Exe(PathBuf),
    /// `flatpak run <app-id> -- <args>`
    Flatpak(String),
}

impl Browser {
    fn describe(&self) -> String {
        match self {
            Browser::Exe(p) => p.display().to_string(),
            Browser::Flatpak(id) => format!("flatpak run {id}"),
        }
    }

    fn command(&self) -> Command {
        match self {
            Browser::Exe(p) => Command::new(p),
            Browser::Flatpak(id) => {
                let mut c = Command::new("flatpak");
                c.args(["run", id, "--"]);
                c
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum WindowMode {
    Fullscreen,
    Windowed,
    Kiosk,
}

#[derive(Debug)]
struct Options {
    url: String,
    browser: Option<String>,
    profile: Option<PathBuf>,
    mode: WindowMode,
    spoof_windows: bool,
    check: bool,
    dry_run: bool,
    reset_profile: bool,
    extra_args: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            url: DEFAULT_URL.to_string(),
            browser: None,
            profile: None,
            mode: WindowMode::Fullscreen,
            spoof_windows: false,
            check: false,
            dry_run: false,
            reset_profile: false,
            extra_args: Vec::new(),
        }
    }
}

fn print_help() {
    println!(
        "\
GeForce NOW Linux {version} — tiny Rust launcher for GeForce NOW web

Usage: geforce-now-linux [options] [-- <extra browser args>]

Options:
  --fullscreen        Start fullscreen (default)
  --windowed          Start in a normal window
  --kiosk             Kiosk mode (fullscreen, no browser UI at all)
  --browser <path>    Chromium-based browser to use
                      (or set GFN_BROWSER)
  --profile <dir>     Profile directory for the persistent login session
                      (default: ~/.local/share/geforce-now-linux/profile)
  --url <url>         URL to open (default: {DEFAULT_URL})
  --spoof-windows     Present as Windows Chrome (unlocks some GFN settings
                      hidden from Linux, e.g. keyboard layout)
  --check             Print detected browser, profile and command, then exit
  --dry-run           Print the command that would run, then exit
  --reset-profile     Move the saved profile aside (kept as a backup) so
                      the next launch starts logged out
  -h, --help          This help
  -V, --version       Version

Shortcuts in the window: F11 fullscreen, Ctrl+R reload, Alt+Left back,
Ctrl+W quit. Gamepads and pointer lock work through the browser.

Requires a Chromium-based browser (Chrome, Chromium, Brave, Edge...).
Unofficial launcher, not affiliated with NVIDIA.",
        version = env!("CARGO_PKG_VERSION")
    );
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let mut take_value = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--fullscreen" => opts.mode = WindowMode::Fullscreen,
            "--windowed" => opts.mode = WindowMode::Windowed,
            "--kiosk" => opts.mode = WindowMode::Kiosk,
            "--spoof-windows" => opts.spoof_windows = true,
            "--check" => opts.check = true,
            "--dry-run" => opts.dry_run = true,
            "--reset-profile" => opts.reset_profile = true,
            "--browser" => opts.browser = Some(take_value("--browser")?),
            "--profile" => opts.profile = Some(PathBuf::from(take_value("--profile")?)),
            "--url" => opts.url = take_value("--url")?,
            "--" => {
                opts.extra_args.extend_from_slice(&args[i + 1..]);
                break;
            }
            other if other.starts_with("--browser=") => {
                opts.browser = Some(other["--browser=".len()..].to_string());
            }
            other if other.starts_with("--profile=") => {
                opts.profile = Some(PathBuf::from(&other["--profile=".len()..]));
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

fn which(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let p = PathBuf::from(name);
        return is_executable(&p).then_some(p);
    }
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn flatpak_installed(app_id: &str) -> bool {
    Command::new("flatpak")
        .args(["info", app_id])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn find_browser(explicit: Option<&str>) -> Option<Browser> {
    if let Some(b) = explicit {
        return which(b).map(Browser::Exe);
    }
    if let Ok(b) = env::var("GFN_BROWSER") {
        if !b.is_empty() {
            if let Some(p) = which(&b) {
                return Some(Browser::Exe(p));
            }
        }
    }
    for name in BROWSER_CANDIDATES {
        if let Some(p) = which(name) {
            return Some(Browser::Exe(p));
        }
    }
    if which("flatpak").is_some() {
        for id in FLATPAK_CANDIDATES {
            if flatpak_installed(id) {
                return Some(Browser::Flatpak(id.to_string()));
            }
        }
    }
    None
}

fn default_profile_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join(APP_ID).join("profile");
        }
    }
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".local/share")
        .join(APP_ID)
        .join("profile")
}

fn browser_args(opts: &Options, profile: &Path) -> Vec<String> {
    let mut args = vec![
        format!("--app={}", opts.url),
        format!("--user-data-dir={}", profile.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        // Streaming-friendly defaults. Unknown flags are ignored by
        // Chromium, so these are safe across versions.
        "--enable-gpu-rasterization".to_string(),
        "--enable-zero-copy".to_string(),
        "--disable-features=Translate,MediaRouter".to_string(),
        // Let the game capture the mouse without extra prompts.
        "--autoplay-policy=no-user-gesture-required".to_string(),
    ];
    match opts.mode {
        WindowMode::Fullscreen => args.push("--start-fullscreen".to_string()),
        WindowMode::Kiosk => args.push("--kiosk".to_string()),
        WindowMode::Windowed => args.push("--start-maximized".to_string()),
    }
    if opts.spoof_windows {
        args.push(format!("--user-agent={WINDOWS_UA}"));
        // Client hints would otherwise still report Linux.
        args.push("--disable-features=UserAgentClientHint".to_string());
    }
    args.extend(opts.extra_args.iter().cloned());
    args
}

fn shell_escape(s: &str) -> String {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn command_line(browser: &Browser, args: &[String]) -> String {
    let mut parts: Vec<String> = match browser {
        Browser::Exe(p) => vec![shell_escape(&p.display().to_string())],
        Browser::Flatpak(id) => vec![
            "flatpak".to_string(),
            "run".to_string(),
            id.clone(),
            "--".to_string(),
        ],
    };
    parts.extend(args.iter().map(|a| shell_escape(a)));
    parts.join(" ")
}

fn browser_version(browser: &Browser) -> Option<String> {
    let out = browser.command().arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Show an error somewhere the user will see it even when launched from a
/// desktop icon (no terminal attached).
fn report_error(message: &str) {
    eprintln!("geforce-now-linux: {message}");
    for (tool, args) in [
        (
            "zenity",
            vec!["--error", "--title=GeForce NOW Linux", "--text"],
        ),
        ("kdialog", vec!["--error"]),
        ("notify-send", vec!["GeForce NOW Linux"]),
    ] {
        if which(tool).is_some() {
            let _ = Command::new(tool).args(&args).arg(message).status();
            return;
        }
    }
}

fn main() {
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

    let profile = opts.profile.clone().unwrap_or_else(default_profile_dir);

    if opts.reset_profile {
        if profile.exists() {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let backup = profile.with_file_name(format!("profile-backup-{stamp}"));
            match fs::rename(&profile, &backup) {
                Ok(()) => println!(
                    "Profile moved aside to {} (next launch starts logged out).",
                    backup.display()
                ),
                Err(e) => {
                    report_error(&format!("could not reset profile: {e}"));
                    exit(1);
                }
            }
        } else {
            println!("No profile at {} — nothing to reset.", profile.display());
        }
        return;
    }

    let browser = match find_browser(opts.browser.as_deref()) {
        Some(b) => b,
        None => {
            report_error(
                "No Chromium-based browser found. GeForce NOW web needs Chrome, \
                 Chromium, Brave or Edge for WebRTC streaming.\n\n\
                 Install one, e.g.:\n  sudo apt install chromium\n\
                 or download Chrome from https://www.google.com/chrome/\n\n\
                 Then launch GeForce NOW Linux again.",
            );
            exit(1);
        }
    };

    let args = browser_args(&opts, &profile);

    if opts.check || opts.dry_run {
        println!("Browser : {}", browser.describe());
        if let Some(v) = browser_version(&browser) {
            println!("Version : {v}");
        }
        println!("Profile : {}", profile.display());
        println!("URL     : {}", opts.url);
        println!("Command : {}", command_line(&browser, &args));
        return;
    }

    if let Err(e) = fs::create_dir_all(&profile) {
        report_error(&format!(
            "could not create profile directory {}: {e}",
            profile.display()
        ));
        exit(1);
    }

    let mut cmd = browser.command();
    cmd.args(args.iter().map(OsString::from));
    match cmd.status() {
        Ok(status) => exit(status.code().unwrap_or(0)),
        Err(e) => {
            report_error(&format!("failed to launch {}: {e}", browser.describe()));
            exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_fullscreen_gfn() {
        let opts = parse_args(&[]).unwrap();
        assert_eq!(opts.url, DEFAULT_URL);
        assert_eq!(opts.mode, WindowMode::Fullscreen);
        let args = browser_args(&opts, Path::new("/tmp/profile"));
        assert!(args.contains(&format!("--app={DEFAULT_URL}")));
        assert!(args.contains(&"--user-data-dir=/tmp/profile".to_string()));
        assert!(args.contains(&"--start-fullscreen".to_string()));
    }

    #[test]
    fn windowed_and_kiosk_modes() {
        let opts = parse_args(&["--windowed".into()]).unwrap();
        let args = browser_args(&opts, Path::new("/tmp/p"));
        assert!(args.contains(&"--start-maximized".to_string()));
        assert!(!args.contains(&"--start-fullscreen".to_string()));

        let opts = parse_args(&["--kiosk".into()]).unwrap();
        let args = browser_args(&opts, Path::new("/tmp/p"));
        assert!(args.contains(&"--kiosk".to_string()));
    }

    #[test]
    fn spoof_windows_sets_ua_and_disables_client_hints() {
        let opts = parse_args(&["--spoof-windows".into()]).unwrap();
        let args = browser_args(&opts, Path::new("/tmp/p"));
        assert!(args
            .iter()
            .any(|a| a.starts_with("--user-agent=Mozilla/5.0 (Windows")));
        assert!(args.contains(&"--disable-features=UserAgentClientHint".to_string()));
    }

    #[test]
    fn extra_args_pass_through() {
        let opts = parse_args(&[
            "--windowed".into(),
            "--".into(),
            "--headless=new".into(),
            "--dump-dom".into(),
        ])
        .unwrap();
        assert_eq!(opts.extra_args, vec!["--headless=new", "--dump-dom"]);
        let args = browser_args(&opts, Path::new("/tmp/p"));
        assert_eq!(args.last().unwrap(), "--dump-dom");
    }

    #[test]
    fn equals_style_and_bad_input() {
        let opts = parse_args(&["--url=https://example.com".into()]).unwrap();
        assert_eq!(opts.url, "https://example.com");
        assert!(parse_args(&["--nope".into()]).is_err());
        assert!(parse_args(&["--browser".into()]).is_err());
        assert!(parse_args(&["--url".into(), "ftp://x".into()]).is_err());
    }

    #[test]
    fn shell_escape_quotes_spaces() {
        assert_eq!(shell_escape("--app=https://x"), "--app=https://x");
        assert_eq!(shell_escape("a b"), "'a b'");
    }
}

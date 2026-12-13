//! GeForce NOW Linux — a tiny Rust launcher for https://play.geforcenow.com
//!
//! v1.1.0: uses your **default browser**, whatever it is — no Chromium
//! dependency. Detection order: `--browser` / `GFN_BROWSER`, then
//! `xdg-settings get default-web-browser`, then
//! `xdg-mime query default x-scheme-handler/https`, then `$BROWSER`,
//! then a scan of well-known browsers on PATH / Flatpak.
//!
//! - Chromium-family default (Chrome/Chromium/Brave/Edge/…): dedicated
//!   app window (`--app=`) with its own persistent profile, fullscreen.
//! - Opera default: Opera ignores Chromium's `--app=` switch, so it got
//!   no URL at all and opened its start page (v1.1.0 bug). Opera gets
//!   kiosk mode + the URL as a positional argument + its own profile,
//!   with startup prefs pre-seeded to GeForce NOW.
//! - Firefox-family default (Firefox/LibreWolf/Waterfox/…): dedicated
//!   profile directory (your normal Firefox profile is untouched),
//!   kiosk mode for fullscreen.
//! - Anything else: plain open of the URL in that browser.
//!
//! Why not a self-contained Tauri/WebKitGTK app? That was tried (see the
//! `tauri-experiment` branch): stock WebKitGTK ships with WebRTC
//! disabled/incomplete, GeForce NOW's page crashes on the NVIDIA splash
//! (`RTCPeerConnection` is undefined) and never reaches login. Streaming
//! needs a real browser engine with WebRTC + H.264 — so this launcher
//! uses the browser you already chose as your default. No Electron, no
//! bundled browser, no browser dependency in the .deb.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{exit, Command, Stdio};

const DEFAULT_URL: &str = "https://play.geforcenow.com";
const APP_ID: &str = "geforce-now-linux";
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
    "opera-stable",
    "opera-beta",
    "opera-developer",
    "ungoogled-chromium",
    "thorium-browser",
    "thorium",
    "firefox",
    "firefox-esr",
    "librewolf",
    "waterfox",
];

const FLATPAK_CANDIDATES: &[&str] = &[
    "com.google.Chrome",
    "org.chromium.Chromium",
    "com.brave.Browser",
    "com.microsoft.Edge",
    "com.opera.Opera",
    "org.mozilla.firefox",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowserKind {
    Chromium,
    Opera,
    Firefox,
    Other,
}

impl BrowserKind {
    fn label(self) -> &'static str {
        match self {
            BrowserKind::Chromium => "Chromium-family (dedicated app window + profile)",
            BrowserKind::Opera => {
                "Opera (kiosk app window + dedicated profile; Opera ignores --app=)"
            }
            BrowserKind::Firefox => "Firefox-family (dedicated profile)",
            BrowserKind::Other => "other (plain open)",
        }
    }
}

fn classify(name: &str) -> BrowserKind {
    let n = name.to_ascii_lowercase();
    const FIREFOX: &[&str] = &[
        "firefox",
        "librewolf",
        "waterfox",
        "floorp",
        "zen-browser",
        "mozilla",
    ];
    const CHROMIUM: &[&str] = &[
        "chrome",
        "chromium",
        "brave",
        "microsoft-edge",
        "msedge",
        "vivaldi",
        "thorium",
        "ungoogled",
        "yandex",
    ];
    if n.contains("opera") {
        // Opera is Chromium-based but ignores --app= (see browser_args),
        // so it must not fall into the generic Chromium path.
        BrowserKind::Opera
    } else if FIREFOX.iter().any(|k| n.contains(k)) {
        BrowserKind::Firefox
    } else if CHROMIUM.iter().any(|k| n.contains(k)) {
        BrowserKind::Chromium
    } else {
        BrowserKind::Other
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Launch {
    Exe { path: PathBuf, prefix: Vec<String> },
    Flatpak(String),
}

#[derive(Debug, Clone)]
struct Browser {
    launch: Launch,
    kind: BrowserKind,
    source: String,
}

impl Browser {
    fn describe(&self) -> String {
        match &self.launch {
            Launch::Exe { path, prefix } => {
                if prefix.is_empty() {
                    path.display().to_string()
                } else {
                    format!("{} {}", path.display(), prefix.join(" "))
                }
            }
            Launch::Flatpak(id) => format!("flatpak run {id}"),
        }
    }
    fn command(&self) -> Command {
        match &self.launch {
            Launch::Exe { path, prefix } => {
                let mut c = Command::new(path);
                c.args(prefix);
                c
            }
            Launch::Flatpak(id) => {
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

Opens play.geforcenow.com in your DEFAULT browser (detected via
xdg-settings / xdg-mime / $BROWSER). No Chromium dependency.

Usage: geforce-now-linux [options] [-- <extra browser args>]

Options:
  --fullscreen        Start fullscreen (default; Firefox: kiosk mode)
  --windowed          Start in a normal window
  --kiosk             Kiosk mode (fullscreen, no browser UI at all)
  --browser <name>    Browser to use instead of the default
                      (name, path, or Flatpak app id; or set GFN_BROWSER)
  --profile <dir>     Profile directory for the persistent login session
                      (default: ~/.local/share/geforce-now-linux/profile,
                       Firefox uses profile-firefox alongside it)
  --url <url>         URL to open (default: {DEFAULT_URL})
  --spoof-windows     Present as Windows Chrome (unlocks some GFN settings
                      hidden from Linux, e.g. keyboard layout)
  --check             Print detected default browser, profile and the
                      exact command that would run, then exit
  --dry-run           Same as --check
  --reset-profile     Move the saved profiles aside (kept as backups) so
                      the next launch starts logged out
  -h, --help          This help
  -V, --version       Version

Chromium-family defaults get a dedicated app window + profile;
Opera gets a kiosk app window + dedicated profile (Opera ignores
Chromium's --app= switch); Firefox-family defaults get a dedicated
profile (your normal profile is untouched); any other default
browser just opens the URL.
Streaming needs WebRTC + H.264 in that browser — Chrome/Chromium/
Brave/Edge/Firefox all qualify. Unofficial, not affiliated with NVIDIA.",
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
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn capture(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Split a desktop-entry Exec value into tokens, honouring double quotes
/// and dropping field codes (%u, %U, %f, …).
fn parse_exec(exec: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut chars = exec.chars().peekable();
    let mut in_quotes = false;
    let mut has_token = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token || !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            _ => cur.push(c),
        }
    }
    if has_token || !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
        .into_iter()
        .filter(|t| !(t.len() == 2 && t.starts_with('%') && "uUfFick".contains(&t[1..])))
        .map(|t| t.replace("%%", "%"))
        .collect()
}

fn applications_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(xdg) = env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            dirs.push(PathBuf::from(xdg).join("applications"));
        }
    }
    if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(&home).join(".local/share/applications"));
        dirs.push(PathBuf::from(&home).join(".local/share/flatpak/exports/share/applications"));
    }
    let data_dirs =
        env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
    for d in data_dirs.split(':').filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d).join("applications"));
    }
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs
}

fn desktop_exec(desktop_id: &str) -> Option<Vec<String>> {
    let file_name = if desktop_id.ends_with(".desktop") {
        desktop_id.to_string()
    } else {
        format!("{desktop_id}.desktop")
    };
    for dir in applications_dirs() {
        if let Ok(text) = fs::read_to_string(dir.join(&file_name)) {
            if let Some(tokens) = desktop_entry_exec(&text) {
                return Some(tokens);
            }
        }
    }
    None
}

/// Exec from the [Desktop Entry] section only — never a
/// [Desktop Action …] Exec (e.g. "new private window"), which would
/// launch the wrong window type.
fn desktop_entry_exec(text: &str) -> Option<Vec<String>> {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry {
            if let Some(exec) = line.strip_prefix("Exec=") {
                let tokens = parse_exec(exec.trim());
                if !tokens.is_empty() {
                    return Some(tokens);
                }
            }
        }
    }
    None
}

fn browser_from_tokens(tokens: &[String], source: &str, hint: &str) -> Option<Browser> {
    let mut tokens: Vec<String> = tokens.to_vec();
    while tokens.len() > 1
        && (Path::new(&tokens[0])
            .file_name()
            .map(|n| n == "env")
            .unwrap_or(false)
            || (tokens[0].contains('=') && !tokens[0].starts_with('-') && !tokens[0].contains('/')))
    {
        tokens.remove(0);
    }
    let first = tokens.first()?.clone();
    let base = Path::new(&first)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| first.clone());
    if base == "flatpak" {
        let mut iter = tokens.iter().skip(1);
        if iter.next().map(|s| s.as_str()) == Some("run") {
            for tok in iter {
                if !tok.starts_with('-') {
                    let id = tok.clone();
                    return Some(Browser {
                        kind: classify(&format!("{id} {hint}")),
                        launch: Launch::Flatpak(id),
                        source: source.to_string(),
                    });
                }
            }
        }
        return None;
    }
    let path = which(&first)?;
    Some(Browser {
        kind: classify(&format!("{base} {hint}")),
        launch: Launch::Exe {
            path,
            prefix: tokens[1..].to_vec(),
        },
        source: source.to_string(),
    })
}

fn browser_from_desktop_id(id: &str, source: &str) -> Option<Browser> {
    browser_from_tokens(&desktop_exec(id)?, source, id)
}

fn browser_from_explicit(value: &str, source: &str) -> Option<Browser> {
    if let Some(p) = which(value) {
        return Some(Browser {
            kind: classify(value),
            launch: Launch::Exe {
                path: p,
                prefix: Vec::new(),
            },
            source: source.to_string(),
        });
    }
    if let Some(b) = browser_from_desktop_id(value, source) {
        return Some(b);
    }
    if value.contains('.') && which("flatpak").is_some() && flatpak_installed(value) {
        return Some(Browser {
            kind: classify(value),
            launch: Launch::Flatpak(value.to_string()),
            source: source.to_string(),
        });
    }
    None
}

fn browser_from_browser_env(value: &str) -> Option<Browser> {
    for entry in value.split(':').filter(|e| !e.trim().is_empty()) {
        let cleaned = entry.replace("%s", "").trim().to_string();
        if let Some(b) = browser_from_tokens(&parse_exec(&cleaned), "$BROWSER", &cleaned) {
            return Some(b);
        }
    }
    None
}

fn find_browser(explicit: Option<&str>) -> Option<Browser> {
    if let Some(b) = explicit {
        return browser_from_explicit(b, "--browser");
    }
    if let Ok(b) = env::var("GFN_BROWSER") {
        if !b.is_empty() {
            if let Some(found) = browser_from_explicit(&b, "GFN_BROWSER") {
                return Some(found);
            }
        }
    }
    if let Some(id) = capture("xdg-settings", &["get", "default-web-browser"]) {
        if let Some(b) =
            browser_from_desktop_id(&id, &format!("default browser (xdg-settings: {id})"))
        {
            return Some(b);
        }
    }
    if let Some(id) = capture("xdg-mime", &["query", "default", "x-scheme-handler/https"]) {
        if let Some(b) = browser_from_desktop_id(&id, &format!("default browser (xdg-mime: {id})"))
        {
            return Some(b);
        }
    }
    if let Ok(b) = env::var("BROWSER") {
        if let Some(found) = browser_from_browser_env(&b) {
            return Some(found);
        }
    }
    for name in BROWSER_CANDIDATES {
        if let Some(p) = which(name) {
            return Some(Browser {
                kind: classify(name),
                launch: Launch::Exe {
                    path: p,
                    prefix: Vec::new(),
                },
                source: "fallback scan (no default browser found)".to_string(),
            });
        }
    }
    if which("flatpak").is_some() {
        for id in FLATPAK_CANDIDATES {
            if flatpak_installed(id) {
                return Some(Browser {
                    kind: classify(id),
                    launch: Launch::Flatpak(id.to_string()),
                    source: "fallback scan (no default browser found)".to_string(),
                });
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

fn profile_for(kind: BrowserKind, opts: &Options) -> PathBuf {
    if let Some(p) = &opts.profile {
        return p.clone();
    }
    let base = default_profile_dir();
    match kind {
        BrowserKind::Firefox => base.with_file_name("profile-firefox"),
        BrowserKind::Opera => base.with_file_name("profile-opera"),
        _ => base,
    }
}

fn browser_args(browser: &Browser, opts: &Options, profile: &Path) -> Vec<String> {
    let mut args = Vec::new();
    match browser.kind {
        BrowserKind::Chromium => {
            args.push(format!("--app={}", opts.url));
            args.push(format!("--user-data-dir={}", profile.display()));
            args.push("--no-first-run".to_string());
            args.push("--no-default-browser-check".to_string());
            args.push("--enable-gpu-rasterization".to_string());
            args.push("--enable-zero-copy".to_string());
            args.push("--disable-features=Translate,MediaRouter".to_string());
            args.push("--autoplay-policy=no-user-gesture-required".to_string());
            match opts.mode {
                WindowMode::Fullscreen => args.push("--start-fullscreen".to_string()),
                WindowMode::Kiosk => args.push("--kiosk".to_string()),
                WindowMode::Windowed => args.push("--start-maximized".to_string()),
            }
            if opts.spoof_windows {
                args.push(format!("--user-agent={WINDOWS_UA}"));
                args.push("--disable-features=UserAgentClientHint".to_string());
            }
        }
        BrowserKind::Opera => {
            // Opera ignores Chromium's --app= switch: v1.1.0 passed only
            // --app=<url> with no positional URL, so Opera opened its
            // start page. Kiosk mode gives the same app-like window (no
            // tabs/address bar) and the URL goes positional, which Opera
            // honours. --user-data-dir is supported by Opera on Linux.
            args.push(format!("--user-data-dir={}", profile.display()));
            args.push("--no-first-run".to_string());
            args.push("--no-default-browser-check".to_string());
            args.push("--disable-features=Translate,MediaRouter".to_string());
            args.push("--autoplay-policy=no-user-gesture-required".to_string());
            match opts.mode {
                WindowMode::Fullscreen | WindowMode::Kiosk => args.push("--kiosk".to_string()),
                WindowMode::Windowed => args.push("--start-maximized".to_string()),
            }
            if opts.spoof_windows {
                args.push(format!("--user-agent={WINDOWS_UA}"));
            }
            args.push(opts.url.clone());
        }
        BrowserKind::Firefox => {
            args.push("--no-remote".to_string());
            args.push("--profile".to_string());
            args.push(profile.display().to_string());
            match opts.mode {
                WindowMode::Fullscreen | WindowMode::Kiosk => args.push("--kiosk".to_string()),
                WindowMode::Windowed => {}
            }
            args.push("-url".to_string());
            args.push(opts.url.clone());
        }
        BrowserKind::Other => args.push(opts.url.clone()),
    }
    args.extend(opts.extra_args.iter().cloned());
    args
}

/// Pre-seed the dedicated Firefox profile on every launch so a fresh
/// profile opens GeForce NOW, not the welcome/start page (which in
/// kiosk mode hides the real tab). Dedicated profile, so rewriting
/// user.js wholesale is safe.
fn write_firefox_user_js(profile: &Path, opts: &Options) {
    let _ = fs::create_dir_all(profile);
    let mut js = format!(
        "user_pref(\"browser.startup.page\", 1);\n\
         user_pref(\"browser.startup.homepage\", \"{url}\");\n\
         user_pref(\"browser.startup.homepage_override.mstone\", \"ignore\");\n\
         user_pref(\"startup.homepage_welcome_url\", \"\");\n\
         user_pref(\"startup.homepage_welcome_url.additional\", \"\");\n\
         user_pref(\"browser.aboutwelcome.enabled\", false);\n\
         user_pref(\"browser.shell.checkDefaultBrowser\", false);\n\
         user_pref(\"datareporting.policy.dataSubmissionEnabled\", false);\n",
        url = opts.url
    );
    if opts.spoof_windows {
        js.push_str(&format!(
            "user_pref(\"general.useragent.override\", \"{WINDOWS_UA}\");\n"
        ));
    }
    let _ = fs::write(profile.join("user.js"), js);
}

/// Pre-seed Opera's dedicated profile: "First Run" sentinel suppresses
/// first-run UI; Preferences (only when absent, never clobber the
/// user's session/settings) makes startup open GeForce NOW instead of
/// the start page even if the positional URL is ever dropped.
fn seed_opera_profile(profile: &Path, opts: &Options) {
    let _ = fs::create_dir_all(profile.join("Default"));
    let first_run = profile.join("First Run");
    if !first_run.exists() {
        let _ = fs::write(&first_run, "");
    }
    let prefs = profile.join("Default").join("Preferences");
    if !prefs.exists() {
        let json = format!(
            "{{\"browser\":{{\"check_default_browser\":false}},\
             \"homepage\":\"{url}\",\"homepage_is_newtabpage\":false,\
             \"session\":{{\"restore_on_startup\":4,\"startup_urls\":[\"{url}\"]}}}}",
            url = opts.url
        );
        let _ = fs::write(&prefs, json);
    }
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
    let mut parts: Vec<String> = match &browser.launch {
        Launch::Exe { path, prefix } => {
            let mut v = vec![shell_escape(&path.display().to_string())];
            v.extend(prefix.iter().map(|a| shell_escape(a)));
            v
        }
        Launch::Flatpak(id) => vec!["flatpak".into(), "run".into(), id.clone(), "--".into()],
    };
    parts.extend(args.iter().map(|a| shell_escape(a)));
    parts.join(" ")
}

fn browser_version(browser: &Browser) -> Option<String> {
    if browser.kind == BrowserKind::Other {
        return None;
    }
    let out = browser.command().arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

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

fn reset_one_profile(profile: &Path) {
    if profile.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let name = profile
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "profile".into());
        let backup = profile.with_file_name(format!("{name}-backup-{stamp}"));
        match fs::rename(profile, &backup) {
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
    if opts.reset_profile {
        if let Some(p) = &opts.profile {
            reset_one_profile(p);
        } else {
            reset_one_profile(&default_profile_dir());
            reset_one_profile(&default_profile_dir().with_file_name("profile-firefox"));
            reset_one_profile(&default_profile_dir().with_file_name("profile-opera"));
        }
        return;
    }
    let browser = match find_browser(opts.browser.as_deref()) {
        Some(b) => b,
        None => {
            report_error(
                "No web browser found. GeForce NOW Linux opens \
                play.geforcenow.com in your default browser, but no default \
                could be determined and no known browser is installed.\n\n\
                Install any modern browser (Firefox, Chrome, Chromium, \
                Brave…) or set one as default, then launch again. \
                Streaming needs WebRTC + H.264.",
            );
            exit(1);
        }
    };
    let profile = profile_for(browser.kind, &opts);
    let args = browser_args(&browser, &opts, &profile);
    if opts.check || opts.dry_run {
        println!("Browser : {}", browser.describe());
        println!("Source  : {}", browser.source);
        println!("Kind    : {}", browser.kind.label());
        if let Some(v) = browser_version(&browser) {
            println!("Version : {v}");
        }
        if browser.kind != BrowserKind::Other {
            println!("Profile : {}", profile.display());
        }
        println!("URL     : {}", opts.url);
        println!("Command : {}", command_line(&browser, &args));
        return;
    }
    if browser.kind != BrowserKind::Other {
        if let Err(e) = fs::create_dir_all(&profile) {
            report_error(&format!(
                "could not create profile directory {}: {e}",
                profile.display()
            ));
            exit(1);
        }
        match browser.kind {
            BrowserKind::Firefox => write_firefox_user_js(&profile, &opts),
            BrowserKind::Opera => seed_opera_profile(&profile, &opts),
            _ => {}
        }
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

    fn fake_browser(kind: BrowserKind) -> Browser {
        Browser {
            launch: Launch::Exe {
                path: PathBuf::from("/usr/bin/browser"),
                prefix: Vec::new(),
            },
            kind,
            source: "test".to_string(),
        }
    }

    #[test]
    fn classify_browsers() {
        assert_eq!(classify("google-chrome-stable"), BrowserKind::Chromium);
        assert_eq!(classify("org.chromium.Chromium"), BrowserKind::Chromium);
        assert_eq!(classify("com.brave.Browser"), BrowserKind::Chromium);
        assert_eq!(classify("microsoft-edge"), BrowserKind::Chromium);
        assert_eq!(classify("firefox"), BrowserKind::Firefox);
        assert_eq!(classify("org.mozilla.firefox"), BrowserKind::Firefox);
        assert_eq!(classify("librewolf"), BrowserKind::Firefox);
        assert_eq!(classify("opera"), BrowserKind::Opera);
        assert_eq!(classify("opera-stable"), BrowserKind::Opera);
        assert_eq!(classify("opera.desktop"), BrowserKind::Opera);
        assert_eq!(classify("com.opera.Opera"), BrowserKind::Opera);
        assert_eq!(classify("epiphany"), BrowserKind::Other);
        assert_eq!(classify("qutebrowser"), BrowserKind::Other);
    }

    #[test]
    fn parse_exec_strips_field_codes_and_quotes() {
        assert_eq!(parse_exec("/usr/bin/firefox %u"), vec!["/usr/bin/firefox"]);
        assert_eq!(
            parse_exec("flatpak run --branch=stable org.mozilla.firefox %U"),
            vec!["flatpak", "run", "--branch=stable", "org.mozilla.firefox"]
        );
        assert_eq!(
            parse_exec("\"/opt/My Browser/chrome\" --flag=\"a b\" %U"),
            vec!["/opt/My Browser/chrome", "--flag=a b"]
        );
        assert_eq!(
            parse_exec("brave-browser-stable %U"),
            vec!["brave-browser-stable"]
        );
    }

    #[test]
    fn chromium_defaults_are_fullscreen_app_window() {
        let opts = parse_args(&[]).unwrap();
        let args = browser_args(
            &fake_browser(BrowserKind::Chromium),
            &opts,
            Path::new("/tmp/profile"),
        );
        assert!(args.contains(&format!("--app={DEFAULT_URL}")));
        assert!(args.contains(&"--user-data-dir=/tmp/profile".to_string()));
        assert!(args.contains(&"--start-fullscreen".to_string()));
    }

    #[test]
    fn firefox_uses_dedicated_profile_and_kiosk() {
        let opts = parse_args(&[]).unwrap();
        let profile = profile_for(BrowserKind::Firefox, &opts);
        assert!(profile.ends_with("profile-firefox"));
        let args = browser_args(&fake_browser(BrowserKind::Firefox), &opts, &profile);
        assert!(args.contains(&"--no-remote".to_string()));
        assert!(args.contains(&"--kiosk".to_string()));
        assert_eq!(args[args.len() - 2], "-url");
        assert_eq!(args.last().unwrap(), DEFAULT_URL);
        assert!(!args.iter().any(|a| a.starts_with("--app=")));
        let opts = parse_args(&["--windowed".into()]).unwrap();
        let args = browser_args(
            &fake_browser(BrowserKind::Firefox),
            &opts,
            Path::new("/tmp/ff"),
        );
        assert!(!args.contains(&"--kiosk".to_string()));
    }

    #[test]
    fn opera_kiosk_positional_url_no_app_flag() {
        // Regression: Opera ignores --app=, so v1.1.0 (only --app=<url>,
        // no positional URL) opened Opera's start page.
        let opts = parse_args(&[]).unwrap();
        let profile = profile_for(BrowserKind::Opera, &opts);
        assert!(profile.ends_with("profile-opera"));
        let args = browser_args(&fake_browser(BrowserKind::Opera), &opts, &profile);
        assert!(!args.iter().any(|a| a.starts_with("--app=")), "{args:?}");
        assert!(args.contains(&"--kiosk".to_string()));
        assert!(args
            .iter()
            .any(|a| a.starts_with("--user-data-dir=") && a.ends_with("profile-opera")));
        assert_eq!(args.last().unwrap(), DEFAULT_URL);
        let opts = parse_args(&["--windowed".into()]).unwrap();
        let args = browser_args(
            &fake_browser(BrowserKind::Opera),
            &opts,
            Path::new("/tmp/op"),
        );
        assert!(!args.contains(&"--kiosk".to_string()));
        assert_eq!(args.last().unwrap(), DEFAULT_URL);
    }

    #[test]
    fn desktop_exec_ignores_action_sections() {
        let text = "[Desktop Entry]\nExec=opera %U\n\n[Desktop Action new-private-window]\nExec=opera --private %U\n";
        assert_eq!(desktop_entry_exec(text).unwrap(), vec!["opera"]);
        let text = "[Desktop Action x]\nExec=opera --private\n";
        assert_eq!(desktop_entry_exec(text), None);
    }

    #[test]
    fn other_browser_plain_open() {
        let opts = parse_args(&[]).unwrap();
        let args = browser_args(
            &fake_browser(BrowserKind::Other),
            &opts,
            Path::new("/tmp/p"),
        );
        assert_eq!(args, vec![DEFAULT_URL.to_string()]);
    }

    #[test]
    fn windowed_kiosk_and_spoof_chromium() {
        let opts = parse_args(&["--windowed".into(), "--spoof-windows".into()]).unwrap();
        let args = browser_args(
            &fake_browser(BrowserKind::Chromium),
            &opts,
            Path::new("/tmp/p"),
        );
        assert!(args.contains(&"--start-maximized".to_string()));
        assert!(args
            .iter()
            .any(|a| a.starts_with("--user-agent=Mozilla/5.0 (Windows")));
        let opts = parse_args(&["--kiosk".into()]).unwrap();
        let args = browser_args(
            &fake_browser(BrowserKind::Chromium),
            &opts,
            Path::new("/tmp/p"),
        );
        assert!(args.contains(&"--kiosk".to_string()));
    }

    #[test]
    fn explicit_profile_used_as_given() {
        let opts = parse_args(&["--profile".into(), "/tmp/mine".into()]).unwrap();
        assert_eq!(
            profile_for(BrowserKind::Firefox, &opts),
            PathBuf::from("/tmp/mine")
        );
    }

    #[test]
    fn extra_args_and_bad_input() {
        let opts = parse_args(&["--".into(), "--headless=new".into()]).unwrap();
        let args = browser_args(
            &fake_browser(BrowserKind::Chromium),
            &opts,
            Path::new("/tmp/p"),
        );
        assert_eq!(args.last().unwrap(), "--headless=new");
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

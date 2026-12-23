//! The look of the system a program runs on: which system it is (on Linux, which desktop), whether it is dark, its
//! accent color, on KDE its whole color scheme, the font of its interface with its file, and
//! its icon theme.
//!
//! ```no_run
//! let look = system_look::look();
//! println!("{:?} dark: {:?} accent: {:?}", look.platform, look.dark, look.accent);
//! if let Some(font) = &look.font {
//!     println!("{} {} pt, {:?}", font.family, font.points, font.file);
//! }
//! ```
//!
//! No dependency: it reads files and asks the commands of the system, each given a second at
//! most, once (see [`look`]; [`read`] reads again). What it can't find is `None`.
//! - KDE (and LXQt for the font): `kdeglobals` of the user, over that of the system
//!   (`/etc/xdg`): the color scheme, the accent, the font.
//! - Linux: the desktop portal, `org.freedesktop.appearance` (`busctl`, else `gdbus`): the
//!   accent and dark, as GNOME 47+, KDE… give them.
//! - GNOME, Cinnamon, MATE (`gsettings`), XFCE (`xfconf-query`), and the other desktops of
//!   Linux (`gsettings` of GNOME): the dark mode (the color scheme, else the name of the GTK
//!   theme), the accent of GNOME 47+, the font, the icon theme; at last the `settings.ini` of
//!   GTK 4 and 3.
//! - Windows (`reg`): the accent of the windows, the dark mode of the applications, the font of
//!   the messages (Segoe UI 9 pt by default), its file from the list of the fonts installed.
//! - macOS (`defaults`): dark, the accent; the font of the system, 13 pt.
//! - The file of a font: `fc-match` on Linux, the registry on Windows, the fonts of the
//!   system on macOS ([`font_file`]).
//!
//! `SYSTEM_LOOK=off` in the environment: nothing is read, the look is empty (for tests whose
//! captures mustn't depend on the machine).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// A color, 0 to 255 by channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba { r, g, b, a: 255 }
    }

    /// From channels of 0 to 1.
    pub fn from_f32(r: f32, g: f32, b: f32) -> Self {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba::rgb(c(r), c(g), c(b))
    }

    /// The relative luminance, 0 to 1.
    pub fn luminance(self) -> f32 {
        (0.2126 * self.r as f32 + 0.7152 * self.g as f32 + 0.0722 * self.b as f32) / 255.0
    }
}

/// The systems told apart: on Linux, its desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    Kde,
    Gnome,
    Cinnamon,
    Mate,
    Xfce,
    Lxqt,
    /// elementary OS.
    Pantheon,
    Windows,
    MacOs,
    Ios,
    Android,
    /// Another desktop of Linux or of a Unix.
    Other,
}

impl Platform {
    /// Built on GTK, as GNOME.
    pub fn is_gtk(self) -> bool {
        matches!(self, Platform::Gnome | Platform::Cinnamon | Platform::Mate | Platform::Xfce | Platform::Pantheon)
    }
}

/// A color scheme of KDE: the colors of its groups (`[Colors:Window]`…).
#[derive(Clone, Debug, PartialEq)]
pub struct Scheme {
    /// The background of the windows, and its alternate (the hover…).
    pub window: Rgba,
    pub window_alternate: Rgba,
    /// The background of the views (lists, fields), and its alternate.
    pub view: Rgba,
    pub view_alternate: Rgba,
    pub button: Rgba,
    pub text: Rgba,
    pub text_inactive: Rgba,
    pub selection: Rgba,
    pub negative: Rgba,
    pub positive: Rgba,
    pub focus: Rgba,
}

/// The title bars of the windows, as the window manager draws them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleBar {
    /// That of the active window: its background, its text.
    pub active: Rgba,
    pub active_text: Rgba,
    /// That of the other windows.
    pub inactive: Rgba,
    pub inactive_text: Rgba,
    /// The close button in a circle, even without the mouse over it: red on the active
    /// window, of the color of the text on the others (Breeze's "Draw a circle around close
    /// button").
    pub close_circle: bool,
}

/// The font of the interface.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: String,
    pub points: f32,
    pub bold: bool,
    pub italic: bool,
    /// Its file, when found ([`font_file`]).
    pub file: Option<PathBuf>,
}

impl Font {
    /// Regular, its file not looked for.
    pub fn new(family: impl Into<String>, points: f32) -> Self {
        Font { family: family.into(), points, bold: false, italic: false, file: None }
    }

    /// Its size in pixels at 96 dpi: its points × 4/3.
    pub fn pixels(&self) -> f32 {
        self.points * 4.0 / 3.0
    }
}

/// What was read of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub platform: Platform,
    /// Dark rather than light; `None`: no preference found.
    pub dark: Option<bool>,
    pub accent: Option<Rgba>,
    /// On KDE, its color scheme.
    pub scheme: Option<Scheme>,
    pub font: Option<Font>,
    /// The name of the icon theme, its folder in `/usr/share/icons` (Linux).
    pub icon_theme: Option<String>,
    /// The buttons of the title bar, as GNOME writes them: those on the left, a colon, those on
    /// the right, by their names `close`, `minimize`, `maximize`, and `icon`: that of the
    /// application, its window menu (`"icon:minimize,maximize,close"`,
    /// `"close,minimize,maximize:"`); the others (help, on all desktops…) left out.
    pub buttons: Option<String>,
    /// On KDE, the colors of the title bars.
    pub title_bar: Option<TitleBar>,
    /// The font of the titles of the windows.
    pub title_font: Option<Font>,
    /// Where the title is in its bar: "left", "center" or "right".
    pub title_align: Option<String>,
}

impl Look {
    /// Nothing read.
    pub fn empty(platform: Platform) -> Self {
        Look { platform, dark: None, accent: None, scheme: None, font: None, icon_theme: None, buttons: None, title_bar: None, title_font: None, title_align: None }
    }
}

/// The look of the desktop, read the first time ([`read`]).
pub fn look() -> &'static Look {
    static LOOK: OnceLock<Look> = OnceLock::new();
    LOOK.get_or_init(read)
}

/// Reads the look of the desktop.
pub fn read() -> Look {
    if std::env::var("SYSTEM_LOOK").is_ok_and(|v| v == "off" || v == "0") {
        return Look::empty(Platform::Other);
    }
    let platform = current_platform();
    let mut look = Look::empty(platform);
    match platform {
        Platform::Windows => {
            windows(&mut look);
            look.buttons = Some("icon:minimize,maximize,close".into());
            look.title_align = Some("left".into());
        }
        Platform::MacOs => {
            macos(&mut look);
            look.buttons = Some("close,minimize,maximize:".into());
            look.title_font = look.font.clone();
            look.title_align = Some("center".into());
        }
        // Not read yet: their own APIs (UIKit, Android's resources), not commands.
        Platform::Ios | Platform::Android => {}
        _ => {
            if matches!(platform, Platform::Kde | Platform::Lxqt) {
                kde(&mut look);
            }
            portal(&mut look);
            if platform.is_gtk() || platform == Platform::Other {
                gtk(&mut look);
            }
            gtk_settings(&mut look);
        }
    }
    if let Some(font) = &mut look.font {
        font.file = font_file(&font.family);
    }
    look
}

/// The system; on Linux its desktop, from `XDG_CURRENT_DESKTOP` ("KDE", "ubuntu:GNOME", "X-Cinnamon"…).
pub fn current_platform() -> Platform {
    if cfg!(target_os = "windows") {
        return Platform::Windows;
    }
    if cfg!(target_os = "macos") {
        return Platform::MacOs;
    }
    if cfg!(target_os = "ios") {
        return Platform::Ios;
    }
    if cfg!(target_os = "android") {
        return Platform::Android;
    }
    let names = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("XDG_SESSION_DESKTOP"))
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .unwrap_or_default();
    linux_desktop(&names)
}

/// The desktop of Linux of a value of `XDG_CURRENT_DESKTOP`: names separated by ':', the first known.
pub fn linux_desktop(names: &str) -> Platform {
    for name in names.to_lowercase().split(':') {
        let desktop = match name.trim().trim_start_matches("x-") {
            "kde" | "plasma" => Platform::Kde,
            "gnome" | "gnome-classic" | "gnome-flashback" | "unity" | "budgie" => Platform::Gnome,
            "cinnamon" => Platform::Cinnamon,
            "mate" => Platform::Mate,
            "xfce" => Platform::Xfce,
            "lxqt" => Platform::Lxqt,
            "pantheon" => Platform::Pantheon,
            _ => continue,
        };
        return desktop;
    }
    Platform::Other
}

/// The output of `program args`, if it ends well within a second.
fn run(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        // No console flashing by.
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    // Read meanwhile: a full pipe would block the command.
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut stdout, &mut out).ok().map(|_| out)
    });
    let start = Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(status) if status.success() => break,
            Some(_) => return None,
            None if start.elapsed() > Duration::from_secs(1) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    let out = reader.join().ok()??;
    Some(String::from_utf8_lossy(&out).into_owned())
}

// ── KDE ──────────────────────────────────────────────────────────────────────

fn kde(look: &mut Look) {
    let user = config_home();
    // That of the system, then that of the user over it.
    let mut text = std::fs::read_to_string("/etc/xdg/kdeglobals").unwrap_or_default();
    if let Some(user) = user.and_then(|dir| std::fs::read_to_string(dir.join("kdeglobals")).ok()) {
        text.push('\n');
        text.push_str(&user);
    }
    let ini = parse_ini(&text);
    let (scheme, accent, font) = kde_look(&ini);
    look.icon_theme = ini.get("Icons").and_then(|i| i.get("Theme")).cloned();
    if look.icon_theme.is_none() && look.platform == Platform::Kde {
        look.icon_theme = Some("breeze".into());
    }
    if let Some(scheme) = &scheme {
        look.dark = Some(scheme.window.luminance() < 0.5);
    }
    look.scheme = scheme;
    look.accent = accent;
    if look.platform == Platform::Kde {
        let mut text = std::fs::read_to_string("/etc/xdg/kwinrc").unwrap_or_default();
        if let Some(user) = config_home().and_then(|dir| std::fs::read_to_string(dir.join("kwinrc")).ok()) {
            text.push('\n');
            text.push_str(&user);
        }
        let kwin = parse_ini(&text);
        let decoration = kwin.get("org.kde.kdecoration2");
        let side = |key: &str, default: &str| decoration.and_then(|d| d.get(key)).cloned().unwrap_or_else(|| default.into());
        look.buttons = Some(kde_buttons(&side("ButtonsOnLeft", "MS"), &side("ButtonsOnRight", "HIAX")));
        // The circle around the close button: a setting of Breeze, the decoration by default.
        let breeze = decoration.and_then(|d| d.get("library")).is_none_or(|l| l == "org.kde.breeze");
        let breezerc = config_home().and_then(|dir| std::fs::read_to_string(dir.join("breezerc")).ok()).unwrap_or_default();
        let breezerc = parse_ini(&breezerc);
        let outline = ["Common", "Windeco"].iter().any(|section| {
            breezerc.get(*section).and_then(|s| s.get("OutlineCloseButton")).is_some_and(|v| v == "true")
        });
        look.title_bar = kde_title_bar(&ini, breeze && outline);
        look.title_font = ini.get("WM").and_then(|wm| wm.get("activeFont")).and_then(|f| kde_font(f)).or_else(|| look.font.clone());
        // Breeze: AlignLeft, AlignCenter, AlignCenterFullWidth (by default), AlignRight.
        let align = breezerc.get("Windeco").and_then(|w| w.get("TitleAlignment")).map(String::as_str);
        look.title_align = breeze.then(|| {
            match align {
                Some("AlignLeft") => "left",
                Some("AlignRight") => "right",
                _ => "center",
            }
            .to_string()
        });
    }
    // Without a font set, that of Plasma.
    look.font = font.or_else(|| {
        (look.platform == Platform::Kde).then(|| Font::new("Noto Sans", 10.0))
    });
}

/// The sections of an INI file (`[Colors:Window]`), each a map of its keys; a key given twice
/// keeps the last.
pub fn parse_ini(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.to_string();
        } else if let Some((key, value)) = line.split_once('=') {
            sections.entry(current.clone()).or_default().insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    sections
}

/// "r,g,b" or "r,g,b,a" of KDE.
pub fn kde_color(value: &str) -> Option<Rgba> {
    let parts: Vec<u8> = value.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match parts[..] {
        [r, g, b] => Some(Rgba::rgb(r, g, b)),
        [r, g, b, a] => Some(Rgba { r, g, b, a }),
        _ => None,
    }
}

/// The scheme, the accent and the font of `kdeglobals`. The scheme only when the groups it
/// needs are all there (without them, KDE uses Breeze); the accent, set or else that of the
/// scheme.
pub fn kde_look(ini: &HashMap<String, HashMap<String, String>>) -> (Option<Scheme>, Option<Rgba>, Option<Font>) {
    let color = |group: &str, key: &str| ini.get(&format!("Colors:{group}")).and_then(|s| s.get(key)).and_then(|v| kde_color(v));
    let scheme = (|| {
        Some(Scheme {
            window: color("Window", "BackgroundNormal")?,
            window_alternate: color("Window", "BackgroundAlternate")?,
            view: color("View", "BackgroundNormal")?,
            view_alternate: color("View", "BackgroundAlternate")?,
            button: color("Button", "BackgroundNormal")?,
            text: color("View", "ForegroundNormal")?,
            text_inactive: color("View", "ForegroundInactive")?,
            selection: color("Selection", "BackgroundNormal")?,
            negative: color("View", "ForegroundNegative")?,
            positive: color("View", "ForegroundPositive")?,
            focus: color("View", "DecorationFocus")?,
        })
    })();
    let general = ini.get("General");
    let accent = general
        .and_then(|g| g.get("AccentColor"))
        .and_then(|v| kde_color(v))
        .or_else(|| scheme.as_ref().map(|s| s.selection));
    let font = general.and_then(|g| g.get("font")).and_then(|f| kde_font(f));
    (scheme, accent, font)
}

/// A font of KDE as Qt writes it, "Noto Sans,10,-1,5,400,0,…": the family, the size in
/// points, its size in pixels, a hint, the weight (Qt 6: 400 normal, 700 bold; Qt 5: 50,
/// 75), the style (1 italic, 2 oblique).
pub fn kde_font(value: &str) -> Option<Font> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    let family = parts.first()?.to_string();
    let points = parts.get(1)?.parse::<f32>().ok().filter(|p| *p > 0.0)?;
    let weight = parts.get(4).and_then(|w| w.parse::<f32>().ok()).unwrap_or(400.0);
    let bold = if weight < 100.0 { weight >= 63.0 } else { weight >= 600.0 };
    let italic = parts.get(5).is_some_and(|s| *s == "1" || *s == "2");
    (!family.is_empty()).then(|| Font { bold, italic, ..Font::new(family, points) })
}

/// The colors of the title bars of KDE in its `kdeglobals`: those of the header of the color
/// scheme (`[Colors:Header]`, `[Colors:Header][Inactive]`) when it has one, else those of
/// the window manager (`[WM]`), as KDecoration reads them.
pub fn kde_title_bar(ini: &HashMap<String, HashMap<String, String>>, close_circle: bool) -> Option<TitleBar> {
    let color = |section: &str, key: &str| ini.get(section).and_then(|s| s.get(key)).and_then(|v| kde_color(v));
    let header = |section: &str| Some((color(section, "BackgroundNormal")?, color(section, "ForegroundNormal")?));
    if let Some((active, active_text)) = header("Colors:Header") {
        let (inactive, inactive_text) = header("Colors:Header][Inactive").unwrap_or((active, active_text));
        return Some(TitleBar { active, active_text, inactive, inactive_text, close_circle });
    }
    Some(TitleBar {
        active: color("WM", "activeBackground")?,
        active_text: color("WM", "activeForeground")?,
        inactive: color("WM", "inactiveBackground")?,
        inactive_text: color("WM", "inactiveForeground")?,
        close_circle,
    })
}

// ── The portal of the desktop, the GTK desktops ──────────────────────────────

/// The value of `key` of `org.freedesktop.appearance`, by busctl, else gdbus: its numbers.
fn portal_read(key: &str) -> Option<Vec<f32>> {
    const DEST: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const NS: &str = "org.freedesktop.appearance";
    for method in ["ReadOne", "Read"] {
        let busctl = run(
            "busctl",
            &["--user", "--timeout=1", "call", DEST, PATH, "org.freedesktop.portal.Settings", method, "ss", NS, key],
        );
        let out = busctl.or_else(|| {
            let method = format!("org.freedesktop.portal.Settings.{method}");
            run("gdbus", &["call", "--session", "--timeout=1", "--dest", DEST, "--object-path", PATH, "--method", &method, NS, key])
        });
        if let Some(out) = out {
            return Some(numbers(&out));
        }
    }
    None
}

/// The numbers of an answer of busctl ("v (ddd) 0.65 0.38 0.52", "v u 1") or of gdbus
/// ("(<(0.65, 0.38, 0.52)>,)", "(<uint32 1>,)").
pub fn numbers(out: &str) -> Vec<f32> {
    let out = out.replace("uint32", " ").replace("int32", " ").replace("double", " ");
    out.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter_map(|word| word.parse().ok())
        .collect()
}

fn portal(look: &mut Look) {
    if look.dark.is_none() {
        // 0: no preference, 1: dark, 2: light.
        match portal_read("color-scheme").as_deref() {
            Some([1.0]) => look.dark = Some(true),
            Some([2.0]) => look.dark = Some(false),
            _ => {}
        }
    }
    if look.accent.is_none() {
        look.accent = portal_read("accent-color").and_then(|v| portal_accent(&v));
    }
}

/// The accent of the portal, 0 to 1 by channel; out of range: none set.
pub fn portal_accent(values: &[f32]) -> Option<Rgba> {
    match values[..] {
        [r, g, b] if [r, g, b].iter().all(|c| (0.0..=1.0).contains(c)) => Some(Rgba::from_f32(r, g, b)),
        _ => None,
    }
}

/// A value of gsettings, its quotes taken away ("'Cantarell 11'").
fn gsettings(schema: &str, key: &str) -> Option<String> {
    let out = run("gsettings", &["get", schema, key])?;
    Some(out.trim().trim_matches('\'').to_string())
}

fn gtk(look: &mut Look) {
    let schema = match look.platform {
        Platform::Cinnamon => "org.cinnamon.desktop.interface",
        Platform::Mate => "org.mate.interface",
        _ => "org.gnome.desktop.interface",
    };
    let xfce = look.platform == Platform::Xfce;
    let xfconf = |property: &str| run("xfconf-query", &["-c", "xsettings", "-p", property]).map(|s| s.trim().to_string());
    if look.dark.is_none() && !xfce {
        // GNOME 42+: 'prefer-dark', 'prefer-light', 'default'.
        match gsettings("org.gnome.desktop.interface", "color-scheme").as_deref() {
            Some("prefer-dark") if look.platform == Platform::Gnome => look.dark = Some(true),
            Some("prefer-light") if look.platform == Platform::Gnome => look.dark = Some(false),
            _ => {}
        }
    }
    if look.dark.is_none() {
        // The name of the theme: "Adwaita-dark", "Mint-Y-Dark-Aqua"…
        let theme = if xfce { xfconf("/Net/ThemeName") } else { gsettings(schema, "gtk-theme") };
        if let Some(theme) = theme.filter(|t| !t.is_empty()) {
            look.dark = Some(theme.to_lowercase().contains("dark"));
        }
    }
    if look.accent.is_none() && look.platform == Platform::Gnome {
        look.accent = gsettings("org.gnome.desktop.interface", "accent-color").and_then(|name| gnome_accent(&name));
    }
    if look.font.is_none() {
        let name = if xfce { xfconf("/Gtk/FontName") } else { gsettings(schema, "font-name") };
        look.font = name.and_then(|n| parse_font_name(&n));
    }
    if look.icon_theme.is_none() {
        let name = if xfce { xfconf("/Net/IconThemeName") } else { gsettings(schema, "icon-theme") };
        look.icon_theme = name.filter(|n| !n.is_empty() && n != "hicolor");
    }
    if look.title_font.is_none() {
        let wm = match look.platform {
            Platform::Mate => "org.mate.Marco.general",
            Platform::Cinnamon => "org.cinnamon.desktop.wm.preferences",
            _ => "org.gnome.desktop.wm.preferences",
        };
        let name = match look.platform {
            Platform::Xfce => run("xfconf-query", &["-c", "xfwm4", "-p", "/general/title_font"]).map(|s| s.trim().to_string()),
            // That of the interface, when the window manager is told so.
            _ if gsettings(wm, "titlebar-uses-system-font").as_deref() == Some("true") => None,
            _ => gsettings(wm, "titlebar-font"),
        };
        look.title_font = name.and_then(|n| parse_font_name(&n)).or_else(|| look.font.clone());
        if look.platform == Platform::Xfce {
            look.title_align = run("xfconf-query", &["-c", "xfwm4", "-p", "/general/title_alignment"]).map(|s| s.trim().to_string());
        }
    }
    if look.buttons.is_none() {
        look.buttons = match look.platform {
            Platform::Xfce => run("xfconf-query", &["-c", "xfwm4", "-p", "/general/button_layout"]).map(|l| xfwm_buttons(l.trim())),
            Platform::Mate => gsettings("org.mate.Marco.general", "button-layout").map(|l| gnome_buttons(&l)),
            Platform::Cinnamon => gsettings("org.cinnamon.desktop.wm.preferences", "button-layout").map(|l| gnome_buttons(&l)),
            _ => gsettings("org.gnome.desktop.wm.preferences", "button-layout").map(|l| gnome_buttons(&l)),
        };
    }
}

/// The buttons of a title bar written as GNOME does (`"appmenu:minimize,maximize,close"`),
/// with only `close`, `minimize`, `maximize` and `icon` (`menu` too) (see [`Look::buttons`]).
pub fn gnome_buttons(layout: &str) -> String {
    let (left, right) = layout.split_once(':').unwrap_or((layout, ""));
    let side = |names: &str| {
        let names = names.split(',').map(str::trim).filter_map(|n| match n {
            "close" | "minimize" | "maximize" | "icon" => Some(n),
            // The window menu, shown as the icon of the application.
            "menu" => Some("icon"),
            _ => None,
        });
        names.collect::<Vec<_>>().join(",")
    };
    format!("{}:{}", side(left), side(right))
}

/// The buttons of the title bar of KWin by their letters, those on the left and those on the
/// right (`"MS"`, `"HIAX"`): M the menu (the icon), I minimize, A maximize, X close.
pub fn kde_buttons(left: &str, right: &str) -> String {
    let side = |letters: &str| {
        let names = letters.chars().filter_map(|c| match c {
            'M' => Some("icon"),
            'I' => Some("minimize"),
            'A' => Some("maximize"),
            'X' => Some("close"),
            _ => None,
        });
        names.collect::<Vec<_>>().join(",")
    };
    format!("{}:{}", side(left), side(right))
}

/// The buttons of the title bar of xfwm4 (`"O|HMC"`: O the menu (the icon), the title `|`, H
/// minimize, M maximize, C close).
pub fn xfwm_buttons(layout: &str) -> String {
    let (left, right) = layout.split_once('|').unwrap_or(("", layout));
    let side = |letters: &str| {
        let names = letters.chars().filter_map(|c| match c {
            'O' => Some("icon"),
            'H' => Some("minimize"),
            'M' => Some("maximize"),
            'C' => Some("close"),
            _ => None,
        });
        names.collect::<Vec<_>>().join(",")
    };
    format!("{}:{}", side(left), side(right))
}

/// What is still unknown, from the `settings.ini` of GTK 4, then 3: the font, the icon theme,
/// dark (`gtk-application-prefer-dark-theme`, else the name of the theme).
fn gtk_settings(look: &mut Look) {
    let Some(config) = config_home() else { return };
    for gtk in ["gtk-4.0", "gtk-3.0"] {
        let Ok(text) = std::fs::read_to_string(config.join(gtk).join("settings.ini")) else { continue };
        let ini = parse_ini(&text);
        let Some(settings) = ini.get("Settings") else { continue };
        if look.font.is_none() {
            look.font = settings.get("gtk-font-name").and_then(|n| parse_font_name(n));
        }
        if look.icon_theme.is_none() {
            look.icon_theme = settings.get("gtk-icon-theme-name").filter(|n| !n.is_empty()).cloned();
        }
        if look.buttons.is_none() {
            look.buttons = settings.get("gtk-decoration-layout").map(|l| gnome_buttons(l));
        }
        if look.dark.is_none() {
            let prefer = settings.get("gtk-application-prefer-dark-theme").map(|v| v == "1" || v == "true");
            let theme = settings.get("gtk-theme-name").map(|t| t.to_lowercase().contains("dark"));
            look.dark = match (prefer, theme) {
                (Some(true), _) => Some(true),
                (_, Some(dark)) => Some(dark),
                (prefer, None) => prefer,
            };
        }
    }
}

/// `XDG_CONFIG_HOME`, else `~/.config`.
fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))
}

/// The folders of the data of the applications, the user's first (`XDG_DATA_HOME`, else
/// `~/.local/share`; then `XDG_DATA_DIRS`, else `/usr/local/share` and `/usr/share`).
fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter().chain(system.split(':').filter(|d| !d.is_empty()).map(PathBuf::from)).collect()
}

/// The file of the color scheme of KDE `id`, the user's over the system's.
fn kde_scheme_file(id: &str) -> Option<PathBuf> {
    if id.is_empty() || id.contains(['/', '\\']) {
        return None;
    }
    data_dirs().into_iter().map(|dir| dir.join("color-schemes").join(format!("{id}.colors"))).find(|f| f.is_file())
}

/// The name of a color scheme in its `[General]`, in the language of `LANG` when it has it
/// (`Name[fr]`).
pub fn kde_scheme_name(ini: &HashMap<String, HashMap<String, String>>, lang: &str) -> Option<String> {
    let general = ini.get("General")?;
    let local = (!lang.is_empty()).then(|| general.get(&format!("Name[{lang}]"))).flatten();
    local.or_else(|| general.get("Name")).cloned()
}

/// The color schemes of KDE installed (`color-schemes/*.colors` in the folders of data, the
/// user's over the system's): their id (the file's name without `.colors`) and their name,
/// sorted by name. Those without the colors RML reads are left out.
pub fn kde_color_schemes() -> Vec<(String, String)> {
    let lang = std::env::var("LANG").unwrap_or_default();
    let lang = lang.split(['_', '.', '@']).next().unwrap_or("").to_string();
    let mut seen = std::collections::HashSet::new();
    let mut schemes = Vec::new();
    for dir in data_dirs() {
        let Ok(entries) = std::fs::read_dir(dir.join("color-schemes")) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let (Some(id), Some("colors")) = (path.file_stem().and_then(|s| s.to_str()), path.extension().and_then(|e| e.to_str())) else {
                continue;
            };
            if !seen.insert(id.to_string()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let ini = parse_ini(&text);
            if kde_look(&ini).0.is_none() {
                continue;
            }
            let name = kde_scheme_name(&ini, &lang).unwrap_or_else(|| id.to_string());
            schemes.push((id.to_string(), name));
        }
    }
    schemes.sort_by_key(|(_, name)| name.to_lowercase());
    schemes
}

/// `look` with the colors of the color scheme of KDE `id` (see [`kde_color_schemes`]): its
/// scheme, its accent, dark or not, its title bars (the circle around the close button
/// kept). `None` when there is no such scheme, or it lacks colors.
pub fn with_kde_scheme(look: &Look, id: &str) -> Option<Look> {
    let text = std::fs::read_to_string(kde_scheme_file(id)?).ok()?;
    let ini = parse_ini(&text);
    let (scheme, accent, _) = kde_look(&ini);
    let scheme = scheme?;
    let close_circle = look.title_bar.is_some_and(|bar| bar.close_circle);
    Some(Look {
        dark: Some(scheme.window.luminance() < 0.5),
        accent,
        title_bar: kde_title_bar(&ini, close_circle),
        scheme: Some(scheme),
        ..look.clone()
    })
}

/// The accent colors of GNOME 47 (libadwaita), by name.
pub fn gnome_accent(name: &str) -> Option<Rgba> {
    Some(match name {
        "blue" => Rgba::rgb(0x35, 0x84, 0xe4),
        "teal" => Rgba::rgb(0x21, 0x90, 0xa4),
        "green" => Rgba::rgb(0x3a, 0x94, 0x4a),
        "yellow" => Rgba::rgb(0xc8, 0x88, 0x00),
        "orange" => Rgba::rgb(0xed, 0x5b, 0x00),
        "red" => Rgba::rgb(0xe6, 0x2d, 0x42),
        "pink" => Rgba::rgb(0xd5, 0x61, 0x99),
        "purple" => Rgba::rgb(0x91, 0x41, 0xac),
        "slate" => Rgba::rgb(0x6f, 0x83, 0x96),
        _ => return None,
    })
}

/// A font as GTK names it: "Cantarell 11", "Ubuntu Sans 11", "Noto Sans Bold 10": the size
/// last, the style words before it left out.
pub fn parse_font_name(name: &str) -> Option<Font> {
    let (family, size) = name.trim().rsplit_once(' ')?;
    let points = size.parse::<f32>().ok().filter(|p| *p > 0.0)?;
    let styles = ["bold", "italic", "oblique", "regular", "medium", "light", "semi-bold", "semibold", "book"];
    let mut words: Vec<&str> = family.split_whitespace().collect();
    let (mut bold, mut italic) = (false, false);
    while words.len() > 1 && words.last().is_some_and(|w| styles.contains(&w.to_lowercase().as_str())) {
        let style = words.pop().unwrap_or_default().to_lowercase();
        bold |= matches!(style.as_str(), "bold" | "semi-bold" | "semibold");
        italic |= matches!(style.as_str(), "italic" | "oblique");
    }
    (!words.is_empty()).then(|| Font { bold, italic, ..Font::new(words.join(" "), points) })
}

// ── Windows ──────────────────────────────────────────────────────────────────

/// A value of the registry: its type and its data ("REG_DWORD", "0xffd77800").
fn reg(key: &str, value: &str) -> Option<(String, String)> {
    let out = run("reg", &["query", key, "/v", value])?;
    out.lines().find_map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let at = words.iter().position(|w| w.starts_with("REG_"))?;
        Some((words[at].to_string(), words[at + 1..].join(" ")))
    })
}

fn windows(look: &mut Look) {
    let dword = |key: &str, value: &str| {
        reg(key, value).and_then(|(_, data)| u32::from_str_radix(data.trim_start_matches("0x"), 16).ok())
    };
    // ABGR.
    if let Some(abgr) = dword(r"HKCU\Software\Microsoft\Windows\DWM", "AccentColor") {
        let [_, b, g, r] = abgr.to_be_bytes();
        look.accent = Some(Rgba::rgb(r, g, b));
    }
    if let Some(light) = dword(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") {
        look.dark = Some(light == 0);
    }
    let font = reg(r"HKCU\Control Panel\Desktop\WindowMetrics", "MessageFont").and_then(|(_, hex)| logfont(&hex));
    look.font = Some(font.unwrap_or(Font::new("Segoe UI", 9.0)));
    let caption = reg(r"HKCU\Control Panel\Desktop\WindowMetrics", "CaptionFont").and_then(|(_, hex)| logfont(&hex));
    look.title_font = caption.or_else(|| look.font.clone());
}

/// The font of a LOGFONTW in hexadecimal, as the registry gives it: its height (negative:
/// pixels at 96 dpi) in its 4 first bytes, its weight at the 16th (700 bold), italic at the
/// 20th, its name in UTF-16 from the 28th.
pub fn logfont(hex: &str) -> Option<Font> {
    let bytes: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect::<Option<_>>()?;
    let height = i32::from_le_bytes(bytes.get(..4)?.try_into().ok()?).unsigned_abs() as f32;
    let name: Vec<u16> = bytes.get(28..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    let family = String::from_utf16(&name).ok()?;
    let weight = i32::from_le_bytes(bytes.get(16..20)?.try_into().ok()?);
    let italic = bytes.get(20).is_some_and(|b| *b != 0);
    (height > 0.0 && !family.is_empty()).then(|| Font { bold: weight >= 600, italic, ..Font::new(family, (height * 0.75).round()) })
}

// ── macOS ────────────────────────────────────────────────────────────────────

fn macos(look: &mut Look) {
    // Absent in light mode: the command fails.
    look.dark = Some(run("defaults", &["read", "-g", "AppleInterfaceStyle"]).is_some_and(|s| s.trim() == "Dark"));
    let accent = run("defaults", &["read", "-g", "AppleAccentColor"]).and_then(|s| s.trim().parse::<i32>().ok());
    look.accent = Some(macos_accent(accent));
    look.font = Some(Font::new("SF Pro", 13.0));
}

/// The accent of macOS by its number (`AppleAccentColor`; absent: blue, or several colors),
/// in the colors of Apple's Human Interface Guidelines.
pub fn macos_accent(number: Option<i32>) -> Rgba {
    match number {
        Some(-1) => Rgba::rgb(142, 142, 147), // graphite
        Some(0) => Rgba::rgb(255, 56, 60),
        Some(1) => Rgba::rgb(255, 141, 40),
        Some(2) => Rgba::rgb(255, 204, 0),
        Some(3) => Rgba::rgb(52, 199, 89),
        Some(5) => Rgba::rgb(203, 48, 224),
        Some(6) => Rgba::rgb(255, 45, 85),
        _ => Rgba::rgb(0, 136, 255),
    }
}

// ── The file of a font ───────────────────────────────────────────────────────

/// The file of the font `family`, regular, if it is installed. Linux: as fontconfig chooses
/// (`fc-match`), only if it is this family. Windows: the list of the fonts of the registry.
/// macOS: the fonts of the system ("SF Pro": that of the interface).
pub fn font_file(family: &str) -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        windows_font_file(family)
    } else if cfg!(target_os = "macos") {
        macos_font_file(family)
    } else {
        let out = run("fc-match", &["--format=%{family}\n%{file}", &format!("{family}:style=Regular")])?;
        let (families, file) = out.split_once('\n')?;
        let file = PathBuf::from(file.trim());
        // fc-match gives its default for a family it doesn't know.
        (families.split(',').any(|f| f.trim().eq_ignore_ascii_case(family)) && file.is_file()).then_some(file)
    }
}

fn windows_font_file(family: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    // "Segoe UI (TrueType)    REG_SZ    segoeui.ttf": the regular one, named as the family.
    for key in [
        r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts",
        r"HKCU\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts",
    ] {
        let Some(out) = run("reg", &["query", key]) else { continue };
        for line in out.lines() {
            let Some((name, file)) = line.split_once("REG_SZ") else { continue };
            let name = name.trim();
            let name = name.rsplit_once(" (").map_or(name, |(n, _)| n);
            if name.eq_ignore_ascii_case(family) {
                let file = PathBuf::from(file.trim());
                let file = if file.is_absolute() { file } else { dir.join(file) };
                if file.is_file() {
                    return Some(file);
                }
            }
        }
    }
    None
}

fn macos_font_file(family: &str) -> Option<PathBuf> {
    let compact: String = family.chars().filter(|c| !c.is_whitespace()).collect();
    let mut names = vec![format!("{compact}.ttf"), format!("{compact}-Regular.ttf"), format!("{family}.ttf")];
    if family == "SF Pro" || family.starts_with(".AppleSystemUIFont") || family == "San Francisco" {
        names.insert(0, "SFNS.ttf".into());
    }
    let home = std::env::var_os("HOME").map(|h| Path::new(&h).join("Library/Fonts"));
    let dirs = ["/System/Library/Fonts", "/System/Library/Fonts/Supplemental", "/Library/Fonts"].map(PathBuf::from);
    dirs.into_iter().chain(home).flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|f| f.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KDEGLOBALS: &str = "[Colors:Button]\nBackgroundNormal=215,201,224\n\n[Colors:Selection]\nBackgroundNormal=168,99,134\n\n\
        [Colors:View]\nBackgroundAlternate=150,137,154\nBackgroundNormal=159,146,164\nDecorationFocus=177,77,122\n\
        ForegroundInactive=102,90,107\nForegroundNegative=154,21,89\nForegroundNormal=0,0,0\nForegroundPositive=55,104,51\n\n\
        [Colors:Window]\nBackgroundAlternate=160,147,164\nBackgroundNormal=182,168,188\n\n\
        [General]\nAccentColor=177,77,122\nfont=Noto Sans,11,-1,5,400,0,0,0,0,0,0,0,0,0,0,1\n";

    #[test]
    fn the_scheme_of_kde_is_read() {
        let (scheme, accent, font) = kde_look(&parse_ini(KDEGLOBALS));
        let scheme = scheme.expect("scheme");
        assert_eq!(scheme.window, Rgba::rgb(182, 168, 188));
        assert_eq!(scheme.view, Rgba::rgb(159, 146, 164));
        assert_eq!(scheme.negative, Rgba::rgb(154, 21, 89));
        assert_eq!(accent, Some(Rgba::rgb(177, 77, 122)));
        let font = font.unwrap();
        assert_eq!((font.family.as_str(), font.points), ("Noto Sans", 11.0));
        // A group missing: no scheme (KDE uses Breeze), the accent all the same.
        let (scheme, accent, _) = kde_look(&parse_ini("[General]\nAccentColor=1,2,3\n"));
        assert!(scheme.is_none());
        assert_eq!(accent, Some(Rgba::rgb(1, 2, 3)));
        // The file of the user after that of the system: its keys win.
        let ini = parse_ini("[General]\nAccentColor=1,2,3\n\n[General]\nAccentColor=4,5,6\n");
        assert_eq!(kde_look(&ini).1, Some(Rgba::rgb(4, 5, 6)));
    }

    #[test]
    fn the_answers_of_busctl_and_gdbus_are_read() {
        assert_eq!(numbers("v u 1\n"), [1.0]);
        assert_eq!(numbers("(<uint32 1>,)\n"), [1.0]);
        // Read (old portals) nests the value once more.
        assert_eq!(numbers("v v u 2\n"), [2.0]);
        let busctl = portal_accent(&numbers("v (ddd) 0.658824 0.388235 0.52549\n")).unwrap();
        let gdbus = portal_accent(&numbers("(<(0.658824, 0.388235, 0.52549)>,)\n")).unwrap();
        assert_eq!(busctl, Rgba::rgb(168, 99, 134));
        assert_eq!(gdbus, busctl);
        // No accent set: out of range.
        assert_eq!(portal_accent(&numbers("v (ddd) -1 -1 -1")), None);
        assert_eq!(gnome_accent("blue"), Some(Rgba::rgb(0x35, 0x84, 0xe4)));
        assert_eq!(gnome_accent("beige"), None);
    }

    #[test]
    fn the_desktops_and_the_fonts_are_named() {
        assert_eq!(linux_desktop("KDE"), Platform::Kde);
        assert_eq!(linux_desktop("ubuntu:GNOME"), Platform::Gnome);
        assert_eq!(linux_desktop("X-Cinnamon"), Platform::Cinnamon);
        assert_eq!(linux_desktop("Hyprland"), Platform::Other);
        let font = parse_font_name("Noto Sans Bold 10").unwrap();
        assert_eq!((font.family.as_str(), font.points, font.bold, font.italic), ("Noto Sans", 10.0, true, false));
        let font = kde_font("Noto Sans,11,-1,5,700,1,0,0,0,0,0,0,0,0,0,1").unwrap();
        assert_eq!((font.points, font.bold, font.italic), (11.0, true, true));
        assert!(!kde_font("Noto Sans,10,-1,5,50,0,0,0,0,0").unwrap().bold);
        assert_eq!(parse_font_name("Cantarell 11").unwrap().family, "Cantarell");
        assert_eq!(parse_font_name("Cantarell"), None);
        // Segoe UI, 12 pixels: 9 points.
        let mut hex = String::from("F4FFFFFF");
        hex += &"00".repeat(24);
        for c in "Segoe UI".encode_utf16() {
            hex += &format!("{:02X}{:02X}", c & 0xff, c >> 8);
        }
        hex += "0000";
        let font = logfont(&hex).unwrap();
        assert_eq!((font.family.as_str(), font.points), ("Segoe UI", 9.0));
        assert_eq!(macos_accent(None), Rgba::rgb(0, 136, 255));
    }

    #[test]
    fn the_title_bars_of_kde_are_read() {
        let wm = parse_ini("[WM]\nactiveBackground=174,105,142\nactiveForeground=0,0,0\ninactiveBackground=182,168,188\ninactiveForeground=72,67,75\n");
        let bar = kde_title_bar(&wm, true).unwrap();
        assert_eq!((bar.active, bar.inactive_text), (Rgba::rgb(174, 105, 142), Rgba::rgb(72, 67, 75)));
        assert!(bar.close_circle);
        // The header of the scheme first.
        let header = parse_ini("[Colors:Header]\nBackgroundNormal=222,224,226\nForegroundNormal=35,38,41\n[Colors:Header][Inactive]\nBackgroundNormal=239,240,241\nForegroundNormal=112,125,138\n[WM]\nactiveBackground=1,2,3\n");
        let bar = kde_title_bar(&header, false).unwrap();
        assert_eq!((bar.active, bar.inactive), (Rgba::rgb(222, 224, 226), Rgba::rgb(239, 240, 241)));
        assert_eq!(kde_title_bar(&parse_ini(""), false), None);
    }

    #[test]
    fn the_buttons_of_the_title_bars_are_named() {
        assert_eq!(gnome_buttons("appmenu:close"), ":close");
        assert_eq!(gnome_buttons("close,minimize,maximize:"), "close,minimize,maximize:");
        assert_eq!(gnome_buttons("icon:minimize, maximize, close"), "icon:minimize,maximize,close");
        assert_eq!(kde_buttons("MS", "HIAX"), "icon:minimize,maximize,close");
        assert_eq!(gnome_buttons("menu:close"), "icon:close");
        assert_eq!(kde_buttons("XIA", ""), "close,minimize,maximize:");
        assert_eq!(xfwm_buttons("O|HMC"), "icon:minimize,maximize,close");
        assert_eq!(xfwm_buttons("CHM|"), "close,minimize,maximize:");
    }

    #[test]
    fn off_reads_nothing() {
        // The only test touching the environment.
        unsafe { std::env::set_var("SYSTEM_LOOK", "off") };
        assert_eq!(read(), Look::empty(Platform::Other));
        unsafe { std::env::remove_var("SYSTEM_LOOK") };
    }
}

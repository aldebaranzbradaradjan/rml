//! What the system gives the application: its icons and its fonts (feature `system`).
//!
//! **Icons**, by their freedesktop name (`document-save`, `edit-delete`…): on Linux, from the
//! icon theme of the desktop (KDE, GNOME, GTK settings), its parents and `hicolor`, as the
//! Icon Theme Specification says; elsewhere, or when the theme hasn't it, from a few icons
//! of Lucide (ISC license) built in the crate. The SVG files are drawn with resvg at the size
//! asked, the PNG files read as they are. A "symbolic" icon (monochrome) can be tinted.
//!
//! **Fonts**, by family (`sans-serif`, `monospace`, `Noto Sans`…): the file the system gives,
//! through fontconfig (`fc-match`) for the generic families on Linux, else the fonts found in
//! the folders of the system.

use macroquad::color::Color;
use macroquad::texture::Texture2D;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

// ── Icons ────────────────────────────────────────────────────────────────────

/// The icon theme used: the one set by [`set_icon_theme`], else that of the desktop
/// ([`desktop_icon_theme`]).
pub fn icon_theme() -> String {
    match chosen_theme().lock().unwrap().clone() {
        Some(theme) => theme,
        None => desktop_icon_theme(),
    }
}

/// The name of no theme: only the icons built in.
pub const BUILT_IN_THEME: &str = "rml-built-in";

fn chosen_theme() -> &'static Mutex<Option<String>> {
    static CHOSEN: Mutex<Option<String>> = Mutex::new(None);
    &CHOSEN
}

/// Use the icon theme `theme` (a folder name, as given by [`icon_themes`]; [`BUILT_IN_THEME`]:
/// only the icons built in), or that of the desktop (`None`).
pub fn set_icon_theme(theme: Option<&str>) {
    *chosen_theme().lock().unwrap() = theme.map(str::to_string);
}

/// The icon theme of the desktop: `RML_ICON_THEME`, else that the crate `system_look` reads
/// (KDE, GNOME and the GTK desktops, GTK); "hicolor" when none is found.
pub fn desktop_icon_theme() -> String {
    static THEME: OnceLock<String> = OnceLock::new();
    THEME.get_or_init(find_icon_theme).clone()
}

/// The icon themes installed: their folder name and their name, by name. Not "hicolor"
/// (the theme under all the others), nor the themes of cursors only.
pub fn icon_themes() -> Vec<(String, String)> {
    let mut themes: Vec<(String, String)> = Vec::new();
    for base in icon_bases() {
        let Ok(entries) = std::fs::read_dir(&base) else { continue };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            if id == "hicolor" || id == "default" || themes.iter().any(|(t, _)| *t == id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path().join("index.theme")) else { continue };
            let main = ini_section(&text, "Icon Theme");
            let get = |key: &str| main.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
            let hidden = get("Hidden").is_some_and(|v| v == "true");
            if hidden || get("Directories").is_none_or(|v| v.trim().is_empty()) {
                continue;
            }
            let name = get("Name").filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
            themes.push((id, name));
        }
    }
    themes.sort_by_key(|(_, name)| name.to_lowercase());
    themes
}

fn find_icon_theme() -> String {
    if let Ok(theme) = std::env::var("RML_ICON_THEME") {
        return theme;
    }
    system_look::look().icon_theme.clone().unwrap_or_else(|| "hicolor".to_string())
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// The keys and values of the section `section` of an ini text.
fn ini_section(text: &str, section: &str) -> Vec<(String, String)> {
    let mut inside = false;
    let mut values = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == format!("[{section}]");
        } else if inside {
            if let Some((k, v)) = line.split_once('=') {
                values.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    values
}

/// The folders of the icon themes, the user's first.
fn icon_bases() -> Vec<PathBuf> {
    let mut bases = vec![home().join(".icons")];
    let data_home = match std::env::var_os("XDG_DATA_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => home().join(".local/share"),
    };
    bases.push(data_home.join("icons"));
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let data_dirs = if data_dirs.is_empty() { "/usr/local/share:/usr/share".to_string() } else { data_dirs };
    bases.extend(data_dirs.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join("icons")));
    bases.retain(|base| base.is_dir());
    bases
}

/// A folder of a theme, from its `index.theme`.
#[derive(Clone, Debug)]
struct ThemeDir {
    path: String,
    size: u32,
    min: u32,
    max: u32,
    scale: u32,
}

impl ThemeDir {
    /// How far its icons are from `size` (0: they fit), as the specification measures it.
    fn distance(&self, size: u32) -> u32 {
        if size < self.min {
            self.min - size
        } else {
            size.saturating_sub(self.max)
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Theme {
    dirs: Vec<ThemeDir>,
    parents: Vec<String>,
}

/// The theme `name`, read from the first `index.theme` found (cached).
fn theme(name: &str) -> Option<Theme> {
    static THEMES: OnceLock<Mutex<HashMap<String, Option<Theme>>>> = OnceLock::new();
    let themes = THEMES.get_or_init(Default::default);
    if let Some(theme) = themes.lock().unwrap().get(name) {
        return theme.clone();
    }
    let theme = (icon_bases().iter())
        .find_map(|base| std::fs::read_to_string(base.join(name).join("index.theme")).ok())
        .map(|text| parse_theme(&text));
    themes.lock().unwrap().insert(name.to_string(), theme.clone());
    theme
}

fn parse_theme(text: &str) -> Theme {
    let main = ini_section(text, "Icon Theme");
    let get = |key: &str| main.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default();
    let list = |value: String| value.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    let mut directories = list(get("Directories"));
    directories.extend(list(get("ScaledDirectories")));
    let dirs = (directories.into_iter())
        .filter_map(|path| {
            let section = ini_section(text, &path);
            let get = |key: &str| section.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
            let number = |key: &str| get(key).and_then(|v| v.parse::<u32>().ok());
            let size = number("Size")?;
            let (min, max) = match get("Type").as_deref() {
                Some("Fixed") => (size, size),
                Some("Scalable") => (number("MinSize").unwrap_or(size), number("MaxSize").unwrap_or(size)),
                _ => {
                    let threshold = number("Threshold").unwrap_or(2);
                    (size.saturating_sub(threshold), size + threshold)
                }
            };
            Some(ThemeDir { path, size, min, max, scale: number("Scale").unwrap_or(1) })
        })
        .collect();
    Theme { dirs, parents: list(get("Inherits")) }
}

/// The themes searched for an icon: `name`, its parents, then "hicolor".
fn theme_chain(name: &str) -> Vec<(String, Theme)> {
    fn visit(name: &str, chain: &mut Vec<(String, Theme)>) {
        if chain.iter().any(|(n, _)| n == name) {
            return;
        }
        if let Some(theme) = theme(name) {
            chain.push((name.to_string(), theme.clone()));
            for parent in &theme.parents {
                visit(parent, chain);
            }
        }
    }
    let mut chain = Vec::new();
    visit(name, &mut chain);
    visit("hicolor", &mut chain);
    chain
}

/// The file of the icon `name` of the system nearest to `size` pixels: in its icon theme,
/// then its parents, then "hicolor", then `/usr/share/pixmaps`. None elsewhere than on
/// Linux (and the BSDs).
pub fn icon_file(name: &str, size: u32) -> Option<PathBuf> {
    // By theme and name.
    type Found = HashMap<(String, u32), Option<PathBuf>>;
    static FOUND: OnceLock<Mutex<Found>> = OnceLock::new();
    let found = FOUND.get_or_init(Default::default);
    let key = (format!("{}/{name}", icon_theme()), size);
    if let Some(file) = found.lock().unwrap().get(&key) {
        return file.clone();
    }
    let file = find_icon_file(name, size);
    found.lock().unwrap().insert(key, file.clone());
    file
}

fn find_icon_file(name: &str, size: u32) -> Option<PathBuf> {
    let unix = cfg!(all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")));
    if !unix || icon_theme() == BUILT_IN_THEME {
        return None;
    }
    let bases = icon_bases();
    for (theme_name, theme) in theme_chain(&icon_theme()) {
        // The folder whose icons fit, else the nearest one.
        let mut best: Option<(u32, PathBuf)> = None;
        let mut dirs = theme.dirs.clone();
        dirs.sort_by_key(|d| (d.scale != 1, d.distance(size), d.size.abs_diff(size)));
        for dir in dirs.iter().filter(|d| d.scale == 1) {
            let distance = dir.distance(size);
            if best.as_ref().is_some_and(|(d, _)| *d <= distance) {
                break;
            }
            for base in &bases {
                for ext in ["svg", "png"] {
                    let file = base.join(&theme_name).join(&dir.path).join(format!("{name}.{ext}"));
                    if file.is_file() && best.as_ref().is_none_or(|(d, _)| distance < *d) {
                        best = Some((distance, file));
                    }
                }
            }
        }
        if let Some((_, file)) = best {
            return Some(file);
        }
    }
    ["svg", "png"].iter().map(|ext| PathBuf::from(format!("/usr/share/pixmaps/{name}.{ext}"))).find(|f| f.is_file())
}

/// The icons built in: Lucide, under the freedesktop names they stand for.
const BUILT_IN: &[(&[&str], &str)] = &[
    (&["document-edit", "edit-rename", "document-properties"], include_str!("../icons/pencil.svg")),
    (&["window-close", "edit-clear", "dialog-cancel"], include_str!("../icons/x.svg")),
    (&["edit-delete", "user-trash"], include_str!("../icons/trash-2.svg")),
    (&["list-add", "document-new"], include_str!("../icons/plus.svg")),
    (&["list-remove", "window-minimize"], include_str!("../icons/minus.svg")),
    (&["window-maximize", "media-playback-stop"], include_str!("../icons/square.svg")),
    (&["window-restore", "edit-copy"], include_str!("../icons/copy.svg")),
    (&["go-previous"], include_str!("../icons/arrow-left.svg")),
    (&["document-save"], include_str!("../icons/save.svg")),
    (&["configure", "settings-configure", "preferences-system"], include_str!("../icons/settings.svg")),
    (&["dialog-ok", "object-select"], include_str!("../icons/check.svg")),
    (&["media-playback-start"], include_str!("../icons/play.svg")),
    (&["document-open", "folder-open"], include_str!("../icons/folder-open.svg")),
    (&["edit-find", "system-search"], include_str!("../icons/search.svg")),
    (&["go-down", "arrow-down"], include_str!("../icons/chevron-down.svg")),
    (&["go-up", "arrow-up"], include_str!("../icons/chevron-up.svg")),
    (&["view-refresh"], include_str!("../icons/refresh-cw.svg")),
    (&["chronometer", "clock"], include_str!("../icons/clock.svg")),
];

/// The SVG of the built-in icon standing for `name` (its `-symbolic` variant too).
pub fn built_in_icon(name: &str) -> Option<&'static str> {
    let name = name.strip_suffix("-symbolic").unwrap_or(name);
    BUILT_IN.iter().find(|(names, _)| names.contains(&name)).map(|(_, svg)| *svg)
}

/// An image: its pixels, RGBA not premultiplied, a row after another.
pub struct Pixels {
    pub width: u16,
    pub height: u16,
    pub rgba: Vec<u8>,
}

/// The SVG `data` drawn in a square of `size` pixels, centered, its aspect kept.
pub fn render_svg(data: &[u8], size: u32) -> Option<Pixels> {
    let tree = resvg::usvg::Tree::from_data(data, &Default::default(), &Default::default()).ok()?;
    let size = size.max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = size as f32 / w.max(h);
    let transform = resvg::tiny_skia::Transform::from_row(
        scale, 0.0, 0.0, scale,
        (size as f32 - w * scale) / 2.0,
        (size as f32 - h * scale) / 2.0,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rgba = (pixmap.pixels().iter())
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Pixels { width: size as u16, height: size as u16, rgba })
}

/// The icons of the application, by name ([`add_icon`]).
fn added_icons() -> &'static Mutex<HashMap<String, Vec<u8>>> {
    static ADDED: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();
    ADDED.get_or_init(Default::default)
}

/// Add an icon of the application, an SVG or PNG file (`include_bytes!`), found by `name`
/// before those of the system. See [`crate::RmlEngine::add_icon`], which shows it where it
/// is already used.
pub fn add_icon(name: &str, file: &[u8]) {
    added_icons().lock().unwrap().insert(name.to_string(), file.to_vec());
}

/// An SVG file drawn at `size`, or a PNG one as it is.
fn image_pixels(file: &[u8], size: u32) -> Option<Pixels> {
    if !file.starts_with(b"\x89PNG") {
        return render_svg(file, size);
    }
    let image = macroquad::texture::Image::from_file_with_format(file, None).ok()?;
    Some(Pixels { width: image.width, height: image.height, rgba: image.bytes })
}

/// The pixels of the icon `name` at `size`: the one added ([`add_icon`]), else the system's,
/// else the built-in one. `tint`:
/// the color given to every pixel, their opacity kept (for a monochrome icon).
pub fn icon_pixels(name: &str, size: u32, tint: Option<Color>) -> Option<Pixels> {
    let added = added_icons().lock().unwrap().get(name).cloned();
    let mut pixels = match added.or_else(|| std::fs::read(icon_file(name, size)?).ok()) {
        Some(file) => Some(image_pixels(&file, size)?),
        None => None,
    };
    if pixels.is_none() {
        pixels = render_svg(built_in_icon(name)?.as_bytes(), size);
    }
    let mut pixels = pixels?;
    if let Some(c) = tint {
        let rgb = [c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        for px in pixels.rgba.chunks_exact_mut(4) {
            px[..3].copy_from_slice(&rgb);
            px[3] = (px[3] as f32 * c.a.clamp(0.0, 1.0)).round() as u8;
        }
    }
    Some(pixels)
}

/// The icon `name` at `size` as a texture (see [`icon_pixels`]).
pub fn icon_texture(name: &str, size: u32, tint: Option<Color>) -> Option<Texture2D> {
    let pixels = icon_pixels(name, size, tint)?;
    Some(Texture2D::from_rgba8(pixels.width, pixels.height, &pixels.rgba))
}

// ── Fonts ────────────────────────────────────────────────────────────────────

/// The fonts of the system, read once.
fn font_database() -> &'static fontdb::Database {
    static DATABASE: OnceLock<fontdb::Database> = OnceLock::new();
    DATABASE.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    })
}

/// The file of the font of `family`, regular: a family name, or `sans-serif`, `serif`,
/// `monospace`. On Linux fontconfig chooses (`fc-match`); else the font database, in which
/// the generic families are those of fontdb (Arial, Times New Roman, Courier New).
pub fn font_file(family: &str) -> Option<PathBuf> {
    font_file_styled(family, false, false)
}

/// The file of the font of `family` (see [`font_file`]) in bold, in italic: None when the
/// family has no such face (a regular one isn't given instead).
pub fn font_file_styled(family: &str, bold: bool, italic: bool) -> Option<PathBuf> {
    if cfg!(all(unix, not(target_os = "macos"))) {
        // Weights and slants of fontconfig: 200 bold, 100 italic (110 oblique).
        let pattern = match (bold, italic) {
            (false, false) => format!("{family}:style=Regular"),
            _ => format!("{family}:weight={}:slant={}", if bold { 200 } else { 80 }, if italic { 100 } else { 0 }),
        };
        let out = std::process::Command::new("fc-match")
            .args(["--format=%{file}\n%{weight}\n%{slant}", &pattern])
            .output();
        if let Ok(out) = out {
            let out = String::from_utf8_lossy(&out.stdout).into_owned();
            let mut lines = out.lines();
            let file = PathBuf::from(lines.next().unwrap_or_default().trim());
            let number = |s: Option<&str>| s.and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(0.0);
            let (weight, slant) = (number(lines.next()), number(lines.next()));
            // The face found, not a regular one in its place.
            let styled = (!bold || weight >= 180.0) && (!italic || slant >= 100.0);
            // fc-match gives its default for an unknown family: only a generic one, or the
            // family asked, is taken.
            let generic = ["sans-serif", "serif", "monospace", "sans", "mono"].contains(&family);
            let named = || {
                let out = std::process::Command::new("fc-match").args(["--format=%{family}", family]).output();
                out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).split(',').any(|f| f.eq_ignore_ascii_case(family)))
            };
            if file.is_file() && styled && (generic || named()) {
                return Some(file);
            }
        }
    }
    let db = font_database();
    let families = [match family {
        "sans-serif" | "sans" => fontdb::Family::SansSerif,
        "serif" => fontdb::Family::Serif,
        "monospace" | "mono" => fontdb::Family::Monospace,
        name => fontdb::Family::Name(name),
    }];
    let query = fontdb::Query {
        families: &families,
        weight: if bold { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL },
        style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
        ..Default::default()
    };
    let id = db.query(&query)?;
    let face = db.face(id)?;
    if (bold && face.weight.0 < 600) || (italic && face.style == fontdb::Style::Normal) {
        return None;
    }
    match db.face_source(id) {
        // The first font of a file: macroquad reads no other.
        Some((fontdb::Source::File(path), 0)) => Some(path),
        _ => None,
    }
}

/// The size of the font of the desktop, in pixels (at 96 dpi), as the crate `system_look`
/// reads it; None when none is found.
pub fn desktop_font_size() -> Option<f32> {
    system_look::look().font.as_ref().map(system_look::Font::pixels)
}

/// The families of the fonts of the system that can be used: a regular face, first in its
/// file (macroquad reads no other). By name.
pub fn font_families() -> Vec<String> {
    let db = font_database();
    let mut families: Vec<String> = (db.faces())
        .filter(|face| face.index == 0 && face.style == fontdb::Style::Normal && face.weight == fontdb::Weight::NORMAL)
        .filter(|face| matches!(face.source, fontdb::Source::File(_)))
        .filter_map(|face| face.families.first().map(|(family, _)| family.clone()))
        .collect();
    families.sort_by_key(|f| f.to_lowercase());
    families.dedup();
    families
}

/// The bytes of the font of `family` (see [`font_file`]).
pub fn font_bytes(family: &str) -> Option<Vec<u8>> {
    std::fs::read(font_file(family)?).ok()
}

/// The characters of a font, by ranges of code points.
#[derive(Debug, Default)]
pub struct CharSet(Vec<(u32, u32)>);

impl CharSet {
    /// Those of the first font of `bytes` that it draws, with outlines (not a font of
    /// pictures only, as color emoji, which macroquad doesn't draw): None for another.
    pub fn of(bytes: &[u8]) -> Option<CharSet> {
        let face = ttf_parser::Face::parse(bytes, 0).ok()?;
        let tables = face.tables();
        if tables.glyf.is_none() && tables.cff.is_none() && tables.cff2.is_none() {
            return None;
        }
        let mut points = Vec::new();
        for subtable in tables.cmap?.subtables.into_iter().filter(|s| s.is_unicode()) {
            subtable.codepoints(|c| {
                if subtable.glyph_index(c).is_some_and(|g| g.0 != 0) {
                    points.push(c);
                }
            });
        }
        points.sort_unstable();
        points.dedup();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for c in points {
            match ranges.last_mut() {
                Some((_, end)) if *end + 1 == c => *end = c,
                _ => ranges.push((c, c)),
            }
        }
        Some(CharSet(ranges))
    }

    pub fn contains(&self, ch: char) -> bool {
        let c = ch as u32;
        let i = self.0.partition_point(|(start, _)| *start <= c);
        i > 0 && self.0[i - 1].1 >= c
    }
}

/// The file of a font of the system that has `ch`, for a text whose font doesn't: on Linux the
/// first of fontconfig's fonts for sans-serif (`fc-match -s`) that has it, else the first of
/// the font database, some families of the system first. Each file is read once; None,
/// remembered, when none has it.
pub fn fallback_file(ch: char) -> Option<PathBuf> {
    static FOUND: OnceLock<Mutex<HashMap<char, Option<PathBuf>>>> = OnceLock::new();
    type Sets = Vec<(PathBuf, Option<CharSet>)>;
    static SETS: OnceLock<Mutex<Sets>> = OnceLock::new();
    let found = FOUND.get_or_init(Default::default);
    if let Some(file) = found.lock().unwrap().get(&ch) {
        return file.clone();
    }
    let sets = SETS.get_or_init(|| Mutex::new(fallback_candidates().into_iter().map(|f| (f, None)).collect()));
    let mut sets = sets.lock().unwrap();
    let mut file = None;
    for (path, set) in sets.iter_mut() {
        if set.is_none() {
            // Read once: an empty set for a file that can't be.
            *set = Some(std::fs::read(&*path).ok().and_then(|bytes| CharSet::of(&bytes)).unwrap_or_default());
        }
        if set.as_ref().is_some_and(|set| set.contains(ch)) {
            file = Some(path.clone());
            break;
        }
    }
    found.lock().unwrap().insert(ch, file.clone());
    file
}

/// The files where [`fallback_file`] looks, in order.
fn fallback_candidates() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    if cfg!(all(unix, not(target_os = "macos"))) {
        let out = std::process::Command::new("fc-match").args(["-s", "--format=%{file}\n", "sans-serif"]).output();
        if let Ok(out) = out {
            files.extend(String::from_utf8_lossy(&out.stdout).lines().map(PathBuf::from));
        }
    }
    // Families of Windows and macOS with many characters, then all the others.
    const FIRST: &[&str] = &[
        "Segoe UI", "Segoe UI Symbol", "Segoe UI Emoji", "Microsoft YaHei", "Yu Gothic UI", "Malgun Gothic", "Nirmala UI",
        "Helvetica Neue", "Apple Symbols", "PingFang SC", "Hiragino Sans", "Arial Unicode MS", "Noto Sans",
    ];
    let db = font_database();
    let rank = |face: &fontdb::FaceInfo| {
        let family = face.families.first().map(|(f, _)| f.as_str()).unwrap_or_default();
        FIRST.iter().position(|f| *f == family).unwrap_or(FIRST.len())
    };
    let mut faces: Vec<&fontdb::FaceInfo> = db.faces().filter(|face| face.index == 0).collect();
    faces.sort_by_key(|face| (rank(face), face.style != fontdb::Style::Normal, face.weight != fontdb::Weight::NORMAL));
    for face in faces {
        if let fontdb::Source::File(path) = &face.source {
            if !files.contains(path) {
                files.push(path.clone());
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_char_set_has_its_ranges() {
        let set = CharSet(vec![(65, 90), (200, 200)]);
        assert!(set.contains('A') && set.contains('Z') && set.contains('\u{c8}'));
        assert!(!set.contains('a') && !set.contains('@') && !set.contains('\u{c9}'));
        assert!(!CharSet::default().contains('A'));
        // The font of the examples: Latin, not CJK.
        let noto = std::fs::read("../rml_example/NotoSans-Regular.ttf").unwrap();
        let set = CharSet::of(&noto).unwrap();
        assert!(set.contains('é') && !set.contains('中'));
    }

    #[test]
    fn a_theme_is_read_from_its_index() {
        let theme = parse_theme(
            "[Icon Theme]\nInherits=hicolor\nDirectories=16x16/actions,scalable/actions\n\n\
             [16x16/actions]\nSize=16\nType=Fixed\n\n\
             [scalable/actions]\nSize=16\nType=Scalable\nMinSize=8\nMaxSize=512\n",
        );
        assert_eq!(theme.parents, ["hicolor"]);
        assert_eq!(theme.dirs.len(), 2);
        assert_eq!((theme.dirs[0].distance(16), theme.dirs[0].distance(22)), (0, 6));
        assert_eq!((theme.dirs[1].distance(64), theme.dirs[1].distance(4)), (0, 4));
    }

    #[test]
    fn an_icon_added_is_found_by_its_name() {
        assert!(icon_pixels("rml-test-logo", 16, None).is_none());
        add_icon("rml-test-logo", br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#ff8000"/></svg>"##);
        let icon = icon_pixels("rml-test-logo", 16, None).unwrap();
        assert_eq!((icon.width, icon.height, &icon.rgba[..4]), (16, 16, &[255, 128, 0, 255][..]));
    }

    #[test]
    fn the_built_in_icons_are_drawn() {
        assert!(built_in_icon("edit-delete-symbolic").is_some());
        let pixels = render_svg(built_in_icon("window-close").unwrap().as_bytes(), 24).unwrap();
        assert_eq!((pixels.width, pixels.height, pixels.rgba.len()), (24, 24, 24 * 24 * 4));
        assert!(pixels.rgba.chunks(4).any(|p| p[3] > 0), "something is drawn");
        let tinted = icon_pixels("no-such-icon-of-rml-hopefully", 16, None);
        assert!(tinted.is_none());
    }
}

//! Light/dark, accent, wallpaper, glass effect and Harbor's own saved design.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use super::*;
use crate::theme::Mode;

/// Set the wallpaper for light, dark and the lock screen from a local file.
pub fn set_wallpaper(path: &str) -> bool {
    let uri = if path.starts_with("file://") {
        path.to_owned()
    } else {
        format!("file://{}", path.replace(' ', "%20"))
    };
    let mut ok = true;
    for (schema, key) in [
        ("org.gnome.desktop.background", "picture-uri"),
        ("org.gnome.desktop.background", "picture-uri-dark"),
        ("org.gnome.desktop.screensaver", "picture-uri"),
    ] {
        ok = gsettings_set_string(schema, key, &uri) && ok;
    }
    ok
}

/// Separate pictures for light and dark mode (the lock screen gets the light one).
pub fn set_wallpaper_pair(light: &str, dark: &str) -> bool {
    let uri = |p: &str| format!("file://{}", p.replace(' ', "%20"));
    let mut ok = gsettings_set_string("org.gnome.desktop.background", "picture-uri", &uri(light));
    ok = gsettings_set_string(
        "org.gnome.desktop.background",
        "picture-uri-dark",
        &uri(dark),
    ) && ok;
    ok = gsettings_set_string("org.gnome.desktop.screensaver", "picture-uri", &uri(light)) && ok;
    ok
}

pub struct Appearance {
    pub mode: Mode,
    pub accent_name: String,
    pub accent: Option<(u8, u8, u8)>,
}

pub const GNOME_ACCENTS: [(&str, (u8, u8, u8)); 9] = [
    ("blue", (0x35, 0x84, 0xE4)),
    ("teal", (0x21, 0x90, 0xA4)),
    ("green", (0x3A, 0x94, 0x4A)),
    ("yellow", (0xC8, 0x88, 0x00)),
    ("orange", (0xED, 0x5B, 0x00)),
    ("red", (0xE6, 0x2D, 0x42)),
    ("pink", (0xD5, 0x61, 0x99)),
    ("purple", (0x91, 0x41, 0xAC)),
    ("slate", (0x6F, 0x83, 0x96)),
];

pub fn appearance() -> Appearance {
    let scheme = sh("gsettings get org.gnome.desktop.interface color-scheme")
        .trim_matches('\'')
        .to_owned();
    let theme = sh("gsettings get org.gnome.desktop.interface gtk-theme")
        .trim_matches('\'')
        .to_lowercase();
    let mode = if scheme == "prefer-dark" || (scheme.is_empty() && theme.contains("dark")) {
        Mode::Dark
    } else if scheme == "prefer-light" {
        Mode::Light
    } else if scheme.is_empty() {
        // No desktop bus at all: assume dark so the app still looks right.
        Mode::Dark
    } else {
        Mode::Light
    };

    let mut accent_name = sh("gsettings get org.gnome.desktop.interface accent-color")
        .trim_matches('\'')
        .to_owned();
    if accent_name.is_empty() {
        // Older desktops encode the accent in the theme name (Yaru-blue).
        accent_name = theme.rsplit('-').next().unwrap_or("").to_owned();
    }
    let accent = GNOME_ACCENTS
        .iter()
        .find(|(name, _)| *name == accent_name)
        .map(|(_, rgb)| *rgb);

    Appearance {
        mode,
        accent_name,
        accent,
    }
}

/// Where the chosen interface design is remembered between launches.
pub(crate) fn design_path() -> Option<std::path::PathBuf> {
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    Some(base.join("reefora-settings").join("ui"))
}

/// `~/.config/harbor/<name>`: settings shared by every Harbor app.
pub(crate) fn harbor_path(name: &str) -> Option<PathBuf> {
    design_path().and_then(|p| p.parent()?.parent().map(|c| c.join("harbor").join(name)))
}

/// Write a shared config file atomically (temp file + rename), so the Python
/// apps never read half a file. A failure is logged and returns false.
pub(crate) fn write_config(path: Option<PathBuf>, text: &str) -> bool {
    let Some(path) = path else {
        return false;
    };
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|_| fs::write(&tmp, text))
        .and_then(|_| fs::rename(&tmp, &path));
    if let Err(e) = &result {
        eprintln!("reefora-settings: cannot write {}: {e}", path.display());
        let _ = fs::remove_file(&tmp);
    }
    result.is_ok()
}

/// Where a glass style is set: the desktop (Fusion Desk, "global"), every
/// Harbor app, or one app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlassScope {
    Global,
    Harbor,
    Settings,
    Files,
    TaskManager,
    // The user's other apps read the same files (PLANNER-SPEC.md).
    AppHub,
    Draco,
    Astra,
    SysMic,
    Extendo,
    AndroidDesk,
    Pdf,
}

impl GlassScope {
    pub const ALL: [GlassScope; 12] = [
        GlassScope::Global,
        GlassScope::Harbor,
        GlassScope::Settings,
        GlassScope::Files,
        GlassScope::TaskManager,
        GlassScope::AppHub,
        GlassScope::Draco,
        GlassScope::Astra,
        GlassScope::SysMic,
        GlassScope::Extendo,
        GlassScope::AndroidDesk,
        GlassScope::Pdf,
    ];

    /// The apps offered under "Per app": those that read their file. Reefora
    /// Files and Reefora Fetch have themes of their own; Extendo and Android
    /// Desk are part of Reefora Drop now.
    pub const APPS: [GlassScope; 6] = [
        GlassScope::Settings,
        GlassScope::TaskManager,
        GlassScope::AppHub,
        GlassScope::Astra,
        GlassScope::SysMic,
        GlassScope::Pdf,
    ];

    /// Paints with every glass value (material, glare, shadow, strengths).
    pub fn full(self) -> bool {
        matches!(self, GlassScope::Global | GlassScope::Settings)
    }

    /// Paints the other glass styles too, not only Lumina Glass.
    pub fn styles(self) -> bool {
        self.full() || matches!(self, GlassScope::TaskManager | GlassScope::Astra)
    }

    /// Has the Lumina style and colours. Reefora Tasks uses the accent colour.
    pub fn lumina(self) -> bool {
        self != GlassScope::TaskManager
    }

    pub fn opacity(self) -> bool {
        self.full() || matches!(self, GlassScope::AppHub | GlassScope::Astra)
    }

    pub fn rim(self) -> bool {
        self.full() || self == GlassScope::Astra
    }

    pub fn label(self) -> &'static str {
        match self {
            GlassScope::Global => "Global",
            GlassScope::Harbor => "All Reefora apps",
            GlassScope::Settings => "Settings",
            GlassScope::Files => "Files",
            GlassScope::TaskManager => "Tasks",
            GlassScope::AppHub => "Hub",
            GlassScope::Draco => "Fetch",
            GlassScope::Astra => "Player",
            GlassScope::SysMic => "SysMic Recorder",
            GlassScope::Extendo => "Extendo",
            GlassScope::AndroidDesk => "Android Desk",
            GlassScope::Pdf => "PDF",
        }
    }

    /// The scope this one follows when it has no values of its own. Every
    /// app follows Global: the "All Harbor apps" scope is no longer offered
    /// and always follows Global (see `harbor_scope_follows_global`).
    pub fn parent(self) -> Option<GlassScope> {
        match self {
            GlassScope::Global => None,
            _ => Some(GlassScope::Global),
        }
    }

    /// `~/.config/harbor/<file>`; Python apps read the same files.
    pub(crate) fn file(self) -> &'static str {
        match self {
            GlassScope::Global => "glass-global",
            GlassScope::Harbor => "glass",
            GlassScope::Settings => "glass-settings",
            GlassScope::Files => "glass-files",
            GlassScope::TaskManager => "glass-taskmgr",
            GlassScope::AppHub => "glass-apphub",
            GlassScope::Draco => "glass-draco",
            GlassScope::Astra => "glass-astra",
            GlassScope::SysMic => "glass-sysmic",
            GlassScope::Extendo => "glass-extendo",
            GlassScope::AndroidDesk => "glass-android-desk",
            GlassScope::Pdf => "glass-inkwell-pdf",
        }
    }
}

/// A scope's own values; `None` follows its parent scope. All Harbor apps
/// start with glass off; each app starts following them.
pub fn scope_glass(scope: GlassScope) -> Option<crate::theme::Glass> {
    use crate::theme::Glass;
    if scope == GlassScope::Global {
        return Some(global_glass());
    }
    let mut text = harbor_path(scope.file()).and_then(|p| fs::read_to_string(p).ok());
    if text.is_none() && scope == GlassScope::Settings {
        // 0.5.18 previews kept this app's choice next to its design file.
        text = design_path().and_then(|p| fs::read_to_string(p.with_file_name("glass")).ok());
    }
    let text = text.as_deref().map(str::trim)?;
    if ["", "global", "harbor"]
        .iter()
        .any(|w| text.eq_ignore_ascii_case(w))
    {
        return None;
    }
    let (glass, ignored, used) = Glass::parse_checked(text);
    for line in &ignored {
        eprintln!("reefora-settings: {}: ignored line {line:?}", scope.file());
    }
    if !used {
        eprintln!(
            "reefora-settings: {} has no usable line: following Global",
            scope.file()
        );
        return None;
    }
    Some(glass)
}

/// Save a scope's values, or make it follow its parent (`None`). The global
/// scope is Fusion Desk's own glass settings when it is installed.
pub fn save_scope_glass(scope: GlassScope, glass: Option<crate::theme::Glass>) -> bool {
    if scope == GlassScope::Global {
        let glass = glass.unwrap_or_default();
        write_config(harbor_path(scope.file()), &glass.to_text());
        return !crate::desktop::fusion_installed() || crate::desktop::set_fusion_glass(&glass);
    }
    // every scope follows Global now; "global" in an app file reads the
    // Harbor scope file, which harbor_scope_follows_global keeps at "global"
    let follow = "global";
    let text = glass
        .map(|g| g.to_text())
        .unwrap_or_else(|| follow.to_owned());
    write_config(harbor_path(scope.file()), &text);
    true
}

/// The apps read `glass-<app>` first and fall back to the "All Harbor apps"
/// file `glass`. Settings no longer offers that scope, so make it follow
/// Global. Own values found there are copied into every app that followed
/// them first, so no app changes look. A missing file (glass off for the
/// apps that followed it) simply becomes "follow Global".
pub fn harbor_scope_follows_global() {
    let Some(path) = harbor_path(GlassScope::Harbor.file()) else {
        return;
    };
    let text = fs::read_to_string(&path).ok();
    let own = match text.as_deref().map(str::trim) {
        Some("global") => return,
        None | Some("") | Some("harbor") => None,
        Some(t) => Some(t.to_owned()),
    };
    if let Some(values) = own {
        for scope in &GlassScope::ALL[2..] {
            let Some(p) = harbor_path(scope.file()) else {
                continue;
            };
            let follows = matches!(
                fs::read_to_string(&p).ok().as_deref().map(str::trim),
                None | Some("") | Some("global") | Some("harbor")
            );
            if follows {
                write_config(Some(p), &values);
            }
        }
    }
    write_config(Some(path), "global");
}

/// The desktop's glass: Fusion Desk's settings, or Harbor's copy of them
/// when Fusion Desk is not installed.
/// A Fusion Desk older than v49 has no Lumina keys: those come from
/// `glass-global` then (same rule as planner_glass.py and Extendo).
pub fn global_glass() -> crate::theme::Glass {
    let file = harbor_path(GlassScope::Global.file())
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|t| crate::theme::Glass::from_text(&t));
    match crate::desktop::fusion_glass() {
        Some((mut glass, has_lumina)) => {
            if let (false, Some(f)) = (has_lumina, file) {
                glass.lumina = f.lumina;
                glass.lumina_colours = f.lumina_colours;
                glass.lumina_colour = f.lumina_colour;
                glass.lumina_intensity = f.lumina_intensity;
            }
            glass
        }
        None => file.unwrap_or_default(),
    }
}

/// The values a scope paints with: its own, else its parent's, and so on.
/// `own` gives a scope's own values (the files, or App's cached copy).
pub fn resolve_from(
    scope: GlassScope,
    own: impl Fn(GlassScope) -> Option<crate::theme::Glass>,
) -> crate::theme::Glass {
    let mut at = scope;
    loop {
        if let Some(g) = own(at) {
            return g;
        }
        match at.parent() {
            Some(p) => at = p,
            None => return crate::theme::Glass::OFF,
        }
    }
}

/// The glass this app paints with. `REEFORA_SETTINGS_GLASS` (`off`, `glossy`,
/// `liquid` or `key=value,...`) overrides it for screenshot runs.
pub fn effective_glass() -> crate::theme::Glass {
    if let Ok(v) = std::env::var("REEFORA_SETTINGS_GLASS") {
        return crate::theme::Glass::from_text(&v);
    }
    resolve_from(GlassScope::Settings, scope_glass)
}

/// Whether the Settings window opens see-through. By default it is solid,
/// like Craft Suite, so GNOME draws its border and shadow and the cards
/// carry the glass. `REEFORA_SETTINGS_SEE_THROUGH=1` opens it see-through
/// when the glass asks for it and Fusion Desk blurs what is behind.
pub fn glass_window() -> bool {
    std::env::var("REEFORA_SETTINGS_SEE_THROUGH").is_ok_and(|v| v != "0")
        && effective_glass().see_through()
        && crate::desktop::fusion_blurs_windows()
}

/// Whether the Windows 10 home cards list their pages. On unless turned off;
/// `REEFORA_SETTINGS_HOME_LINKS=0|1` overrides it for screenshot runs.
pub fn saved_home_links() -> bool {
    if let Ok(value) = std::env::var("REEFORA_SETTINGS_HOME_LINKS") {
        return value != "0";
    }
    design_path()
        .and_then(|p| fs::read_to_string(p.with_file_name("home-links")).ok())
        .map(|text| text.trim() != "off")
        .unwrap_or(true)
}

pub fn save_home_links(on: bool) {
    if std::env::var("REEFORA_SETTINGS_HOME_LINKS").is_ok() {
        return;
    }
    let Some(path) = design_path().map(|p| p.with_file_name("home-links")) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, if on { "on" } else { "off" });
}

/// Recently accessed pages, newest first, one `View::key` per line.
pub fn saved_recent() -> Vec<crate::app::View> {
    design_path()
        .and_then(|p| fs::read_to_string(p.with_file_name("recent")).ok())
        .map(|text| {
            text.lines()
                .filter_map(crate::app::View::from_key)
                .collect()
        })
        .unwrap_or_default()
}

pub fn save_recent(views: &[crate::app::View]) {
    if std::env::var("REEFORA_SETTINGS_VIEW").is_ok() {
        return; // screenshot and test runs leave the list alone
    }
    let Some(path) = design_path().map(|p| p.with_file_name("recent")) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let text: String = views
        .iter()
        .filter_map(|v| v.key())
        .map(|k| k + "\n")
        .collect();
    let _ = fs::write(path, text);
}

/// Accent or Colourful icons. `REEFORA_SETTINGS_LOOK=accent|colourful`
/// overrides it for screenshot runs.
pub fn saved_look() -> crate::theme::Look {
    if let Some(look) = std::env::var("REEFORA_SETTINGS_LOOK")
        .ok()
        .and_then(|v| crate::theme::Look::from_key(&v))
    {
        return look;
    }
    design_path()
        .and_then(|p| fs::read_to_string(p.with_file_name("look")).ok())
        .and_then(|text| crate::theme::Look::from_key(&text))
        .unwrap_or_default()
}

pub fn save_look(look: crate::theme::Look) {
    if std::env::var("REEFORA_SETTINGS_LOOK").is_ok() {
        return;
    }
    let Some(path) = design_path().map(|p| p.with_file_name("look")) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, look.key());
}

/// The interface design chosen in Personalisation. `REEFORA_SETTINGS_UI`
/// overrides the saved choice (used by the screenshot and test runs).
pub fn saved_design() -> Option<crate::theme::Design> {
    if let Ok(value) = std::env::var("REEFORA_SETTINGS_UI") {
        if let Some(design) = crate::theme::Design::from_key(&value) {
            return Some(design);
        }
    }
    let text = fs::read_to_string(design_path()?).ok()?;
    crate::theme::Design::from_key(&text)
}

/// Remember the interface design. The environment override is a test hook, so
/// it is deliberately not written back.
pub fn save_design(design: crate::theme::Design) {
    if std::env::var("REEFORA_SETTINGS_UI").is_ok() {
        return;
    }
    let Some(path) = design_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, design.key());
}

pub fn set_color_scheme(mode: Mode) -> bool {
    let value = match mode {
        Mode::Dark => "prefer-dark",
        Mode::Light => "prefer-light",
    };
    Command::new("gsettings")
        .args(["set", "org.gnome.desktop.interface", "color-scheme", value])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Apply the closest GNOME accent to the desktop (Ubuntu 24.10+ key).
pub fn set_accent(r: u8, g: u8, b: u8) -> bool {
    if !command_exists("gsettings") {
        return false;
    }
    let name = GNOME_ACCENTS
        .iter()
        .min_by_key(|(_, rgb)| {
            let dr = rgb.0 as i32 - r as i32;
            let dg = rgb.1 as i32 - g as i32;
            let db = rgb.2 as i32 - b as i32;
            dr * dr + dg * dg + db * db
        })
        .map(|(name, _)| *name)
        .unwrap_or("blue");
    Command::new("gsettings")
        .args(["set", "org.gnome.desktop.interface", "accent-color", name])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

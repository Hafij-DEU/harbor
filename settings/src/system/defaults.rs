//! "Restore Ubuntu defaults": the GNOME settings each Settings page shows or
//! changes, and resetting them to the values Ubuntu ships
//! (`gsettings reset`, which drops the user's override so the schema
//! default — Ubuntu's — applies again).

use std::process::Command;

pub type Key = (&'static str, &'static str);

const COLOR: &str = "org.gnome.settings-daemon.plugins.color";
const POWER: &str = "org.gnome.settings-daemon.plugins.power";
const IFACE: &str = "org.gnome.desktop.interface";
const MOUSE: &str = "org.gnome.desktop.peripherals.mouse";
const TOUCHPAD: &str = "org.gnome.desktop.peripherals.touchpad";

pub const DISPLAY: &[Key] = &[
    (COLOR, "night-light-enabled"),
    (COLOR, "night-light-schedule-automatic"),
    (COLOR, "night-light-schedule-from"),
    (COLOR, "night-light-schedule-to"),
    (COLOR, "night-light-temperature"),
];

pub const NOTIFICATIONS: &[Key] = &[
    ("org.gnome.desktop.notifications", "show-banners"),
    ("org.gnome.desktop.notifications", "show-in-lock-screen"),
];

pub const POWER_KEYS: &[Key] = &[
    (POWER, "lid-close-ac-action"),
    (POWER, "lid-close-battery-action"),
    (POWER, "power-button-action"),
    (POWER, "power-saver-profile-on-low-battery"),
    (POWER, "sleep-inactive-ac-type"),
    (POWER, "sleep-inactive-battery-type"),
    (POWER, "sleep-inactive-ac-timeout"),
    (POWER, "sleep-inactive-battery-timeout"),
    ("org.gnome.desktop.session", "idle-delay"),
    (IFACE, "show-battery-percentage"),
];

pub const POINTER: &[Key] = &[
    (MOUSE, "speed"),
    (MOUSE, "natural-scroll"),
    (MOUSE, "left-handed"),
    (TOUCHPAD, "speed"),
    (TOUCHPAD, "tap-to-click"),
    (TOUCHPAD, "natural-scroll"),
    (TOUCHPAD, "two-finger-scrolling-enabled"),
    (TOUCHPAD, "disable-while-typing"),
    (IFACE, "cursor-size"),
];

pub const KEYBOARD: &[Key] = &[
    ("org.gnome.desktop.peripherals.keyboard", "repeat"),
    ("org.gnome.desktop.peripherals.keyboard", "delay"),
    ("org.gnome.desktop.peripherals.keyboard", "repeat-interval"),
];

pub const PERSONALISATION: &[Key] = &[
    (IFACE, "color-scheme"),
    (IFACE, "accent-color"),
    ("org.gnome.desktop.background", "picture-uri"),
    ("org.gnome.desktop.background", "picture-uri-dark"),
    ("org.gnome.desktop.screensaver", "picture-uri"),
];

pub const ACCESSIBILITY: &[Key] = &[
    (IFACE, "text-scaling-factor"),
    (IFACE, "enable-animations"),
    ("org.gnome.desktop.a11y.keyboard", "stickykeys-enable"),
    ("org.gnome.desktop.a11y.keyboard", "mousekeys-enable"),
    ("org.gnome.desktop.wm.preferences", "visual-bell"),
];

pub const PRIVACY: &[Key] = &[
    ("org.gnome.desktop.privacy", "disable-camera"),
    ("org.gnome.desktop.privacy", "disable-microphone"),
    ("org.gnome.desktop.privacy", "remember-recent-files"),
    ("org.gnome.desktop.privacy", "remove-old-temp-files"),
    ("org.gnome.desktop.privacy", "report-technical-problems"),
    ("org.gnome.system.location", "enabled"),
    ("org.gnome.desktop.screensaver", "lock-enabled"),
];

pub const TIME_LANGUAGE: &[Key] = &[
    (IFACE, "clock-format"),
    (IFACE, "clock-show-date"),
    (IFACE, "clock-show-seconds"),
    (IFACE, "clock-show-weekday"),
];

pub const NETWORK: &[Key] = &[
    ("org.gnome.system.proxy", "mode"),
    ("org.gnome.system.proxy", "ignore-hosts"),
    ("org.gnome.system.proxy.http", "host"),
    ("org.gnome.system.proxy.http", "port"),
    ("org.gnome.system.proxy.socks", "host"),
    ("org.gnome.system.proxy.socks", "port"),
];

/// Extensions page: Ubuntu's own set of extensions on, every other one off.
pub const EXTENSIONS: &[Key] = &[
    ("org.gnome.shell", "enabled-extensions"),
    ("org.gnome.shell", "disabled-extensions"),
];

/// Apps > Default apps: drop the user's own default-app choices
/// (`[Default Applications]` in ~/.config/mimeapps.list) so Ubuntu's system
/// defaults apply again. The old file is kept next to it as
/// `mimeapps.list.before-ubuntu-defaults`. Returns how many choices were removed.
pub fn reset_default_apps() -> Result<usize, String> {
    let Some(home) = std::env::var_os("HOME") else {
        return Err("No home folder".to_owned());
    };
    let path = std::path::Path::new(&home).join(".config/mimeapps.list");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(0);
    };
    let (kept, removed) = without_default_apps(&text);
    if removed == 0 {
        return Ok(0);
    }
    let backup = path.with_file_name("mimeapps.list.before-ubuntu-defaults");
    std::fs::copy(&path, &backup).map_err(|e| format!("Could not back up mimeapps.list: {e}"))?;
    std::fs::write(&path, kept).map_err(|e| format!("Could not write mimeapps.list: {e}"))?;
    Ok(removed)
}

/// The file without its `[Default Applications]` entries, and how many there were.
fn without_default_apps(text: &str) -> (String, usize) {
    let mut out = String::new();
    let mut inside = false;
    let mut removed = 0;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[Default Applications]";
        } else if inside && t.contains('=') && !t.starts_with('#') {
            removed += 1;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    (out, removed)
}

/// Reset every key; keys whose schema is not installed are skipped.
/// Returns how many could not be reset.
pub fn reset(keys: &[Key]) -> usize {
    keys.iter()
        .filter(|(schema, key)| {
            !Command::new("gsettings")
                .args(["reset", schema, key])
                .status()
                .is_ok_and(|s| s.success())
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_apps_section_emptied() {
        let text = "[Added Associations]\ntext/plain=a.desktop;\n\n[Default Applications]\n\
                    text/html=firefox.desktop\nx-scheme-handler/http=firefox.desktop\n";
        let (out, n) = without_default_apps(text);
        assert_eq!(n, 2);
        assert!(out.contains("[Default Applications]"));
        assert!(out.contains("text/plain=a.desktop;"));
        assert!(!out.contains("firefox"));
    }

    #[test]
    fn no_duplicate_keys_per_page() {
        for page in [
            DISPLAY,
            NOTIFICATIONS,
            POWER_KEYS,
            POINTER,
            KEYBOARD,
            PERSONALISATION,
            ACCESSIBILITY,
            PRIVACY,
            TIME_LANGUAGE,
            NETWORK,
            EXTENSIONS,
        ] {
            let mut seen = std::collections::HashSet::new();
            for k in page {
                assert!(seen.insert(k), "duplicate {k:?}");
                assert!(k.0.starts_with("org.gnome.") && !k.1.is_empty());
            }
        }
    }
}

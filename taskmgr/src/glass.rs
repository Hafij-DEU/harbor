//! The glass choice of this app: `~/.config/harbor/glass-taskmgr`. Settings
//! here and Reefora Settings change the same file.
use super::*;

pub const CHOICES: [(&str, &str); 11] = [
    ("global", "Same as global"),
    ("off", "Off"),
    ("soft", "Soft"),
    ("clear", "Clear"),
    ("frosted", "Frosted"),
    ("gel", "Gel"),
    ("tinted", "Tinted"),
    ("smoke", "Smoke"),
    ("halo", "Halo"),
    ("glow", "Glow"),
    ("planner", "Lumina Glass"),
];

pub fn path() -> PathBuf {
    config().join("harbor/glass-taskmgr")
}

/// The choice a file holds.
pub fn choice(text: &str) -> String {
    let text = text.to_ascii_lowercase();
    let get = |key: &str| text.lines().rev().find_map(|l| l.trim().strip_prefix(key));
    match (get("effect="), get("style=")) {
        (None, None) => "global",
        (Some("off"), _) => "off",
        (Some("soft"), _) => "soft",
        (_, style) => style.unwrap_or("frosted"),
    }
    .to_owned()
}

/// `text` with a new choice. The other values (Lumina colours, opacity, ...)
/// stay as Reefora Settings wrote them.
pub fn with_choice(text: &str, choice: &str) -> String {
    let (effect, style) = match choice {
        "global" => return "global\n".into(),
        "off" => ("OFF", None),
        "soft" => ("SOFT", None),
        style => ("STRONG", Some(style.to_uppercase())),
    };
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| l.contains('=') && !l.starts_with("effect="))
        .filter(|l| style.is_none() || !l.starts_with("style="))
        .map(String::from)
        .collect();
    lines.push(format!("effect={effect}"));
    lines.extend(style.map(|s| format!("style={s}")));
    lines.join("\n") + "\n"
}

/// Restyle at once when Reefora Settings changes the glass.
pub fn watch(changed: impl Fn() + 'static) {
    let folder = gio::File::for_path(config().join("harbor"));
    if let Ok(m) = folder.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
        m.connect_changed(move |_, file, other, _| {
            let glass = |f: &gio::File| {
                f.basename().is_some_and(|n| {
                    ["glass", "glass-global", "glass-taskmgr"].iter().any(|g| n.as_os_str() == *g)
                })
            };
            if glass(file) || other.is_some_and(glass) {
                changed()
            }
        });
        // It has to live as long as the app.
        std::mem::forget(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choices_round_trip_and_keep_other_values() {
        let old = "effect=STRONG\nstyle=PLANNER\nopacity=60\nlumina=COLOURFUL\n";
        assert_eq!(choice(old), "planner");
        for (key, _) in CHOICES {
            let new = with_choice(old, key);
            assert_eq!(choice(&new), key);
            assert_eq!(new.contains("opacity=60"), key != "global");
        }
        // Off and back on keeps the style.
        assert!(with_choice(old, "off").contains("style=PLANNER"));
        assert_eq!(choice("harbor"), "global");
        assert_eq!(choice(""), "global");
    }
}

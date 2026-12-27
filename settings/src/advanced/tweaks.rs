//! Reading and changing the tweaks of `catalog.rs`. User tweaks run as the
//! user; root tweaks arrive as operation names (`tweak-apply:ID`), so the
//! root side only ever runs commands from the catalogue.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::catalog::{Kind, Tweak, TWEAKS};
use crate::native::{self, exec, files, run, run_log, say};

fn find(id: &str) -> Option<&'static Tweak> {
    TWEAKS.iter().find(|t| t.id == id)
}

/// The tweaks this PC has, with whether each is on now.
pub fn read() -> Vec<(&'static Tweak, bool)> {
    native::parallel(TWEAKS, 8, |t| available(t).then(|| applied(t)))
        .into_iter()
        .zip(TWEAKS)
        .filter_map(|(on, t)| Some((t, on?)))
        .collect()
}

/// `systemctl is-enabled`, or `None` when there is no such unit.
fn unit_state(unit: &str, user: bool) -> Option<String> {
    let mut argv = vec!["systemctl"];
    if user {
        argv.push("--user");
    }
    argv.extend(["is-enabled", unit]);
    let text = run(&argv, 10).all();
    let text = text.trim();
    if text.is_empty()
        || ["No such file", "not-found", "not found"]
            .iter()
            .any(|w| text.contains(w))
    {
        return None;
    }
    text.lines().last().map(|l| l.trim().to_owned())
}

fn autostart_file(name: &str) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| files::home().join(".config"), PathBuf::from)
        .join("autostart")
        .join(name)
}

fn available(t: &Tweak) -> bool {
    match t.kind {
        Kind::AutostartOff(name) => {
            Path::new("/etc/xdg/autostart").join(name).exists() || autostart_file(name).exists()
        }
        Kind::Settings(values) => values.iter().all(|(schema, key, _)| {
            let o = run(&["gsettings", "list-keys", schema], 10);
            o.ok() && o.out.split_whitespace().any(|k| k == *key)
        }),
        Kind::UserUnitOff(unit) => unit_state(unit, true).is_some(),
        Kind::UnitsOff(units) | Kind::UnitsOn(units) => {
            units.iter().any(|u| unit_state(u, false).is_some())
        }
        // The folder may still be missing (it is made), its parent not.
        Kind::File { path, .. } => Path::new(path)
            .ancestors()
            .skip(1)
            .take(2)
            .any(Path::is_dir),
        Kind::Shell { on, .. } => match on.split_whitespace().next() {
            Some("sed") => Path::new("/etc/default/motd-news").exists(),
            Some(program) => native::have(program),
            None => false,
        },
    }
}

fn applied(t: &Tweak) -> bool {
    let plain = |v: &str| v.trim().trim_matches(['\'', '"']).to_owned();
    match t.kind {
        Kind::AutostartOff(name) => {
            let entry = files::desktop_entry(&autostart_file(name));
            let is = |k: &str, v: &str| entry.get(k).is_some_and(|x| x == v);
            is("Hidden", "true") || is("X-GNOME-Autostart-enabled", "false")
        }
        Kind::Settings(values) => values.iter().all(|(schema, key, value)| {
            let o = run(&["gsettings", "get", schema, key], 10);
            o.ok() && plain(&o.all()) == plain(value)
        }),
        Kind::UserUnitOff(unit) => unit_state(unit, true).as_deref() == Some("masked"),
        Kind::UnitsOff(units) => !units.iter().any(|u| {
            matches!(
                unit_state(u, false).as_deref(),
                Some("enabled" | "enabled-runtime" | "alias")
            )
        }),
        Kind::UnitsOn(units) => units
            .iter()
            .filter_map(|u| unit_state(u, false))
            .all(|s| s == "enabled"),
        Kind::File { path, text, .. } => std::fs::read_to_string(path).is_ok_and(|t| t == text),
        Kind::Shell { check, .. } => run(&["sh", "-c", check], 15).ok(),
    }
}

// ---------------------------------------------------------------- user

/// `apply:ID` / `revert:ID`, for tweaks that need no administrator rights.
pub fn apply_user(ops: &[String]) -> i32 {
    let mut ok = true;
    for op in ops {
        let tweak = op
            .split_once(':')
            .and_then(|(verb, id)| Some((verb == "apply", find(id)?)))
            .filter(|(_, t)| !t.root());
        let Some((on, tweak)) = tweak else {
            say(&format!("refused {op}"));
            ok = false;
            continue;
        };
        ok &= set_user(tweak, on);
    }
    i32::from(!ok)
}

fn set_user(t: &Tweak, on: bool) -> bool {
    let all = |commands: Vec<Vec<&str>>| {
        // Not `all()`: every command must run, also after a failure.
        commands
            .iter()
            .fold(true, |ok, argv| (run_log(exec::command(argv)) == 0) && ok)
    };
    match t.kind {
        Kind::Settings(values) => all(values
            .iter()
            .map(|(schema, key, value)| {
                if on {
                    vec!["gsettings", "set", schema, key, value]
                } else {
                    vec!["gsettings", "reset", schema, key]
                }
            })
            .collect()),
        Kind::UserUnitOff(unit) => all(vec![if on {
            vec!["systemctl", "--user", "mask", "--now", unit]
        } else {
            vec!["systemctl", "--user", "unmask", unit]
        }]),
        Kind::AutostartOff(name) => {
            let path = autostart_file(name);
            match set_autostart(&path, !on) {
                Ok(()) => {
                    say(&format!("changed {}", path.display()));
                    true
                }
                Err(e) => {
                    say(&format!(
                        "could not change {}: {}",
                        path.display(),
                        native::reason(&e)
                    ));
                    false
                }
            }
        }
        _ => false,
    }
}

/// Marks an autostart file this app made only to hide the system's entry.
const OURS: &str = "X-Glint=true";

/// Hide or show a login item for this user, keeping the user's own file.
fn set_autostart(path: &Path, start: bool) -> std::io::Result<()> {
    let old = match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let ours = |text: &str| text.lines().any(|l| l.starts_with(OURS));
    let text = match (old, start) {
        (None, true) => return Ok(()),
        (Some(text), true) if ours(&text) => return std::fs::remove_file(path),
        (Some(text), true) => edit_lines(&text, |line| {
            if line.starts_with("Hidden=true") {
                Some(line.replacen("true", "false", 1))
            } else if line.starts_with("X-GNOME-Autostart-enabled=false") {
                Some(line.replacen("false", "true", 1))
            } else {
                None
            }
        }),
        (Some(text), false) if !ours(&text) => {
            if text.lines().any(|l| l.starts_with("Hidden=")) {
                edit_lines(&text, |line| {
                    line.starts_with("Hidden=")
                        .then(|| "Hidden=true".to_owned())
                })
            } else {
                let gap = if text.is_empty() || text.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                format!("{text}{gap}Hidden=true\n")
            }
        }
        (_, false) => {
            format!("[Desktop Entry]\nType=Application\nName=off\nHidden=true\n{OURS}\n")
        }
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

fn edit_lines(text: &str, edit: impl Fn(&str) -> Option<String>) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            let body = line.trim_end_matches('\n');
            match edit(body) {
                Some(new) => new + &line[body.len()..],
                None => line.to_owned(),
            }
        })
        .collect()
}

// ---------------------------------------------------------------- root

/// `tweak-apply:ID` or `tweak-revert:ID` of a catalogue tweak that needs root.
fn root_op(op: &str) -> Option<(&'static Tweak, bool)> {
    let (verb, id) = op.split_once(':')?;
    let on = match verb {
        "tweak-apply" => true,
        "tweak-revert" => false,
        _ => return None,
    };
    find(id).filter(|t| t.root()).map(|t| (t, on))
}

pub fn apply_root(ops: &[String]) -> i32 {
    let parsed: Vec<_> = ops.iter().map(|op| (op, root_op(op))).collect();
    let bad: Vec<&str> = parsed
        .iter()
        .filter(|(_, t)| t.is_none())
        .map(|(op, _)| op.as_str())
        .collect();
    if !bad.is_empty() {
        say(&format!("refused: {}", bad.join(" ")));
        return native::REFUSED;
    }
    let mut failed = false;
    for (op, tweak) in parsed {
        say(&format!("== {op}"));
        failed |= !tweak.is_some_and(|(t, on)| set_root(t, on));
    }
    i32::from(failed)
}

fn set_root(t: &Tweak, on: bool) -> bool {
    match t.kind {
        Kind::UnitsOff(units) | Kind::UnitsOn(units) => {
            let units: Vec<&str> = units
                .iter()
                .copied()
                .filter(|u| unit_state(u, false).is_some())
                .collect();
            let enable = matches!(t.kind, Kind::UnitsOn(_)) == on;
            units.is_empty()
                || shell(&format!(
                    "systemctl {} --now {}",
                    if enable { "enable" } else { "disable" },
                    units.join(" ")
                ))
        }
        Kind::File { path, text, reload } => {
            let changed = if on {
                write_config(path, text)
            } else {
                match std::fs::remove_file(path) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    done => done.map(|_| say(&format!("removed {path}"))),
                }
            };
            if let Err(e) = &changed {
                say(&format!("could not change {path}: {}", native::reason(e)));
            }
            let loaded = reload.is_empty() || shell(reload);
            changed.is_ok() && loaded
        }
        Kind::Shell { on: apply, off, .. } => shell(if on { apply } else { off }),
        _ => false,
    }
}

/// A catalogue command as root, with a fixed environment.
fn shell(line: &str) -> bool {
    say(&format!("$ {line}"));
    let mut cmd = Command::new("sh");
    cmd.args(["-c", line]).env_clear().envs([
        (
            "PATH",
            "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        ),
        ("LANG", "C.UTF-8"),
        ("DEBIAN_FRONTEND", "noninteractive"),
        ("HOME", "/root"),
    ]);
    exec::stream(cmd, say) == 0
}

fn write_config(path: &str, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let path = Path::new(path);
    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(dir)?;
    }
    files::write_atomic(path, text, 0o644)?;
    say(&format!("wrote {}", path.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_accepts_only_catalogue_root_tweaks() {
        assert!(root_op("tweak-apply:swappiness").is_some_and(|(_, on)| on));
        assert!(root_op("tweak-revert:swappiness").is_some_and(|(_, on)| !on));
        for bad in [
            "tweak-apply:dark",
            "tweak-apply:no-such",
            "clean:journal",
            "tweak-apply:swappiness; id",
            "swappiness",
            "",
        ] {
            assert!(root_op(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn catalogue_is_sound() {
        let allowed = [
            "/etc/sysctl.d/",
            "/etc/systemd/",
            "/etc/apt/apt.conf.d/",
            "/etc/NetworkManager/conf.d/",
            "/etc/default/grub.d/",
        ];
        for (i, t) in TWEAKS.iter().enumerate() {
            assert!(!TWEAKS[..i].iter().any(|o| o.id == t.id), "{} twice", t.id);
            assert!(super::super::catalog::CATS.iter().any(|c| c.0 == t.cat));
            if let Kind::File { path, .. } = t.kind {
                assert!(allowed.iter().any(|a| path.starts_with(a)), "{path}");
            }
        }
    }

    #[test]
    fn autostart_keeps_the_users_file() {
        let dir = std::env::temp_dir().join(format!("hs-autostart-{}", std::process::id()));
        let path = dir.join("app.desktop");
        // No file: a small one hides the system's entry, and goes again.
        set_autostart(&path, false).unwrap();
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("Hidden=true\nX-Glint"));
        set_autostart(&path, true).unwrap();
        assert!(!path.exists());
        // The user's own file is edited, never removed.
        std::fs::write(&path, "[Desktop Entry]\nName=Mine").unwrap();
        set_autostart(&path, false).unwrap();
        let hidden = "[Desktop Entry]\nName=Mine\nHidden=true\n";
        assert_eq!(std::fs::read_to_string(&path).unwrap(), hidden);
        set_autostart(&path, true).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            hidden.replace("=true", "=false")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

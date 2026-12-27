//! Standalone installed-applications inventory (apt / snap / flatpak / local),
//! independent of App Hub. Data comes from `dpkg-query`, `apt-cache policy`,
//! `snap list`, `flatpak list` and the `.desktop` files. Uninstalls run
//! through this app's own root helper (`native`) — no App Hub required.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;

use serde_json::Value;

use crate::jobs::{self, JobEvent};
use crate::native::{self, files, say};

#[derive(Clone, Default, serde::Serialize)]
pub struct SysApp {
    /// apt | snap | flatpak | local
    pub channel: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: String,
    pub size_bytes: i64,
    /// Absolute icon path or a themed icon name.
    pub icon: Option<String>,
    pub protected: Option<String>,
    /// flatpak: system | user.
    pub installation: String,
    /// flatpak branch (e.g. "stable").
    pub branch: String,
    /// Path of the launcher .desktop file, if any.
    pub desktop: String,
    /// For channel "local": the file the launcher runs (used for trash-based uninstall).
    pub exec_target: String,
}

impl SysApp {
    pub fn channel_label(&self) -> &'static str {
        match self.channel.as_str() {
            "apt" => "Deb",
            "snap" => "Snap",
            "flatpak" => "Flatpak",
            "local" => "Local",
            _ => "App",
        }
    }

    pub fn flatpak_ref(&self) -> String {
        if self.branch.is_empty() {
            self.id.clone()
        } else {
            format!("{}//{}", self.id, self.branch)
        }
    }

    pub fn size_label(&self) -> String {
        if self.size_bytes <= 0 {
            return String::new();
        }
        crate::cleaner::human_bytes(self.size_bytes)
    }

    /// Whether the launcher's program file may be moved to the Trash:
    /// only files inside the user's home directory. Anything else
    /// (system binaries, shared executables) is left alone.
    pub fn local_target_trashable(&self) -> bool {
        if self.channel != "local" || self.exec_target.is_empty() {
            return false;
        }
        let home = std::env::var("HOME").unwrap_or_default();
        if home.is_empty() {
            return false;
        }
        let target = std::path::Path::new(&self.exec_target);
        match target.canonicalize() {
            Ok(resolved) => resolved.starts_with(&home),
            Err(_) => target.is_absolute() && target.starts_with(&home),
        }
    }

    pub fn uninstallable(&self) -> bool {
        if self.protected.is_some() {
            return false;
        }
        match self.channel.as_str() {
            // A local app can be trashed only if we know what file to trash.
            "local" => self.local_target_trashable(),
            _ => true,
        }
    }
}

/// Packages the system cannot do without.
const CORE_PACKAGES: &[&str] = &[
    "app-hub",
    "apt",
    "dpkg",
    "sudo",
    "systemd",
    "polkitd",
    "pkexec",
    "gdm3",
    "gnome-shell",
    "gnome-session-bin",
    "ubuntu-session",
    "network-manager",
    "snapd",
    "flatpak",
    "xwayland",
];

fn core_package(name: &str) -> bool {
    let name = name.split(':').next().unwrap_or(name);
    CORE_PACKAGES.contains(&name) || name.starts_with("ubuntu-")
}

type Entry = HashMap<String, String>;

/// An application's launcher; `None` for anything that is not one.
fn launcher(path: &Path, hidden_ok: bool) -> Option<Entry> {
    let entry = files::desktop_entry(path);
    let is_true = |key: &str| {
        entry
            .get(key)
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    };
    let shown = entry.get("Type").is_some_and(|t| t == "Application")
        && !is_true("Hidden")
        && (hidden_ok || !is_true("NoDisplay"))
        && entry.get("Name").is_some_and(|n| !n.is_empty());
    shown.then_some(entry)
}

fn launchers(dir: &Path) -> Vec<PathBuf> {
    let mut found = files::list(dir);
    found.retain(|p| p.extension().is_some_and(|e| e == "desktop"));
    found
}

fn value(entry: &Entry, key: &str, other: &str) -> String {
    entry.get(key).map_or(other, String::as_str).to_owned()
}

fn icon(entry: &Entry) -> Option<String> {
    entry.get("Icon").filter(|i| !i.is_empty()).cloned()
}

fn file_size(path: impl AsRef<Path>) -> i64 {
    path.as_ref().metadata().map_or(0, |m| m.len() as i64)
}

/// Split a command line the way a shell does (quotes and backslashes).
fn split_command(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('\''), c) => word.get_or_insert_default().push(c),
            (_, '\\') => word.get_or_insert_default().extend(chars.next()),
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The program file a launcher runs ("" when it is not found).
fn exec_target(entry: &Entry) -> String {
    split_command(&value(entry, "Exec", ""))
        .into_iter()
        .find(|word| {
            let env = Path::new(word).file_name().is_some_and(|n| n == "env");
            !env && (word.starts_with('/') || !word.contains('='))
        })
        .and_then(|word| native::exec::which(&word))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Which package owns each file.
fn owners(paths: &[PathBuf]) -> HashMap<String, String> {
    let mut argv = vec!["dpkg-query".to_owned(), "-S".to_owned()];
    argv.extend(paths.iter().map(|p| p.to_string_lossy().into_owned()));
    let text = native::exec::collect(native::exec::command(&argv), 60, "").out;
    parse_owners(&text)
}

/// "package, other:amd64: /path"; diversion lines are left out.
fn parse_owners(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter(|l| !l.contains(" from: ") && !l.contains(" to: "))
        .filter_map(|l| {
            let (packages, path) = l.split_once(": ")?;
            let package = packages.split(',').next()?.trim();
            Some((path.trim().to_owned(), package.to_owned()))
        })
        .collect()
}

#[derive(Default)]
struct Package {
    version: String,
    size: i64,
    required: bool,
}

fn dpkg_packages(names: &[String]) -> HashMap<String, Package> {
    let format = "-f=${binary:Package}\t${Version}\t${Installed-Size}\t${Essential}\t${Priority}\n";
    let mut argv = vec!["dpkg-query", "-W", format];
    argv.extend(names.iter().map(String::as_str));
    native::run(&argv, 60)
        .out
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let [name, version, size, essential, priority] = f.as_slice() else {
                return None;
            };
            let package = Package {
                version: (*version).to_owned(),
                size: size.parse::<i64>().unwrap_or(0) * 1024,
                required: *essential == "yes" || *priority == "required",
            };
            Some(((*name).to_owned(), package))
        })
        .collect()
}

/// Installed sizes in bytes.
pub fn package_sizes(names: &[String]) -> HashMap<String, i64> {
    if names.is_empty() {
        return HashMap::new();
    }
    dpkg_packages(names)
        .into_iter()
        .map(|(name, p)| (name, p.size))
        .collect()
}

/// Where each installed package came from, e.g. "Ubuntu resolute/main".
fn sources(names: &[String]) -> HashMap<String, String> {
    let policy = |names: &[String]| {
        let mut cmd = native::exec::command(&["apt-cache", "policy"]);
        cmd.args(names).env("LC_ALL", "C");
        native::exec::collect(cmd, 60, "").out
    };
    let archives = parse_archives(&policy(&[]));
    parse_sources(&policy(names), &archives)
}

/// `apt-cache policy`: package list (without its priority) to its label.
fn parse_archives(text: &str) -> HashMap<String, String> {
    let mut archives = HashMap::new();
    let mut list = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(release) = line.strip_prefix("release ") {
            let field = |key: &str| {
                release
                    .split(',')
                    .find_map(|f| f.strip_prefix(key)?.strip_prefix('='))
                    .unwrap_or("")
            };
            let label = match field("l") {
                "" => "Ubuntu",
                label => label,
            };
            let component = match field("c") {
                "" => String::new(),
                c => format!("/{c}"),
            };
            if field("a") != "now" {
                archives.insert(
                    std::mem::take(&mut list),
                    format!("{label} {}{component}", field("a")),
                );
            }
        } else if let Some(rest) = after_priority(line) {
            list = rest.to_owned();
        }
    }
    archives
}

/// "500 http://... Packages" without the number.
fn after_priority(line: &str) -> Option<&str> {
    let (number, rest) = line.split_once(' ')?;
    number.parse::<i32>().ok()?;
    Some(rest.trim())
}

/// `apt-cache policy NAMES`: the first archive of each installed version.
fn parse_sources(text: &str, archives: &HashMap<String, String>) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let mut package = "";
    let mut installed = false;
    for line in text.lines() {
        if !line.starts_with(' ') {
            package = line.trim_end_matches(':');
            installed = false;
        } else if line.starts_with(" *** ") {
            installed = true;
        } else if line.starts_with("     ") && !line.starts_with("      ") {
            installed = false; // the next version in the table
        } else if installed {
            if let Some(label) = after_priority(line.trim()).and_then(|l| archives.get(l)) {
                found
                    .entry(package.to_owned())
                    .or_insert_with(|| label.clone());
            }
        }
    }
    found
}

fn apt_apps() -> Vec<SysApp> {
    let paths = launchers(Path::new("/usr/share/applications"));
    let owners = owners(&paths);
    let apps: Vec<(String, String, Entry)> = paths
        .iter()
        .filter_map(|p| {
            let path = p.to_string_lossy().into_owned();
            let package = owners.get(&path)?.clone();
            Some((path, package, launcher(p, false)?))
        })
        .collect();
    if apps.is_empty() {
        return Vec::new();
    }
    let mut names: Vec<String> = apps.iter().map(|a| a.1.clone()).collect();
    names.sort();
    names.dedup();
    let (packages, sources) = std::thread::scope(|s| {
        let packages = s.spawn(|| dpkg_packages(&names));
        let sources = sources(&names);
        (packages.join().unwrap_or_default(), sources)
    });
    apps.into_iter()
        .map(|(desktop, id, entry)| {
            let package = packages.get(&id);
            let protected = if core_package(&id) {
                Some("This is a core system package")
            } else if package.is_some_and(|p| p.required) {
                Some("Required by the system")
            } else {
                None
            };
            SysApp {
                channel: "apt".to_owned(),
                name: value(&entry, "Name", &id),
                version: package.map_or(String::new(), |p| p.version.clone()),
                source: sources
                    .get(&id)
                    .map_or("Local .deb", String::as_str)
                    .to_owned(),
                size_bytes: package.map_or(0, |p| p.size),
                icon: icon(&entry),
                protected: protected.map(str::to_owned),
                desktop,
                id,
                ..Default::default()
            }
        })
        .collect()
}

fn snap_apps() -> Vec<SysApp> {
    let list = native::run(&["snap", "list"], 30);
    if !list.ok() {
        return Vec::new();
    }
    let desktops = launchers(Path::new("/var/lib/snapd/desktop/applications"));
    list.out
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            let [name, version, rev, tracking, publisher @ .., _notes] = cols.as_slice() else {
                return None;
            };
            // The launcher named after the snap, or else its last one.
            let mut desktop: Option<(&PathBuf, Entry)> = None;
            for path in &desktops {
                let file = files::name(path);
                let stem = file.trim_end_matches(".desktop");
                if stem.split('_').next() != Some(name) {
                    continue;
                }
                if let Some(entry) = launcher(path, true) {
                    desktop = Some((path, entry));
                    if stem == format!("{name}_{name}") {
                        break;
                    }
                }
            }
            let (desktop, entry) = desktop.map_or_else(Default::default, |(p, e)| {
                (p.to_string_lossy().into_owned(), e)
            });
            Some(SysApp {
                channel: "snap".to_owned(),
                id: (*name).to_owned(),
                name: value(&entry, "Name", name),
                version: (*version).to_owned(),
                source: format!("{tracking} · {}", publisher.join(" ")),
                size_bytes: file_size(format!("/var/lib/snapd/snaps/{name}_{rev}.snap")),
                icon: icon(&entry),
                desktop,
                ..Default::default()
            })
        })
        .collect()
}

/// An icon file in a folder tree: a PNG (the largest), or else an SVG.
fn find_icon(base: &Path, name: &str) -> Option<String> {
    let mut found: Vec<(bool, i64, PathBuf)> = Vec::new();
    let mut todo = vec![base.to_owned()];
    while let Some(dir) = todo.pop() {
        for path in files::list(&dir) {
            let file = files::name(&path);
            // The files are links into the app; folders are real ones.
            if path.is_dir() && !path.is_symlink() {
                todo.push(path);
            } else if file == format!("{name}.png") || file == format!("{name}.svg") {
                found.push((file.ends_with(".png"), file_size(&path), path));
            }
        }
    }
    let best = found.into_iter().max()?;
    Some(best.2.to_string_lossy().into_owned())
}

fn flatpak_apps() -> Vec<SysApp> {
    let columns = "--columns=application,branch,version,origin,installation";
    let list = native::run(&["flatpak", "list", "--app", columns], 30);
    if !list.ok() {
        return Vec::new();
    }
    let rows: Vec<Vec<&str>> = list
        .out
        .lines()
        .map(|l| l.split('\t').map(str::trim).collect())
        .filter(|cols: &Vec<&str>| cols.len() >= 4)
        .collect();
    native::parallel(&rows, 4, |cols| {
        let (id, branch, version, origin) = (cols[0], cols[1], cols[2], cols[3]);
        let installation = cols.get(4).copied().unwrap_or("system");
        let share = if installation == "system" {
            PathBuf::from("/var/lib/flatpak/exports/share")
        } else {
            files::home().join(".local/share/flatpak/exports/share")
        };
        let path = share.join("applications").join(format!("{id}.desktop"));
        let entry = launcher(&path, true).unwrap_or_default();
        let size = native::run(&["flatpak", "info", "--show-size", id], 30).out;
        SysApp {
            channel: "flatpak".to_owned(),
            id: id.to_owned(),
            name: value(&entry, "Name", id),
            version: version.to_owned(),
            source: format!("{origin} · {installation}"),
            size_bytes: size
                .split_whitespace()
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0),
            icon: icon(&entry).and_then(|i| {
                if i.starts_with('/') {
                    Some(i)
                } else {
                    find_icon(&share.join("icons"), &i)
                }
            }),
            installation: installation.to_owned(),
            branch: branch.to_owned(),
            desktop: if path.is_file() {
                path.to_string_lossy().into_owned()
            } else {
                String::new()
            },
            ..Default::default()
        }
    })
}

fn local_apps() -> Vec<SysApp> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| files::home().join(".local/share"), PathBuf::from);
    launchers(&data.join("applications"))
        .iter()
        .filter_map(|path| {
            let entry = launcher(path, true)?;
            let target = exec_target(&entry);
            let id = files::name(path).trim_end_matches(".desktop").to_owned();
            Some(SysApp {
                channel: "local".to_owned(),
                name: value(&entry, "Name", &id),
                id,
                source: "Local file".to_owned(),
                size_bytes: if target.is_empty() {
                    0
                } else {
                    file_size(&target)
                },
                icon: icon(&entry),
                desktop: path.to_string_lossy().into_owned(),
                exec_target: target,
                ..Default::default()
            })
        })
        .collect()
}

/// Installed applications across every channel. Blocking call — run on a
/// background thread (dpkg, apt, snap and flatpak are asked at the same time).
pub fn list() -> Result<Vec<SysApp>, String> {
    let channels: [fn() -> Vec<SysApp>; 4] = [apt_apps, snap_apps, flatpak_apps, local_apps];
    let mut apps = native::parallel(&channels, 4, |f| f()).concat();
    if apps.is_empty() {
        return Err("The inventory returned no data.".to_owned());
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    Ok(apps)
}

/// The commands of a root plan, or the first thing in it that is not allowed.
fn root_commands(plan: &Value) -> Result<Vec<Vec<String>>, String> {
    let package = |n: &str| {
        n.starts_with(|c: char| c.is_ascii_alphanumeric())
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-:".contains(c))
    };
    let revision = |r: &str| r.chars().all(|c| c.is_ascii_digit() || c == 'x');
    let reference = |r: &str| {
        r.starts_with(|c: char| c.is_ascii_alphanumeric())
            && r.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
    };
    let words = |text: &str| -> Vec<String> { text.split(' ').map(str::to_owned).collect() };
    let names = |v: &Value, ok: &dyn Fn(&str) -> bool| -> Result<Vec<String>, String> {
        v.as_array()
            .ok_or("not a list")?
            .iter()
            .map(|n| match n.as_str() {
                Some(name) if ok(name) => Ok(name.to_owned()),
                _ => Err(n.to_string()),
            })
            .collect()
    };
    let keys = plan.as_object().ok_or("not a plan")?;
    let known = [
        "apt_remove",
        "apt_purge",
        "apt_autoremove",
        "apt_clean",
        "snap_remove",
        "flatpak_remove",
        "flatpak_unused_system",
    ];
    if let Some(key) = keys.keys().find(|k| !known.contains(&k.as_str())) {
        return Err(key.clone());
    }
    let mut commands = Vec::new();
    // In this fixed order, whatever the plan's own order is.
    for key in known {
        let Some(v) = keys.get(key) else { continue };
        let on = *v == Value::Bool(true);
        match key {
            "apt_remove" | "apt_purge" => {
                let names = names(v, &package)?;
                if !names.is_empty() {
                    let verb = &key["apt_".len()..];
                    commands.push([words(&format!("apt-get {verb} -y")), names].concat());
                }
            }
            "apt_autoremove" if on => commands.push(words("apt-get autoremove -y")),
            "apt_clean" if on => commands.push(words("apt-get clean")),
            "snap_remove" => {
                for pair in v.as_array().ok_or("not a list")? {
                    let pair = names(pair, &|_| true)?;
                    let [name, rev] = pair.as_slice() else {
                        return Err(format!("{pair:?}"));
                    };
                    if !crate::security::backend::app_name(name) || !revision(rev) {
                        return Err(format!("{name} {rev}"));
                    }
                    let mut argv = words("snap remove");
                    if !rev.is_empty() {
                        argv.push(format!("--revision={rev}"));
                    }
                    argv.push(name.clone());
                    commands.push(argv);
                }
            }
            "flatpak_remove" => {
                for name in names(v, &reference)? {
                    let mut argv = words("flatpak uninstall --system -y --noninteractive");
                    argv.push(name);
                    commands.push(argv);
                }
            }
            "flatpak_unused_system" if on => commands.push(words(
                "flatpak uninstall --system --unused -y --noninteractive",
            )),
            _ => {}
        }
    }
    Ok(commands)
}

/// Root side of [`remove`] and the cleaner: one pkexec prompt for one plan.
/// Returns the first failing command's exit code.
pub fn root_plan(args: &[String]) -> i32 {
    let plan = args
        .first()
        .and_then(|a| serde_json::from_str(a).ok())
        .unwrap_or(Value::Null);
    let commands = match root_commands(&plan) {
        Ok(commands) => commands,
        Err(what) => {
            say(&format!("refused: {what}"));
            return native::REFUSED;
        }
    };
    let mut result = 0;
    for argv in commands {
        say(&format!("$ {}", argv.join(" ")));
        let mut cmd = Command::new(&argv[0]);
        if argv[0] == "apt-get" {
            // Machine-readable progress for the Settings progress bar.
            cmd.args(["-o", "APT::Status-Fd=1"])
                .env("DEBIAN_FRONTEND", "noninteractive");
        }
        cmd.args(&argv[1..]);
        let code = native::stream(cmd, say);
        if result == 0 {
            result = code;
        }
    }
    result
}

/// Simulate removing an apt package to show what else would disappear.
/// Returns (all_removed, risky_removed) package names.
pub fn apt_removal_preview(package: &str) -> (Vec<String>, Vec<String>) {
    let output = Command::new("apt-get")
        .args(["-s", "remove", package])
        .output();
    let Ok(output) = output else {
        return (Vec::new(), Vec::new());
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut removed = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Remv ") {
            if let Some(pkg) = rest.split_whitespace().next() {
                removed.push(pkg.to_owned());
            }
        }
    }
    let risky_removed = removed
        .iter()
        .filter(|pkg| core_package(pkg))
        .cloned()
        .collect();
    (removed, risky_removed)
}

fn plan_json(map: &[(&str, serde_json::Value)]) -> String {
    let mut obj = serde_json::Map::new();
    for (key, value) in map {
        obj.insert((*key).to_owned(), value.clone());
    }
    serde_json::Value::Object(obj).to_string()
}

/// Uninstall one app. apt/snap/system-flatpak run through one pkexec prompt;
/// user flatpaks and local apps run unprivileged (gio trash / flatpak --user).
/// Output streams line-by-line into the activity log.
pub fn remove(app: &SysApp) -> Receiver<JobEvent> {
    match app.channel.as_str() {
        "apt" => {
            let plan = plan_json(&[("apt_remove", serde_json::json!([app.id]))]);
            pkexec_root_plan(&plan)
        }
        "snap" => {
            let plan = plan_json(&[("snap_remove", serde_json::json!([[app.id, ""]]))]);
            pkexec_root_plan(&plan)
        }
        "flatpak" if app.installation == "user" => {
            let mut cmd = Command::new("flatpak");
            cmd.args([
                "uninstall",
                "--user",
                "-y",
                "--noninteractive",
                &app.flatpak_ref(),
            ]);
            cmd.stdin(Stdio::null());
            jobs::spawn(cmd)
        }
        "flatpak" => {
            let plan = plan_json(&[("flatpak_remove", serde_json::json!([app.flatpak_ref()]))]);
            pkexec_root_plan(&plan)
        }
        "local" => {
            // gio trash both files; recoverable from the Trash. The program
            // file is only trashed when it lives in the user's home —
            // system files (gapplication, bash, …) are left alone.
            let desk = shell_quote(&app.desktop);
            let script = if app.local_target_trashable() {
                let target = shell_quote(&app.exec_target);
                format!(
                    "gio trash -- {desk}; rc1=$?; gio trash -- {target}; rc2=$?; \
                     if [ $rc1 -ne 0 ] || [ $rc2 -ne 0 ]; then exit 1; fi"
                )
            } else {
                format!(
                    "gio trash -- {desk} || exit 1; \
                     echo 'The program file is a system file — only the launcher was moved to the Trash.'"
                )
            };
            let mut cmd = Command::new("sh");
            cmd.arg("-c").arg(script);
            cmd.stdin(Stdio::null());
            jobs::spawn(cmd)
        }
        _ => {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "echo \"$0\"; exit 1"]).arg(format!(
                "Uninstalling {} apps is not supported.",
                app.channel_label()
            ));
            cmd.stdin(Stdio::null());
            jobs::spawn(cmd)
        }
    }
}

pub fn pkexec_root_plan(plan: &str) -> Receiver<JobEvent> {
    let mut cmd = native::helper("packages-root");
    cmd.arg(plan);
    jobs::spawn(cmd)
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn root_plans_are_checked() {
        let plan = json!({"apt_clean": true, "apt_purge": ["g++", "libc6:amd64"],
                          "snap_remove": [["foo", "12"], ["bar", ""]], "flatpak_remove": ["org.a.B//stable"]});
        let lines: Vec<String> = root_commands(&plan)
            .unwrap()
            .iter()
            .map(|c| c.join(" "))
            .collect();
        assert_eq!(
            lines,
            [
                "apt-get purge -y g++ libc6:amd64",
                "apt-get clean",
                "snap remove --revision=12 foo",
                "snap remove bar",
                "flatpak uninstall --system -y --noninteractive org.a.B//stable",
            ]
        );
        for bad in [
            json!({"apt_remove": ["-oDPkg::Pre-Invoke::=id"]}),
            json!({"apt_remove": ["a b"]}),
            json!({"apt_remove": "firefox"}),
            json!({"apt_remove": ["./x.deb"]}),
            json!({"snap_remove": [["--purge", ""]]}),
            json!({"snap_remove": [["foo", "1;id"]]}),
            json!({"flatpak_remove": ["--all"]}),
            json!({"run": ["id"]}),
            json!([]),
        ] {
            assert!(root_commands(&bad).is_err(), "{bad}");
        }
        assert_eq!(root_commands(&json!({})), Ok(Vec::new()));
    }

    #[test]
    fn reads_package_sources() {
        let archives = parse_archives(
            "Package files:\n 100 /var/lib/dpkg/status\n     release a=now\n \
             500 http://a/ubuntu r/main amd64 Packages\n     release v=1,o=Ubuntu,a=r,n=r,l=Ubuntu,c=main,b=amd64\n     origin a\n",
        );
        let text = "foo:\n  Installed: 2\n  Candidate: 2\n  Version table:\n *** 2 500\n        \
                    500 http://a/ubuntu r/main amd64 Packages\n        100 /var/lib/dpkg/status\n\
                    bar:\n  Installed: 1\n  Version table:\n     2 500\n        \
                    500 http://a/ubuntu r/main amd64 Packages\n *** 1 100\n        100 /var/lib/dpkg/status\n";
        let found = parse_sources(text, &archives);
        assert_eq!(found.get("foo").map(String::as_str), Some("Ubuntu r/main"));
        assert_eq!(found.get("bar"), None);
    }

    #[test]
    fn reads_launchers() {
        assert_eq!(
            split_command(r#"env A=1 "/opt/my app/run" 'x y' a\ b %U"#),
            ["env", "A=1", "/opt/my app/run", "x y", "a b", "%U"]
        );
        let entry = Entry::from([("Exec".to_owned(), "env A=1 sh -c x".to_owned())]);
        assert!(exec_target(&entry).ends_with("/sh"));
        let owners =
            parse_owners("a, b: /x.desktop\nc:amd64: /y.desktop\ndiversion by d from: /z\n");
        assert_eq!(
            (owners["/x.desktop"].as_str(), owners["/y.desktop"].as_str()),
            ("a", "c:amd64")
        );
    }
}

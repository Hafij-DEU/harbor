//! What the Privacy & security pages read (`read`, as JSON the pages use) and
//! the actions that need no administrator rights (`action`, a helper process
//! whose output goes to the log on screen). Nothing leaves this PC: virus
//! scans use the local ClamAV only.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

use crate::native::{self, exec, files, have, run, run_log, say};

pub const CAMERA_CONF: &str = "/etc/modprobe.d/harbor-no-camera.conf";

/// A snap or Flatpak name that may be passed to a command.
pub fn app_name(name: &str) -> bool {
    name.len() <= 128
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// The interfaces a page can switch per app.
pub fn interface(name: &str) -> bool {
    matches!(name, "camera" | "network")
}

/// The data of one page: `overview`, `firmware`, `apps camera|network`, `clam`.
pub fn read(mode: &str, args: &[String]) -> Value {
    match mode {
        "overview" => overview(),
        "firmware" => firmware(false),
        "apps" => apps(args.first().map_or("camera", String::as_str)),
        "clam" => clam_status(),
        _ => Value::Null,
    }
}

/// One action; returns the exit code.
pub fn action(args: &[String]) -> i32 {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let on_off = |state: &str| if state == "on" { "on" } else { "off" };
    match args.as_slice() {
        ["fw-refresh"] => run_log(exec::command(&["fwupdmgr", "refresh", "--force"])),
        ["fw-update"] => run_log(exec::command(&[
            "fwupdmgr",
            "update",
            "--assume-yes",
            "--no-reboot-check",
        ])),
        ["flatpak-set", app, interface, allow] => flatpak_set(app, interface, *allow == "allow"),
        ["camera-soft", state] => run_log(exec::command(&[
            "gsettings",
            "set",
            "org.gnome.desktop.privacy",
            "disable-camera",
            if *state == "on" { "false" } else { "true" },
        ])),
        ["net-whole", "networking", state] => {
            run_log(exec::command(&["nmcli", "networking", on_off(state)]))
        }
        ["net-whole", _, state] => {
            run_log(exec::command(&["nmcli", "radio", "wifi", on_off(state)]))
        }
        ["opensnitch-ui"] => open_detached("opensnitch-ui"),
        ["scan", paths @ ..] => scan(paths),
        ["quarantine", paths @ ..] => quarantine(paths),
        ["delete", paths @ ..] => delete_threats(paths),
        ["q-restore", paths @ ..] => quarantine_action(paths, true),
        ["q-delete", paths @ ..] => quarantine_action(paths, false),
        _ => {
            say(&format!("refused: {}", args.join(" ")));
            native::REFUSED
        }
    }
}

fn open_detached(program: &str) -> i32 {
    use std::os::unix::process::CommandExt;
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Its own session: it stays open when Settings closes.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    match cmd.spawn() {
        Ok(_) => 0,
        Err(e) => {
            say(&format!("could not open {program}: {}", native::reason(&e)));
            1
        }
    }
}

fn installed(package: &str) -> bool {
    let o = run(&["dpkg-query", "-W", "-f=${Status}", package], 60);
    o.ok() && o.out.contains("install ok installed")
}

pub fn active(unit: &str) -> bool {
    run(&["systemctl", "is-active", unit], 60).out.trim() == "active"
}

// ------------------------------------------------------------ overview

fn tile(id: &str, title: &str, state: &str, level: &str, why: &str, action: &str) -> Value {
    json!({"id": id, "title": title, "state": state, "level": level, "why": why, "action": action})
}

/// A tile for something that is good when it is on.
fn on_tile(
    id: &str,
    title: &str,
    on: bool,
    states: (&str, &str),
    bad: (&str, &str),
    action: &str,
) -> Value {
    if on {
        tile(id, title, states.0, "safe", "", action)
    } else {
        tile(id, title, states.1, bad.0, bad.1, action)
    }
}

fn overview() -> Value {
    let mut tiles = Vec::new();
    let on_off = ("On", "Off");
    tiles.push(on_tile(
        "firewall",
        "Firewall",
        files::read("/etc/ufw/ufw.conf").contains("ENABLED=yes"),
        on_off,
        (
            "warning",
            "Other devices on the network can reach every open port on this PC.",
        ),
        "tweaks-network",
    ));
    tiles.push(on_tile(
        "updates",
        "Automatic security updates",
        files::read("/etc/apt/apt.conf.d/20auto-upgrades").contains("Unattended-Upgrade \"1\"")
            && installed("unattended-upgrades"),
        on_off,
        (
            "critical",
            "Security fixes are not installed until you update by hand.",
        ),
        "updates",
    ));
    let boot = run(&["mokutil", "--sb-state"], 10).all().to_lowercase();
    tiles.push(on_tile(
        "secureboot",
        "Secure Boot",
        boot.contains("enabled") && !boot.contains("disabled"),
        on_off,
        (
            "warning",
            "Malware that loads before Linux (bootkits) is not blocked.",
        ),
        "",
    ));
    tiles.push(on_tile(
        "tpm",
        "TPM security chip",
        Path::new("/sys/class/tpm/tpm0").is_dir(),
        ("Present", "Not found"),
        (
            "warning",
            "No hardware chip for disk-encryption keys and boot checks.",
        ),
        "",
    ));
    tiles.push(on_tile(
        "encryption",
        "Disk encryption",
        run(&["lsblk", "-nro", "TYPE"], 10)
            .out
            .split_whitespace()
            .any(|kind| kind == "crypt"),
        on_off,
        (
            "warning",
            "Anyone who takes the laptop can read the disk. Turning it on needs a reinstall.",
        ),
        "",
    ));
    tiles.push(on_tile(
        "apparmor",
        "AppArmor app confinement",
        files::read("/sys/module/apparmor/parameters/enabled").trim() == "Y",
        on_off,
        (
            "critical",
            "Apps run without the profiles that limit what they may touch.",
        ),
        "",
    ));
    let camera = camera_whole();
    tiles.push(tile(
        "camera",
        "Camera",
        camera["state"].as_str().unwrap_or(""),
        "safe",
        "",
        "security-camera",
    ));
    tiles.push(virus_tile(&clam_status()));
    let snitch = installed("opensnitch");
    tiles.push(tile(
        "opensnitch",
        "App firewall (OpenSnitch)",
        match snitch {
            true if active("opensnitch") => "Running",
            true => "Installed, stopped",
            false => "Not installed",
        },
        "safe",
        if snitch {
            ""
        } else {
            "Optional: asks before any app connects to the internet."
        },
        "security-network",
    ));
    let n = firmware(true)["updates"].as_array().map_or(0, Vec::len);
    let updates = format!("{n} update{} available", if n == 1 { "" } else { "s" });
    tiles.push(on_tile(
        "firmware",
        "Firmware",
        n == 0,
        ("Up to date", &updates),
        (
            "warning",
            "Firmware updates often fix security holes in the BIOS or devices.",
        ),
        "security-firmware",
    ));
    json!({ "tiles": tiles })
}

fn virus_tile(clam: &Value) -> Value {
    let title = "Virus scan";
    if clam["installed"] != json!(true) {
        return tile(
            "virus",
            title,
            "ClamAV not installed",
            "warning",
            "No local virus scanner. Install ClamAV to scan downloads.",
            "security-virus",
        );
    }
    let old = clam["db_age_days"].as_u64().is_none_or(|days| days > 7);
    let last = &clam["last_scan"];
    let found = last["found"].as_u64().unwrap_or(0);
    let state = if last.is_object() {
        format!(
            "Last scan {}: {found} found",
            last["when"].as_str().unwrap_or("?")
        )
    } else {
        "Never scanned".to_owned()
    };
    let (level, why) = if found > 0 {
        ("critical", "Threats were found; open Virus scan.")
    } else if old {
        ("warning", "Virus definitions are more than a week old.")
    } else {
        ("safe", "")
    };
    tile("virus", title, &state, level, why, "security-virus")
}

// ------------------------------------------------------------ firmware

/// Pending firmware updates, for Software updates.
pub fn firmware_updates() -> Vec<crate::system::PackageUpdate> {
    let text = |v: &Value, key: &str| v[key].as_str().unwrap_or("").to_owned();
    firmware(true)["updates"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| crate::system::PackageUpdate {
            name: text(u, "name"),
            old: text(u, "from"),
            new: text(u, "to"),
            source: "firmware".to_owned(),
            ..Default::default()
        })
        .collect()
}

/// `quick` leaves out the device list.
fn firmware(quick: bool) -> Value {
    let available = have("fwupdmgr");
    let list = |argv: &[&str]| -> Vec<Value> {
        if !available {
            return Vec::new();
        }
        serde_json::from_str::<Value>(&run(argv, 60).out)
            .ok()
            .and_then(|v| v["Devices"].as_array().cloned())
            .unwrap_or_default()
    };
    let text = |v: &Value, key: &str, other: &str| v[key].as_str().unwrap_or(other).to_owned();
    let devices: Vec<Value> = if quick {
        Vec::new()
    } else {
        list(&["fwupdmgr", "get-devices", "--json"])
            .iter()
            .filter_map(|d| {
                let updatable = d["Flags"]
                    .as_array()
                    .is_some_and(|f| f.iter().any(|x| x == "updatable"));
                let version = text(d, "Version", "");
                (updatable || !version.is_empty()).then(|| {
                    json!({"name": text(d, "Name", "?"), "vendor": text(d, "Vendor", ""),
                           "version": version, "updatable": updatable})
                })
            })
            .collect()
    };
    let updates: Vec<Value> = list(&["fwupdmgr", "get-updates", "--json", "--no-unreported-check"])
        .iter()
        .map(|d| {
            let release = &d["Releases"][0];
            json!({"name": text(d, "Name", "?"), "from": text(d, "Version", ""),
                   "to": text(release, "Version", ""), "summary": text(release, "Summary", ""),
                   "id": text(d, "DeviceId", "")})
        })
        .collect();
    let metadata: Vec<PathBuf> = files::list("/var/lib/fwupd/metadata")
        .iter()
        .flat_map(files::list)
        .filter(|p| files::name(p).contains(".xml"))
        .collect();
    json!({"available": available, "devices": devices, "updates": updates,
           "meta_age_days": files::age_days(&metadata)})
}

// ------------------------------------------------------------ apps

/// The values of `key=a;b;c` in a Flatpak permission text.
fn permission(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .map(|v| {
            v.split(';')
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn flatpak_apps() -> Vec<Value> {
    if !have("flatpak") {
        return Vec::new();
    }
    let list = run(
        &["flatpak", "list", "--app", "--columns=application,name"],
        30,
    )
    .out;
    let apps: Vec<(&str, &str)> = list
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some((f.next()?, f.next()?))
        })
        .filter(|(id, _)| app_name(id))
        .collect();
    native::parallel(&apps, 4, |(id, name)| {
        let now = run(&["flatpak", "info", "--show-permissions", id], 20).out;
        let shipped = run(&["flatpak", "info", "-M", id], 20).out;
        // The portal's own answer for the camera, when it has one.
        let portal = run(&["flatpak", "permission-show", id], 20)
            .out
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                (f.len() >= 4 && f[0] == "devices" && f[1] == "camera")
                    .then(|| f[3].trim() == "yes")
            })
            .next_back();
        let has =
            |text: &str, key: &str, value: &str| permission(text, key).iter().any(|v| v == value);
        json!({
            "kind": "flatpak", "id": id, "name": name,
            "network": has(&now, "shared", "network"),
            "network_possible": true,
            "network_default": has(&shipped, "shared", "network"),
            "camera": has(&now, "devices", "all") && portal != Some(false),
            "camera_possible": has(&shipped, "devices", "all") || portal.is_some(),
        })
    })
}

fn snap_apps() -> Vec<Value> {
    if !have("snap") {
        return Vec::new();
    }
    let mut apps: std::collections::BTreeMap<String, Value> = Default::default();
    for line in run(&["snap", "connections", "--all"], 30)
        .out
        .lines()
        .skip(1)
    {
        let f: Vec<&str> = line.split_whitespace().collect();
        let [kind, plug, slot, ..] = f.as_slice() else {
            continue;
        };
        let Some((snap, _)) = plug.split_once(':') else {
            continue;
        };
        if !interface(kind) || !app_name(snap) {
            continue;
        }
        let app = apps
            .entry(snap.to_lowercase())
            .or_insert_with(|| json!({"kind": "snap", "id": snap, "name": snap}));
        app[*kind] = json!(*slot != "-");
        app[format!("{kind}_possible")] = json!(true);
    }
    apps.into_values().collect()
}

fn camera_whole() -> Value {
    let soft = run(
        &[
            "gsettings",
            "get",
            "org.gnome.desktop.privacy",
            "disable-camera",
        ],
        10,
    )
    .out
    .trim()
        == "true";
    let driver_off = Path::new(CAMERA_CONF).exists();
    let devices = files::list("/sys/class/video4linux")
        .iter()
        .filter(|p| files::name(p).starts_with("video"))
        .count();
    let state = if driver_off {
        "Off (driver blocked)"
    } else if soft {
        "Off for apps"
    } else {
        "On"
    };
    json!({"soft_off": soft, "driver_off": driver_off,
           "loaded": Path::new("/sys/module/uvcvideo").is_dir(),
           "devices": devices, "state": state})
}

fn network_whole() -> Value {
    let text = run(&["nmcli", "-t", "-f", "NETWORKING,WIFI", "general"], 10).out;
    let mut fields = text.trim().split(':');
    json!({"networking": fields.next() == Some("enabled"), "wifi": fields.next() == Some("enabled")})
}

fn apps(interface: &str) -> Value {
    let possible = format!("{interface}_possible");
    let rows: Vec<Value> = flatpak_apps()
        .into_iter()
        .chain(snap_apps())
        .filter(|a| a[&possible] == json!(true))
        .collect();
    json!({"apps": rows, "camera": camera_whole(), "network": network_whole(),
           "opensnitch": {"installed": installed("opensnitch"), "running": active("opensnitch"),
                          "ui": have("opensnitch-ui")}})
}

fn flatpak_set(app: &str, kind: &str, allow: bool) -> i32 {
    if !app_name(app) || !interface(kind) {
        say("refused");
        return native::REFUSED;
    }
    let mut commands: Vec<Vec<&str>> = Vec::new();
    match (kind, allow) {
        ("network", true) => commands.push(vec!["--share=network"]),
        ("network", false) => commands.push(vec!["--unshare=network"]),
        (_, true) => commands.push(vec!["--device=all"]),
        // Keep GPU access (dri) when cutting the other devices.
        (_, false) => commands.push(vec!["--nodevice=all", "--device=dri"]),
    }
    for options in &mut commands {
        options.splice(0..0, ["flatpak", "override", "--user"]);
        options.push(app);
    }
    if kind == "camera" {
        let answer = if allow { "yes" } else { "no" };
        commands.push(vec![
            "flatpak",
            "permission-set",
            "devices",
            "camera",
            app,
            answer,
        ]);
    }
    let failed = commands
        .iter()
        .filter(|argv| run_log(exec::command(argv)) != 0)
        .count();
    if failed == 0 {
        say("Restart the app for the change to take effect.");
    }
    i32::from(failed > 0)
}

// ------------------------------------------------------------ ClamAV

fn scan_file() -> PathBuf {
    files::home().join(".local/state/reefora-settings/last-scan.json")
}

fn quarantine_dir() -> PathBuf {
    let home = files::home();
    home.canonicalize()
        .unwrap_or(home)
        .join(".local/share/reefora-settings/quarantine")
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&files::read(path)).ok()
}

/// Save a private file of ours; a failure is shown.
fn save(path: &Path, value: &Value) {
    use std::os::unix::fs::DirBuilderExt;
    let saved = path
        .parent()
        .map_or(Ok(()), |dir| {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
        })
        .and_then(|_| files::write_atomic(path, &value.to_string(), 0o600));
    if let Err(e) = saved {
        say(&format!(
            "could not save {}: {}",
            path.display(),
            native::reason(&e)
        ));
    }
}

fn last_scan() -> Option<Value> {
    read_json(&scan_file()).filter(Value::is_object)
}

fn quarantined() -> Vec<Value> {
    read_json(&quarantine_dir().join("index.json"))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn save_quarantined(items: Vec<Value>) {
    save(&quarantine_dir().join("index.json"), &Value::Array(items));
}

fn clam_status() -> Value {
    let databases: Vec<PathBuf> = files::list("/var/lib/clamav")
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "cvd" || e == "cld"))
        .collect();
    json!({"installed": have("clamscan"), "db": !databases.is_empty(),
           "db_age_days": files::age_days(&databases),
           "freshclam": active("clamav-freshclam"),
           "last_scan": last_scan(), "quarantine": quarantined()})
}

/// Text that a regular expression matches as it is.
fn regex_escape(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let special = "\\.^$*+?{}[]|()-&~# \t\n".contains(c);
            special.then_some('\\').into_iter().chain([c])
        })
        .collect()
}

/// "path: Signature FOUND"
fn parse_threat(line: &str) -> Option<(&str, &str)> {
    line.strip_suffix(" FOUND")?.rsplit_once(": ")
}

fn scan(paths: &[&str]) -> i32 {
    let paths: Vec<String> = paths
        .iter()
        .filter(|p| !p.is_empty())
        .filter_map(|p| files::expand(p).canonicalize().ok())
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if paths.is_empty() {
        say("Nothing to scan: the folder does not exist.");
        return 2;
    }
    let quarantine = regex_escape(&quarantine_dir().to_string_lossy());
    let mut argv = vec![
        "clamscan".to_owned(),
        "-r".to_owned(),
        "-i".to_owned(),
        "--stdout".to_owned(),
        format!("--exclude-dir={quarantine}"),
    ];
    argv.extend(paths.iter().cloned());
    say(&format!("$ {}", argv.join(" ")));
    let mut threats = Vec::new();
    let code = native::stream(exec::command(&argv), |line| {
        say(line);
        if let Some((path, sig)) = parse_threat(line) {
            threats.push(json!({"path": path, "sig": sig}));
        }
    });
    if code == 127 {
        return code;
    }
    let n = threats.len();
    save(
        &scan_file(),
        &json!({"when": native::local_minute(), "paths": paths, "found": n,
                "threats": threats, "rc": code}),
    );
    say(&format!(
        "== {n} threat{} found",
        if n == 1 { "" } else { "s" }
    ));
    // clamscan ends with 1 when it found something.
    if code == 1 {
        0
    } else {
        code
    }
}

/// Only files the last scan reported may be quarantined or deleted.
fn reported<'a>(paths: &[&'a str]) -> Vec<&'a str> {
    let scan = last_scan().unwrap_or_default();
    let threats = scan["threats"].as_array().cloned().unwrap_or_default();
    paths
        .iter()
        .copied()
        .filter(|p| threats.iter().any(|t| t["path"] == *p))
        .collect()
}

/// Take files that are gone out of the last scan's list.
fn forget(paths: &[&str]) {
    let Some(mut scan) = last_scan() else {
        return;
    };
    let left: Vec<Value> = scan["threats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| {
            let path = t["path"].as_str().unwrap_or("");
            !paths.contains(&path) || Path::new(path).exists()
        })
        .cloned()
        .collect();
    scan["found"] = json!(left.len());
    scan["threats"] = Value::Array(left);
    save(&scan_file(), &scan);
}

/// Move a file, also to another file system. Never replaces a file.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(std::io::Error::other("a file with that name exists again"));
    }
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            if !from.symlink_metadata()?.is_file() {
                return Err(std::io::Error::other("not a regular file"));
            }
            if let Err(e) = std::fs::copy(from, to) {
                let _ = std::fs::remove_file(to);
                return Err(e);
            }
            std::fs::remove_file(from)
        }
        done => done,
    }
}

fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

fn quarantine(paths: &[&str]) -> i32 {
    let mut items = quarantined();
    let dir = quarantine_dir();
    let mut failed = false;
    // Makes the folder (private) before the first file goes in.
    save_quarantined(items.clone());
    for path in reported(paths) {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let to = dir.join(format!(
            "{millis}-{}.quarantined",
            files::name(Path::new(path))
        ));
        match move_file(Path::new(path), &to) {
            Ok(()) => {
                let _ = set_mode(&to, 0o000);
                items.push(json!({"from": path, "file": to.to_string_lossy(),
                                  "when": native::local_minute()}));
                say(&format!("quarantined {path}"));
            }
            Err(e) => {
                say(&format!("could not move {path}: {}", native::reason(&e)));
                failed = true;
            }
        }
    }
    save_quarantined(items);
    forget(paths);
    i32::from(failed)
}

fn delete_threats(paths: &[&str]) -> i32 {
    let mut failed = false;
    for path in reported(paths) {
        match std::fs::remove_file(path) {
            Ok(()) => say(&format!("deleted {path}")),
            Err(e) => {
                say(&format!("could not delete {path}: {}", native::reason(&e)));
                failed = true;
            }
        }
    }
    forget(paths);
    i32::from(failed)
}

/// Put quarantined files back, or delete them for good.
fn quarantine_action(files_asked: &[&str], restore: bool) -> i32 {
    let dir = quarantine_dir();
    let mut failed = false;
    let mut keep = Vec::new();
    for item in quarantined() {
        let file = item["file"].as_str().unwrap_or("").to_owned();
        let from = item["from"].as_str().unwrap_or("").to_owned();
        let path = Path::new(&file);
        let ours = path.canonicalize().is_ok_and(|p| p.starts_with(&dir));
        if !files_asked.contains(&file.as_str()) || !ours {
            keep.push(item);
            continue;
        }
        let done = if restore {
            set_mode(path, 0o600).and_then(|_| {
                move_file(path, Path::new(&from)).inspect_err(|_| {
                    let _ = set_mode(path, 0o000);
                })
            })
        } else {
            std::fs::remove_file(path)
        };
        match done {
            Ok(()) if restore => say(&format!("restored {from}")),
            Ok(()) => say(&format!("deleted {from} for good")),
            Err(e) => {
                say(&format!("could not change {from}: {}", native::reason(&e)));
                keep.push(item);
                failed = true;
            }
        }
    }
    save_quarantined(keep);
    i32::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked() {
        for good in ["firefox", "org.gnome.Maps", "a_b-c.1"] {
            assert!(app_name(good), "{good}");
        }
        for bad in ["", "-y", ".hidden", "a b", "a;b", "a:b", "../x", "é"] {
            assert!(!app_name(bad), "{bad}");
        }
    }

    #[test]
    fn parses_tool_output() {
        assert_eq!(
            parse_threat("/tmp/a: b.txt: Eicar-Test FOUND"),
            Some(("/tmp/a: b.txt", "Eicar-Test"))
        );
        assert_eq!(parse_threat("/tmp/a: OK"), None);
        assert_eq!(
            permission("[Context]\nshared=network;ipc;\ndevices=dri;", "shared"),
            ["network", "ipc"]
        );
        assert!(permission("sharedx=network;", "shared").is_empty());
        assert_eq!(regex_escape("/a.b/c"), "/a\\.b/c");
    }

    #[test]
    fn moving_never_replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("hs-move-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(move_file(&a, &b).is_err());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        std::fs::remove_file(&b).unwrap();
        move_file(&a, &b).unwrap();
        assert!(!a.exists() && b.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

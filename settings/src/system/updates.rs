//! apt, snap and flatpak updates, unattended upgrades and reboots.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use super::*;

/// Whether unattended (automatic) security upgrades are enabled.
/// Reads the apt config; `None` when unattended-upgrades is not installed.
pub(crate) fn unattended_upgrades_enabled() -> Option<bool> {
    if !Path::new("/usr/bin/unattended-upgrade").exists() {
        return None;
    }
    let mut files = vec!["/etc/apt/apt.conf.d/20auto-upgrades".to_owned()];
    if let Ok(entries) = fs::read_dir("/etc/apt/apt.conf.d") {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.contains("auto-upgrades") {
                    files.push(entry.path().to_string_lossy().into_owned());
                }
            }
        }
    }
    let mut found = false;
    let mut enabled = false;
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("APT::Periodic::Unattended-Upgrade") {
                if let Some(value) = rest.trim_matches([':', ' ', '"']).split_whitespace().next() {
                    found = true;
                    enabled = value.starts_with('1');
                }
            }
        }
    }
    Some(found && enabled)
}

/// Set unattended security upgrades on/off through PolicyKit.
pub fn set_unattended_upgrades(on: bool) -> bool {
    let value = if on { "1" } else { "0" };
    let content = format!(
        "APT::Periodic::Update-Package-Lists \"1\";\nAPT::Periodic::Unattended-Upgrade \"{value}\";\n"
    );
    let out = Command::new("pkexec")
        .arg("sh")
        .arg("-c")
        .arg(format!(
            "printf '%s' \"$1\" > /etc/apt/apt.conf.d/20auto-upgrades",
        ))
        .arg("_")
        .arg(&content)
        .output();
    matches!(out, Ok(o) if o.status.success())
}

pub(crate) static PHASED_UPDATES: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// True when the pending upgrades are currently held back by Ubuntu's
/// phased-update rollout. `apt-get upgrade` then reports success while
/// changing nothing, which looked like "Install updates does nothing".
pub fn updates_phased() -> bool {
    PHASED_UPDATES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The groups Software updates shows. Each can be installed on its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdateGroup {
    Security,
    Ubuntu,
    Apps,
    Firmware,
}

impl UpdateGroup {
    pub const ALL: [UpdateGroup; 4] = [
        UpdateGroup::Security,
        UpdateGroup::Ubuntu,
        UpdateGroup::Apps,
        UpdateGroup::Firmware,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UpdateGroup::Security => "Security updates",
            UpdateGroup::Ubuntu => "Ubuntu updates",
            UpdateGroup::Apps => "App updates",
            UpdateGroup::Firmware => "Firmware updates",
        }
    }
}

impl PackageUpdate {
    pub fn group(&self) -> UpdateGroup {
        match self.source.as_str() {
            "firmware" => UpdateGroup::Firmware,
            "snap" | "flatpak" => UpdateGroup::Apps,
            _ if self.security => UpdateGroup::Security,
            _ if self.app => UpdateGroup::Apps,
            _ => UpdateGroup::Ubuntu,
        }
    }
}

/// Whether an installed package puts a launcher in the app menu.
fn has_launcher(package: &str) -> bool {
    let info = Path::new("/var/lib/dpkg/info");
    [
        format!("{package}.list"),
        format!("{package}:{}.list", dpkg_arch()),
    ]
    .iter()
    .filter_map(|name| fs::read_to_string(info.join(name)).ok())
    .any(|text| {
        text.lines()
            .any(|l| l.starts_with("/usr/share/applications/") && l.ends_with(".desktop"))
    })
}

fn dpkg_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// One line of `apt list --upgradable`:
/// `name/repo,repo version arch [upgradable from: old]`.
fn parse_apt_line(line: &str) -> Option<PackageUpdate> {
    let (name, rest) = line.split_once('/')?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut fields = rest.split_whitespace();
    let repos = fields.next().unwrap_or("");
    let old = line
        .split("[upgradable from: ")
        .nth(1)
        .and_then(|v| v.split(']').next())
        .unwrap_or("");
    Some(PackageUpdate {
        name: name.to_owned(),
        old: old.to_owned(),
        new: fields.next().unwrap_or("").to_owned(),
        source: "apt".to_owned(),
        security: repos.split(',').any(|r| r.ends_with("-security")),
        app: false,
    })
}

/// Everything with an update: apt, snap, Flatpak and firmware.
/// `refresh_firmware` downloads the firmware list first when it is old.
pub fn check_updates(refresh_firmware: bool) -> Vec<PackageUpdate> {
    // The slow parts wait for the network, not for each other.
    std::thread::scope(|scope| {
        let snap = scope.spawn(snap_updates);
        let flatpak = scope.spawn(flatpak_updates);
        let firmware = scope.spawn(move || {
            if refresh_firmware && command_exists("fwupdmgr") {
                sh("timeout 40 fwupdmgr refresh 2>/dev/null");
            }
            crate::security::firmware_updates()
        });
        let mut packages = apt_updates();
        for part in [snap, flatpak, firmware] {
            packages.extend(part.join().unwrap_or_default());
        }
        packages
    })
}

fn apt_updates() -> Vec<PackageUpdate> {
    PHASED_UPDATES.store(
        sh("timeout 60 apt-get -s upgrade 2>/dev/null").contains("deferred due to phasing"),
        std::sync::atomic::Ordering::Relaxed,
    );
    sh("timeout 60 apt list --upgradable 2>/dev/null")
        .lines()
        .filter_map(parse_apt_line)
        .map(|mut package| {
            package.app = has_launcher(&package.name);
            package
        })
        .collect()
}

/// Snap apps with a newer revision, like App Hub lists them. Bases, snapd,
/// kernels and gadgets update themselves and are not shown.
pub(crate) fn snap_updates() -> Vec<PackageUpdate> {
    if !command_exists("snap") {
        return Vec::new();
    }
    let installed: std::collections::HashMap<String, String> = sh("snap list 2>/dev/null")
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f = l.split_whitespace().collect::<Vec<_>>();
            Some((f.first()?.to_string(), f.get(1)?.to_string()))
        })
        .collect();
    sh("timeout 60 snap refresh --list 2>/dev/null")
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f = line.split_whitespace().collect::<Vec<_>>();
            if f.len() < 3 {
                return None;
            }
            let name = f[0];
            let notes = f.last().copied().unwrap_or("");
            let system = ["base", "snapd", "kernel", "gadget", "core"]
                .iter()
                .any(|kind| notes.contains(kind))
                || name == "snapd"
                || name.starts_with("core");
            if system {
                return None;
            }
            Some(PackageUpdate {
                name: name.to_owned(),
                old: installed.get(name).cloned().unwrap_or_default(),
                new: f[1].to_owned(),
                source: "snap".to_owned(),
                ..Default::default()
            })
        })
        .collect()
}

/// Flatpak apps (system and user) with an update on their remote.
pub(crate) fn flatpak_updates() -> Vec<PackageUpdate> {
    if !command_exists("flatpak") {
        return Vec::new();
    }
    sh("timeout 90 flatpak remote-ls --updates --app --columns=application,version 2>/dev/null")
        .lines()
        .filter_map(|line| {
            let mut cols = line.split('\t');
            let id = cols.next()?.trim();
            if id.is_empty() || id.eq_ignore_ascii_case("application id") {
                return None;
            }
            Some(PackageUpdate {
                name: id.to_owned(),
                old: String::new(),
                new: cols.next().unwrap_or("").trim().to_owned(),
                source: "flatpak".to_owned(),
                ..Default::default()
            })
        })
        .collect()
}

pub fn install_package(package: &str) -> std::sync::mpsc::Receiver<crate::jobs::JobEvent> {
    let mut cmd = Command::new("pkexec");
    cmd.arg("env")
        .arg("DEBIAN_FRONTEND=noninteractive")
        .args([
            "apt-get",
            "-y",
            "-o",
            "Dpkg::Options::=--force-confdef",
            "-o",
            "Dpkg::Options::=--force-confold",
            "install",
            package,
        ])
        .stdin(Stdio::null());
    crate::jobs::spawn(cmd)
}

/// `apt-get update` through PolicyKit; streams output lines.
pub fn refresh_package_lists() -> std::sync::mpsc::Receiver<crate::jobs::JobEvent> {
    let mut cmd = Command::new("pkexec");
    cmd.arg("env")
        .arg("DEBIAN_FRONTEND=noninteractive")
        .args([
            "apt-get",
            "-o",
            "APT::Status-Fd=1",
            "-o",
            "Acquire::http::Timeout=20",
            "update",
        ])
        .stdin(Stdio::null());
    crate::jobs::spawn(cmd)
}

/// What one install job covers.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct UpdatePlan {
    apt: AptPart,
    snap: bool,
    flatpak: bool,
    /// Applications from Reefora Hub.
    hub: bool,
    firmware: bool,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
enum AptPart {
    #[default]
    Nothing,
    Everything,
    Only(Vec<String>),
}

impl UpdatePlan {
    /// One group, or with `None` all groups but firmware: that one has a risk
    /// of its own and is always started by itself.
    pub fn new(group: Option<UpdateGroup>, updates: &[PackageUpdate], hub: bool) -> Self {
        let chosen: Vec<&PackageUpdate> = updates
            .iter()
            .filter(|u| match group {
                Some(group) => u.group() == group,
                None => u.group() != UpdateGroup::Firmware,
            })
            .collect();
        let from = |source: &str| chosen.iter().any(|u| u.source == source);
        let names: Vec<String> = chosen
            .iter()
            .filter(|u| matches!(u.source.as_str(), "apt" | ""))
            .map(|u| u.name.clone())
            .collect();
        UpdatePlan {
            apt: match group {
                _ if names.is_empty() => AptPart::Nothing,
                None => AptPart::Everything,
                Some(_) => AptPart::Only(names),
            },
            snap: from("snap"),
            flatpak: from("flatpak"),
            hub: hub && matches!(group, None | Some(UpdateGroup::Apps)),
            firmware: from("firmware"),
        }
    }

    /// One password prompt for the system part, streamed live; user-installed
    /// Flatpaks update afterwards without a password. The applications come
    /// last and still update when apt fails, but not when the prompt was
    /// cancelled.
    fn script(&self) -> String {
        // Ubuntu phases some upgrades; installing is an explicit user action,
        // so include them instead of silently doing nothing. The apt result
        // decides the exit status; snap and Flatpak report their own errors in
        // the log.
        let apt = "export DEBIAN_FRONTEND=noninteractive; \
            apt-get -y -o APT::Status-Fd=1 -o APT::Get::Always-Include-Phased-Updates=true \
            -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold";
        let mut root = String::new();
        match &self.apt {
            AptPart::Nothing => {}
            AptPart::Everything => root += &format!("{apt} upgrade; status=$?; "),
            AptPart::Only(names) => {
                let names: Vec<String> = names.iter().map(|n| shell_quote(n)).collect();
                let names = names.join(" ");
                // `install` marks what it touches as chosen by the user; put
                // the automatic marks back so autoremove keeps working.
                root += &format!(
                    "auto=$(apt-mark showauto {names}); \
                     {apt} install --only-upgrade {names}; status=$?; \
                     if [ -n \"$auto\" ]; then apt-mark auto $auto >/dev/null; fi; "
                );
            }
        }
        if self.snap {
            root += "echo 'Updating snap apps…'; snap refresh; ";
        }
        if self.flatpak {
            root += "echo 'Updating Flatpak apps (system)…'; \
                flatpak update --system -y --noninteractive; ";
        }

        let mut script = "status=0; ".to_owned();
        if !root.is_empty() {
            script += &format!(
                "pkexec sh -c {}; status=$?; \
                 case $status in 126|127) exit $status;; esac; ",
                shell_quote(&format!("status=0; {root}exit $status"))
            );
        }
        if self.flatpak {
            script += "echo 'Updating Flatpak apps (user)…'; \
                flatpak update --user -y --noninteractive; ";
        }
        if self.hub {
            script += "echo 'Updating applications…'; \
                app-hub update-all --apps-only --yes || status=1; ";
        }
        if self.firmware {
            script += "fwupdmgr update --assume-yes --no-reboot-check || status=1; ";
        }
        script + "exit $status"
    }

    pub fn install(&self) -> std::sync::mpsc::Receiver<crate::jobs::JobEvent> {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &self.script()]).stdin(Stdio::null());
        crate::jobs::spawn(cmd)
    }
}

pub fn reboot_required() -> bool {
    Path::new("/var/run/reboot-required").exists()
}

pub fn reboot_packages() -> Vec<String> {
    fs::read_to_string("/var/run/reboot-required.pkgs")
        .map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|l| l.rsplit('/').next().unwrap_or(l).to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Reboot the machine. An active desktop session can reboot through logind
/// without a prompt; otherwise fall back to pkexec with a path that exists on
/// every Ubuntu system. Returns a message for the toast/activity log.
pub fn schedule_reboot() -> Result<String, String> {
    if command_exists("systemctl") {
        match Command::new("systemctl").arg("reboot").output() {
            Ok(out) if out.status.success() => return Ok("The system is restarting.".to_owned()),
            Ok(out) => {
                let code = out.status.code().unwrap_or(-1);
                if code == 0 {
                    return Ok("The system is restarting.".to_owned());
                }
                // Polkit may refuse a non-interactive reboot; try pkexec below.
                let _ = out;
            }
            Err(_) => {}
        }
    }
    let mut last_err = "Could not reboot the system.".to_owned();
    for args in [
        &["systemctl", "reboot"][..],
        &["/usr/sbin/shutdown", "-r", "+1"][..],
        &["/sbin/shutdown", "-r", "+1"][..],
    ] {
        if !command_exists("pkexec") {
            break;
        }
        match Command::new("pkexec").args(args).output() {
            Ok(out) if out.status.success() => {
                return Ok(if args[0] == "systemctl" {
                    "The system is restarting.".to_owned()
                } else {
                    "Restart scheduled; the system will reboot in one minute.".to_owned()
                });
            }
            Ok(out) => {
                let code = out.status.code().unwrap_or(-1);
                if code == 126 || code == 127 {
                    return Err("Authentication was cancelled.".to_owned());
                }
                let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                if !err.is_empty() {
                    last_err = err;
                }
            }
            Err(err) => last_err = format!("pkexec failed: {err}"),
        }
    }
    Err(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn updates() -> Vec<PackageUpdate> {
        let apt = |line: &str| parse_apt_line(line).unwrap();
        let other = |name: &str, source: &str| PackageUpdate {
            name: name.to_owned(),
            source: source.to_owned(),
            ..Default::default()
        };
        vec![
            apt("libssl3/resolute-updates,resolute-security 3.5-2 amd64 [upgradable from: 3.5-1]"),
            apt("mesa/resolute-updates 26.1 amd64 [upgradable from: 26.0]"),
            PackageUpdate {
                app: true,
                ..apt("code/stable 1.9 amd64 [upgradable from: 1.8]")
            },
            other("vlc", "snap"),
            other("org.gimp.GIMP", "flatpak"),
            other("System Firmware", "firmware"),
        ]
    }

    #[test]
    fn updates_fall_into_groups() {
        let list = updates();
        assert_eq!(
            (list[0].old.as_str(), list[0].new.as_str()),
            ("3.5-1", "3.5-2")
        );
        let groups: Vec<UpdateGroup> = list.iter().map(PackageUpdate::group).collect();
        use UpdateGroup::*;
        assert_eq!(groups, [Security, Ubuntu, Apps, Apps, Apps, Firmware]);
        assert!(parse_apt_line("Listing...").is_none() && parse_apt_line("").is_none());
    }

    /// Run a plan with stand-ins for the real commands. Returns the exit
    /// status and the commands it started, with what matters of their words.
    fn run(name: &str, plan: &UpdatePlan, pkexec: Option<i32>, apt: i32) -> (i32, String) {
        let dir = std::env::temp_dir().join(format!("hs-updates-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        fs::write(&log, "").unwrap();
        let note = format!(">> '{}'", log.display());
        for (command, body) in [
            // Runs `sh -c <script>` like the real one, or is cancelled.
            (
                "pkexec",
                pkexec.map_or("shift; exec /bin/sh \"$@\"".to_owned(), |c| {
                    format!("exit {c}")
                }),
            ),
            (
                "apt-get",
                format!("for last; do :; done; echo apt:$last {note}; exit {apt}"),
            ),
            (
                "apt-mark",
                format!("[ $1 = showauto ] && echo $2 || echo mark:$*  {note}"),
            ),
            ("snap", format!("echo snap {note}")),
            ("flatpak", format!("echo flatpak$2 {note}")),
            ("app-hub", format!("echo hub {note}")),
            ("fwupdmgr", format!("echo firmware {note}")),
        ] {
            let path = dir.join(command);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let out = Command::new("/bin/sh")
            .args(["-c", &plan.script()])
            .env("PATH", &dir)
            .output()
            .unwrap();
        let started = fs::read_to_string(&log).unwrap().replace('\n', " ");
        let _ = fs::remove_dir_all(&dir);
        (out.status.code().unwrap(), started.trim().to_owned())
    }

    #[test]
    fn each_group_installs_only_its_own() {
        let list = updates();
        let plan = |group| UpdatePlan::new(group, &list, true);
        let ok = |s: &str| (0, s.to_owned());
        let all = plan(None);
        assert_eq!(
            run("all", &all, None, 0),
            ok("apt:upgrade snap flatpak--system flatpak--user hub")
        );
        assert_eq!(
            run("security", &plan(Some(UpdateGroup::Security)), None, 0),
            ok("apt:libssl3 mark:auto libssl3")
        );
        assert_eq!(
            run("ubuntu", &plan(Some(UpdateGroup::Ubuntu)), None, 0),
            ok("apt:mesa mark:auto mesa")
        );
        assert_eq!(
            run("apps", &plan(Some(UpdateGroup::Apps)), None, 0),
            ok("apt:code mark:auto code snap flatpak--system flatpak--user hub")
        );
        // Firmware never needs, or joins, the rest.
        assert_eq!(
            run("firmware", &plan(Some(UpdateGroup::Firmware)), Some(1), 0),
            ok("firmware")
        );
        // apt failed: the applications still update, the failure is kept.
        assert_eq!(
            run("failed", &all, None, 100),
            (
                100,
                "apt:upgrade snap flatpak--system flatpak--user hub".to_owned()
            )
        );
        // The password prompt was cancelled: nothing else starts.
        assert_eq!(run("cancelled", &all, Some(126), 0), (126, String::new()));
        // Only applications waiting: no password for the system part.
        assert_eq!(
            run("hub", &UpdatePlan::new(None, &[], true), Some(1), 0),
            ok("hub")
        );
    }
}

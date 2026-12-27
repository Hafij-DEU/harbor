//! "Free Up Space" — a standalone cleaner (no App Hub required).
//! Finds: downloaded package files, unused dependencies, leftover /etc
//! configs of removed packages, old snap revisions, unused Flatpak runtimes
//! and app data left behind by removed Flatpak/Snap apps. User files go to
//! the Trash (recoverable); privileged work runs through one pkexec prompt.

use std::sync::mpsc::Receiver;

use crate::browser_clean;
use crate::jobs::{self, JobEvent};
use crate::native::{self, exec, files, have, run, say};

fn str_list(v: Option<&serde_json::Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Default, serde::Serialize)]
pub struct CleanerItem {
    pub label: String,
    pub detail: String,
    pub size: i64,
    pub selected: bool,
    pub path: String,
    /// Root-plan step for this item (granular root groups only):
    /// ("apt_purge", pkg) or ("snap_remove", name, rev)
    pub step: Vec<String>,
    /// "delete" groups (browser deep clean): every file or folder this row
    /// deletes, and the browser processes that must not be running.
    pub paths: Vec<String>,
    pub procs: Vec<String>,
}

#[derive(Clone, Default, serde::Serialize)]
pub struct CleanerGroup {
    pub title: String,
    pub description: String,
    pub granular: bool,
    pub action: String,
    /// Non-granular groups: whole-group action, keyed into the root plan.
    pub root_plan: Vec<Vec<String>>,
    pub user_cmds: Vec<Vec<String>>,
    pub note: String,
    pub items: Vec<CleanerItem>,
    pub enabled: bool,
}

impl CleanerGroup {
    pub fn size(&self) -> i64 {
        self.items.iter().map(|i| i.size).sum()
    }

    pub fn selected_size(&self) -> i64 {
        if self.granular {
            self.items
                .iter()
                .filter(|i| i.selected)
                .map(|i| i.size)
                .sum()
        } else if self.enabled {
            self.size()
        } else {
            0
        }
    }
}

/// Names after "Remv " in an apt simulation.
fn parse_removed(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("Remv ")?.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

fn root_group(title: &str, description: &str, step: &str, items: Vec<CleanerItem>) -> CleanerGroup {
    CleanerGroup {
        title: title.to_owned(),
        description: description.to_owned(),
        granular: step.is_empty(),
        action: "root".to_owned(),
        root_plan: if step.is_empty() {
            Vec::new()
        } else {
            vec![vec![step.to_owned()]]
        },
        items,
        enabled: true,
        ..Default::default()
    }
}

fn item(label: &str, detail: &str, size: i64, step: &[&str]) -> CleanerItem {
    CleanerItem {
        label: label.to_owned(),
        detail: detail.to_owned(),
        size,
        selected: true,
        step: step.iter().map(|s| (*s).to_owned()).collect(),
        ..Default::default()
    }
}

fn package_files() -> CleanerGroup {
    let items = files::list("/var/cache/apt/archives")
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "deb"))
        .map(|p| item(&files::name(p), "", files::size(p), &[]))
        .collect();
    root_group(
        "Downloaded package files",
        "Old .deb files in /var/cache/apt/archives. apt downloads them again if needed.",
        "apt_clean",
        items,
    )
}

fn unused_packages() -> CleanerGroup {
    let names = parse_removed(&run(&["apt-get", "-s", "autoremove"], 120).out);
    let sizes = crate::inventory::package_sizes(&names);
    let items = names
        .iter()
        .map(|n| item(n, "", sizes.get(n).copied().unwrap_or(0), &[]))
        .collect();
    root_group(
        "Unused dependencies",
        "Packages installed only as dependencies of apps that are gone (apt autoremove).",
        "apt_autoremove",
        items,
    )
}

fn leftover_settings() -> CleanerGroup {
    let text = run(
        &[
            "dpkg-query",
            "-W",
            "-f=${db:Status-Abbrev} ${binary:Package}\n",
        ],
        60,
    )
    .out;
    let items = text
        .lines()
        .filter(|l| l.starts_with("rc"))
        .filter_map(|l| l.split_whitespace().nth(1))
        .map(|p| {
            let detail = "dpkg “rc” — config kept by the package manager";
            item(p, detail, 0, &["apt_purge", p])
        })
        .collect();
    root_group(
        "Leftover system settings",
        "Configuration files in /etc kept after removing these packages (dpkg “rc” state).",
        "",
        items,
    )
}

fn old_snaps() -> CleanerGroup {
    let text = run(&["snap", "list", "--all"], 30).out;
    let items = text
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 6 || !cols.last()?.contains("disabled") {
                return None;
            }
            let (name, rev) = (cols[0], cols[2]);
            let file = format!("/var/lib/snapd/snaps/{name}_{rev}.snap");
            Some(item(
                &format!("{name} (revision {rev})"),
                "disabled revision kept after an update",
                files::size(file.as_ref()),
                &["snap_remove", name, rev],
            ))
        })
        .collect();
    root_group(
        "Old Snap versions",
        "Disabled revisions kept after snap updates.",
        "",
        items,
    )
}

/// The numbered (name, branch) lines of `flatpak uninstall`.
fn parse_flatpak_refs(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|line| {
            let mut words = line
                .split_whitespace()
                .filter(|w| !w.starts_with('[') && !w.ends_with(']'));
            words.next()?.strip_suffix('.')?.parse::<u32>().ok()?;
            Some((words.next()?, words.next()?))
        })
        .collect()
}

fn unused_flatpaks() -> CleanerGroup {
    let mut group = root_group(
        "Unused Flatpak runtimes",
        "Runtimes and extensions no installed Flatpak app needs.",
        "flatpak_unused_system",
        Vec::new(),
    );
    for scope in ["--system", "--user"] {
        // Answering "n" lists them and changes nothing.
        let cmd = exec::command(&["flatpak", "uninstall", scope, "--unused"]);
        let text = exec::collect(cmd, 60, "n\n").out;
        let refs = parse_flatpak_refs(&text);
        match (scope, refs.is_empty()) {
            ("--system", true) => group.root_plan.clear(),
            ("--user", false) => group.user_cmds.push(
                "flatpak uninstall --user --unused -y --noninteractive"
                    .split(' ')
                    .map(str::to_owned)
                    .collect(),
            ),
            _ => {}
        }
        group.items.extend(refs.iter().map(|(name, branch)| {
            let detail = format!("{branch} · {}", &scope[2..]);
            item(name, &detail, 0, &["flatpak_unused", scope])
        }));
    }
    group
}

/// Folders in `dir` that belong to none of the `installed` apps.
fn orphans(dir: &str, installed: &[String], detail: &str) -> Vec<CleanerItem> {
    files::list(files::expand(dir))
        .iter()
        .filter(|p| p.is_dir() && !installed.contains(&files::name(p)))
        .map(|p| CleanerItem {
            path: p.to_string_lossy().into_owned(),
            ..item(&files::name(p), detail, files::size(p), &[])
        })
        .filter(|i| i.size > 0)
        .collect()
}

/// The first column of a list command. `None` when the command is there but
/// failed: then nothing may be taken for left behind.
fn installed(argv: &[&str], skip: usize) -> Option<Vec<String>> {
    if !have(argv[0]) {
        return Some(Vec::new());
    }
    let list = run(argv, 30);
    list.ok().then(|| {
        list.out
            .lines()
            .skip(skip)
            .filter_map(|l| l.split_whitespace().next())
            .map(str::to_owned)
            .collect()
    })
}

fn removed_app_data() -> CleanerGroup {
    let mut items = Vec::new();
    if let Some(ids) = installed(&["flatpak", "list", "--app", "--columns=application"], 0) {
        let detail = "~/.var/app — app data of an uninstalled Flatpak";
        items.extend(orphans("~/.var/app", &ids, detail));
    }
    if let Some(names) = installed(&["snap", "list"], 1) {
        let detail = "~/snap — data of an uninstalled snap";
        items.extend(orphans("~/snap", &names, detail));
    }
    CleanerGroup {
        action: "trash".to_owned(),
        ..root_group(
            "App data of removed applications",
            "Settings and data of Flatpak and snap apps that are no longer installed. Moved to the Trash.",
            "",
            items,
        )
    }
}

/// Scan the system for cleanable space. Blocking; run on a background thread.
pub fn scan() -> Result<Vec<CleanerGroup>, String> {
    let parts: [fn() -> CleanerGroup; 6] = [
        package_files,
        unused_packages,
        leftover_settings,
        old_snaps,
        unused_flatpaks,
        removed_app_data,
    ];
    let mut groups = Vec::new();
    if std::env::var("REEFORA_SETTINGS_OPEN_CLEANER").as_deref() != Ok("browsers") {
        groups = native::parallel(&parts, 4, |part| part());
        groups.retain(|g| !g.items.is_empty());
    }
    groups.extend(browser_clean::scan());
    Ok(groups)
}

/// The user's pick from a scan, ready for [`execute`].
pub struct CleanerSelection {
    pub trash: Vec<String>,
    pub plan: serde_json::Map<String, serde_json::Value>,
    pub user: Vec<Vec<String>>,
    /// Browser deep clean: [{"label", "paths", "procs"}], deleted for good.
    pub delete: Vec<serde_json::Value>,
    pub selected_bytes: i64,
}

pub fn selection(groups: &[CleanerGroup]) -> CleanerSelection {
    let mut trash = Vec::new();
    let mut plan = serde_json::Map::new();
    let mut user: Vec<Vec<String>> = Vec::new();
    let mut selected_bytes = 0i64;
    let mut delete = Vec::new();
    let mut apt_purge: Vec<String> = Vec::new();
    let mut snap_remove: Vec<(String, String)> = Vec::new();

    for g in groups {
        if g.granular {
            for item in &g.items {
                if !item.selected {
                    continue;
                }
                selected_bytes += item.size;
                match g.action.as_str() {
                    "delete" => delete.push(serde_json::json!({
                        "label": format!("{} · {}", g.title, item.label),
                        "paths": item.paths,
                        "procs": item.procs,
                    })),
                    "trash" => {
                        if !item.path.is_empty() {
                            trash.push(item.path.clone());
                        }
                    }
                    "root" => match item.step.first().map(String::as_str) {
                        Some("apt_purge") => {
                            if let Some(pkg) = item.step.get(1) {
                                apt_purge.push(pkg.clone());
                            }
                        }
                        Some("snap_remove") => {
                            if let (Some(name), Some(rev)) = (item.step.get(1), item.step.get(2)) {
                                snap_remove.push((name.clone(), rev.clone()));
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        } else if g.enabled {
            selected_bytes += g.size();
            for step in &g.root_plan {
                match step.first().map(String::as_str) {
                    Some("apt_clean") => {
                        plan.insert("apt_clean".to_owned(), serde_json::json!(true));
                    }
                    Some("apt_autoremove") => {
                        plan.insert("apt_autoremove".to_owned(), serde_json::json!(true));
                    }
                    Some("flatpak_unused_system") => {
                        plan.insert("flatpak_unused_system".to_owned(), serde_json::json!(true));
                    }
                    _ => {}
                }
            }
            user.extend(g.user_cmds.iter().cloned());
        }
    }
    if !apt_purge.is_empty() {
        plan.insert("apt_purge".to_owned(), serde_json::json!(apt_purge));
    }
    if !snap_remove.is_empty() {
        plan.insert(
            "snap_remove".to_owned(),
            serde_json::json!(snap_remove
                .iter()
                .map(|(n, r)| vec![n.clone(), r.clone()])
                .collect::<Vec<_>>()),
        );
    }
    CleanerSelection {
        trash,
        plan,
        user,
        delete,
        selected_bytes,
    }
}

/// Start the clean-up; its output streams into the activity log.
pub fn execute(sel: &CleanerSelection) -> Receiver<JobEvent> {
    let plan = serde_json::json!({
        "delete": sel.delete, "trash": sel.trash, "user": sel.user, "root": sel.plan,
    });
    let mut cmd = native::helper("clean");
    cmd.arg(plan.to_string());
    jobs::spawn(cmd)
}

/// The helper side of [`execute`]: everything of the user first (browser
/// data, Trash, `--user` commands), then one pkexec prompt for the root plan.
/// Returns the first failure's exit code.
pub fn run_plan(args: &[String]) -> i32 {
    let Some(plan) = args
        .first()
        .and_then(|a| serde_json::from_str::<serde_json::Value>(a).ok())
    else {
        say("no plan");
        return 2;
    };
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let mut result = 0;
    let mut note = |code: i32| {
        if result == 0 {
            result = code;
        }
    };
    for row in list(&plan["delete"]) {
        let (paths, procs) = (str_list(row.get("paths")), str_list(row.get("procs")));
        let label = row["label"].as_str().unwrap_or("");
        note(i32::from(!browser_clean::delete(label, &paths, &procs)));
    }
    for path in str_list(plan.get("trash")) {
        let done = run(&["gio", "trash", "--", &path], 600);
        if done.ok() {
            say(&format!("moved to Trash: {path}"));
        } else {
            say(&format!("could not trash {path}: {}", done.err.trim()));
        }
        note(done.code);
    }
    for argv in list(&plan["user"]) {
        let argv = str_list(Some(&argv));
        if !argv.is_empty() {
            note(native::run_log(exec::command(&argv)));
        }
    }
    if plan["root"].as_object().is_some_and(|r| !r.is_empty()) {
        let mut cmd = native::helper("packages-root");
        cmd.arg(plan["root"].to_string());
        note(native::stream(cmd, say));
    }
    say("Free-up-space finished.");
    result
}

pub fn human_bytes(bytes: i64) -> String {
    if bytes <= 0 {
        return "0 B".to_owned();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < units.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else if size >= 100.0 {
        format!("{size:.0} {}", units[unit])
    } else {
        format!("{size:.1} {}", units[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_simulations() {
        assert_eq!(
            parse_removed("Reading...\nRemv libfoo [1.2]\nInst x\n"),
            ["libfoo"]
        );
        let text = "These runtimes:\n\n 1.\t \torg.a.Platform\t46\tr\n 2. [✓] org.b.GL 1.4 r\n\nUninstall? n\n";
        assert_eq!(
            parse_flatpak_refs(text),
            [("org.a.Platform", "46"), ("org.b.GL", "1.4")]
        );
    }
}

//! System work that runs outside the window: the app starts itself as
//! `reefora-settings --helper AREA ARGS...`, through pkexec for root work, and
//! streams the output into the log on screen. Root areas accept only their
//! own fixed operations with checked names.
//!
//! | Area | What it does | Root |
//! |---|---|---|
//! | `tweaks` | Advanced settings: `user apply:ID revert:ID ...` | no |
//! | `tweaks-root` | `tweak-apply:ID tweak-revert:ID ...` | yes |
//! | `security` | Privacy & security actions | no |
//! | `security-root` | its fixed root operations | yes |
//! | `clean` | Free Up Space: the user's part, then `packages-root` | no |
//! | `packages-root` | uninstalls and package clean-up (JSON plan) | yes |

pub mod exec;
pub mod files;
pub mod former_names;

use std::process::{Command, Stdio};

pub use exec::{have, run, run_log, say, stream, Output};

/// "0.5.74", or "0.5.74 nightly 20261227" in a nightly build
/// (`packaging/build-deb.sh --nightly`).
pub fn version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match option_env!("REEFORA_NIGHTLY") {
        Some(day) if !day.is_empty() => format!("{version} nightly {day}"),
        _ => version.to_owned(),
    }
}

/// Exit code for a refused operation.
pub const REFUSED: i32 = 3;

/// `main` calls this first: `Some(code)` when the process was a helper.
pub fn dispatch() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--helper") {
        return None;
    }
    let area = args.next().unwrap_or_default();
    let args: Vec<String> = args.collect();
    if area.ends_with("-root") && unsafe { libc::geteuid() } != 0 {
        say("needs administrator rights");
        return Some(2);
    }
    Some(match area.as_str() {
        "tweaks" => crate::advanced::tweaks::apply_user(&args),
        "tweaks-root" => crate::advanced::tweaks::apply_root(&args),
        "security" => crate::security::backend::action(&args),
        "security-root" => crate::security::root::run(&args),
        "clean" => crate::cleaner::run_plan(&args),
        "packages-root" => crate::inventory::root_plan(&args),
        _ => {
            say(&format!("refused: {area}"));
            REFUSED
        }
    })
}

/// The `REEFORA_SETTINGS_DUMP` diagnostic: read-only, for comparing versions.
pub fn dump(part: &str) -> String {
    let mut words = part.split(' ');
    let (part, args) = (
        words.next().unwrap_or(""),
        words.map(str::to_owned).collect::<Vec<_>>(),
    );
    let json = |v: serde_json::Result<String>| v.unwrap_or_else(|e| e.to_string());
    match part {
        "tweaks" => json(serde_json::to_string(
            &crate::advanced::tweaks::read()
                .iter()
                .map(|(t, on)| (t.id, on))
                .collect::<std::collections::BTreeMap<_, _>>(),
        )),
        "cleaner" => match crate::cleaner::scan() {
            Ok(groups) => json(serde_json::to_string(&groups)),
            Err(e) => e,
        },
        "inventory" => match crate::inventory::list() {
            Ok(apps) => json(serde_json::to_string(&apps)),
            Err(e) => e,
        },
        "displays" => json(serde_json::to_string(&crate::system::display_monitors())),
        "extensions" => match crate::desktop::shell::list() {
            Ok((on, list)) => format!("{on} {list:#?}"),
            Err(e) => e,
        },
        // GNOME version, then the words to look for.
        "search" => match crate::desktop::shell::search(&args[1..].join(" "), &args[0]) {
            Ok(found) => found.iter().map(|f| format!("{}\n", f.uuid)).collect(),
            Err(e) => e,
        },
        "library" => format!("{:#?}", crate::hub::load_library()),
        _ => crate::security::backend::read(part, &args).to_string(),
    }
}

/// This program's file. After an update replaced it, the kernel reports the
/// old one as "... (deleted)": the new file is at the same place.
fn own_path() -> std::path::PathBuf {
    let path = std::env::current_exe().unwrap_or_else(|_| "/usr/local/bin/reefora-settings".into());
    match path.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        Some(p) => p.into(),
        None => path,
    }
}

/// The app started as a helper. Areas ending in `-root` go through pkexec.
pub fn helper(area: &str) -> Command {
    let mut cmd = if area.ends_with("-root") {
        let mut cmd = Command::new("pkexec");
        cmd.arg(own_path());
        cmd
    } else {
        Command::new(own_path())
    };
    cmd.args(["--helper", area]).stdin(Stdio::null());
    cmd
}

/// `f` over `items` on `threads` threads, results in the order of `items`.
pub fn parallel<T: Sync, R: Send>(
    items: &[T],
    threads: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut found: Vec<(usize, R)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(items.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            return mine;
                        };
                        mine.push((i, f(item)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    });
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, r)| r).collect()
}

/// "2026-12-27 14:05" in local time.
pub fn local_minute() -> String {
    let now = seconds() as libc::time_t;
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut t) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min
    )
}

/// "2026-12-27" in UTC for a unix time.
pub fn utc_day(seconds: u64) -> String {
    let at = seconds as libc::time_t;
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::gmtime_r(&at, &mut t) };
    format!(
        "{:04}-{:02}-{:02}",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday
    )
}

/// Seconds since 1970.
pub fn seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// An error without Rust's " (os error N)" ending.
pub fn reason(e: &std::io::Error) -> String {
    let text = e.to_string();
    match text.find(" (os error") {
        Some(at) => text[..at].to_owned(),
        None => text,
    }
}

/// A GET request; the body as text.
pub fn http_get(url: &str) -> Result<String, String> {
    agent()
        .get(url)
        .header("User-Agent", "Settings")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| e.to_string())
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .build()
        .into()
}

/// A value for a URL query.
pub fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_keeps_the_order() {
        let items: Vec<u32> = (0..50).collect();
        assert_eq!(
            parallel(&items, 8, |n| n * 2),
            (0..50).map(|n| n * 2).collect::<Vec<_>>()
        );
        assert!(parallel(&[] as &[u32], 8, |n| *n).is_empty());
    }

    #[test]
    fn days_and_urls() {
        assert_eq!(utc_day(0), "1970-01-01");
        assert_eq!(utc_day(1_709_164_800), "2024-02-29");
        assert_eq!(url_encode("dash to é&"), "dash%20to%20%C3%A9%26");
    }
}

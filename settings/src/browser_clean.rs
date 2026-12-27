//! Per-browser deep clean: each installed browser's caches and data, grouped
//! by kind, so the user sees exactly what goes before choosing. Only paths
//! inside the home folder are ever deleted, links are never followed, and a
//! browser that is running is skipped (deleting under it would corrupt it).

use std::path::{Path, PathBuf};

use crate::cleaner::{CleanerGroup, CleanerItem};
use crate::native::{self, files, say};

/// What can be cleaned. Names are relative to a profile ("p:"), the browser's
/// settings folder ("r:"), the profile's folder in the cache ("c:") or the
/// cache folder itself ("cr:").
struct Kind {
    label: &'static str,
    detail: &'static str,
    /// Ticked by default.
    selected: bool,
    chromium: &'static [&'static str],
    firefox: &'static [&'static str],
}

struct Browser {
    name: &'static str,
    firefox: bool,
    procs: &'static [&'static str],
    /// (settings folder, cache folder) of the deb, Snap and Flatpak versions.
    places: &'static [(&'static str, &'static str)],
}

const KINDS: &[Kind] = &[
    Kind {
        label: "Web cache",
        detail: "pages, images and scripts saved for faster loading",
        selected: true,
        chromium: &["c:Cache", "c:Code Cache", "p:Cache", "p:Code Cache"],
        firefox: &[
            "c:cache2",
            "c:startupCache",
            "c:jumpListCache",
            "c:thumbnails",
            "p:startupCache",
        ],
    },
    Kind {
        label: "GPU and shader cache",
        detail: "compiled graphics shaders, rebuilt on demand",
        selected: true,
        chromium: &[
            "p:GPUCache",
            "p:DawnGraphiteCache",
            "p:DawnWebGPUCache",
            "p:DawnCache",
            "r:GrShaderCache",
            "r:ShaderCache",
            "r:GraphiteDawnCache",
            "cr:GrShaderCache",
            "cr:ShaderCache",
        ],
        firefox: &["p:shader-cache", "c:shader-cache"],
    },
    Kind {
        label: "Offline site cache",
        detail: "service-worker caches of websites; sites refill them",
        selected: true,
        chromium: &[
            "p:Service Worker/CacheStorage",
            "p:Service Worker/ScriptCache",
        ],
        firefox: &[],
    },
    Kind {
        label: "Crash reports and logs",
        detail: "old crash dumps and telemetry pings",
        selected: true,
        chromium: &[
            "r:Crash Reports",
            "r:Crashpad",
            "r:BrowserMetrics",
            "p:BrowserMetrics",
        ],
        firefox: &[
            "r:Crash Reports",
            "p:crashes",
            "p:minidumps",
            "p:datareporting/archived",
            "p:saved-telemetry-pings",
        ],
    },
    Kind {
        label: "Downloaded update files",
        detail: "component and extension installers already applied",
        selected: true,
        chromium: &[
            "r:component_crx_cache",
            "r:extensions_crx_cache",
            "p:Extensions/Temp",
        ],
        firefox: &[],
    },
    Kind {
        label: "Browsing history",
        detail: "visited pages and typed addresses (bookmarks are kept)",
        selected: false,
        chromium: &[
            "p:History",
            "p:History-journal",
            "p:Visited Links",
            "p:Top Sites",
            "p:Top Sites-journal",
            "p:Shortcuts",
            "p:Shortcuts-journal",
        ],
        firefox: &["p:formhistory.sqlite", "p:sessionstore-backups"],
    },
    Kind {
        label: "Cookies and site storage",
        detail: "signs you out of every website",
        selected: false,
        chromium: &[
            "p:Cookies",
            "p:Cookies-journal",
            "p:Network/Cookies",
            "p:Network/Cookies-journal",
            "p:Local Storage",
            "p:Session Storage",
            "p:IndexedDB",
            "p:WebStorage",
            "p:Service Worker/Database",
        ],
        firefox: &[
            "p:cookies.sqlite",
            "p:cookies.sqlite-wal",
            "p:webappsstore.sqlite",
            "p:storage/default",
        ],
    },
];

const BROWSERS: &[Browser] = &[
    Browser {
        name: "Firefox",
        firefox: true,
        procs: &["firefox", "firefox-bin"],
        places: &[
            ("~/.mozilla/firefox", "~/.cache/mozilla/firefox"),
            (
                "~/snap/firefox/common/.mozilla/firefox",
                "~/snap/firefox/common/.cache/mozilla/firefox",
            ),
            (
                "~/.var/app/org.mozilla.firefox/.mozilla/firefox",
                "~/.var/app/org.mozilla.firefox/cache/mozilla/firefox",
            ),
        ],
    },
    Browser {
        name: "LibreWolf",
        firefox: true,
        procs: &["librewolf"],
        places: &[
            ("~/.librewolf", "~/.cache/librewolf"),
            (
                "~/.var/app/io.gitlab.librewolf-community/.librewolf",
                "~/.var/app/io.gitlab.librewolf-community/cache/librewolf",
            ),
        ],
    },
    Browser {
        name: "Google Chrome",
        firefox: false,
        procs: &["chrome"],
        places: &[
            ("~/.config/google-chrome", "~/.cache/google-chrome"),
            (
                "~/.var/app/com.google.Chrome/config/google-chrome",
                "~/.var/app/com.google.Chrome/cache/google-chrome",
            ),
        ],
    },
    Browser {
        name: "Chromium",
        firefox: false,
        procs: &["chromium", "chromium-browse", "chromium-browser"],
        places: &[
            ("~/.config/chromium", "~/.cache/chromium"),
            (
                "~/snap/chromium/common/chromium",
                "~/snap/chromium/common/.cache/chromium",
            ),
            (
                "~/.var/app/org.chromium.Chromium/config/chromium",
                "~/.var/app/org.chromium.Chromium/cache/chromium",
            ),
        ],
    },
    Browser {
        name: "Brave",
        firefox: false,
        procs: &["brave"],
        places: &[
            (
                "~/.config/BraveSoftware/Brave-Browser",
                "~/.cache/BraveSoftware/Brave-Browser",
            ),
            (
                "~/snap/brave/current/.config/BraveSoftware/Brave-Browser",
                "~/snap/brave/common/.cache/BraveSoftware/Brave-Browser",
            ),
            (
                "~/.var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
                "~/.var/app/com.brave.Browser/cache/BraveSoftware/Brave-Browser",
            ),
        ],
    },
    Browser {
        name: "Microsoft Edge",
        firefox: false,
        procs: &["msedge"],
        places: &[
            ("~/.config/microsoft-edge", "~/.cache/microsoft-edge"),
            (
                "~/.var/app/com.microsoft.Edge/config/microsoft-edge",
                "~/.var/app/com.microsoft.Edge/cache/microsoft-edge",
            ),
        ],
    },
    Browser {
        name: "Opera",
        firefox: false,
        procs: &["opera"],
        places: &[
            ("~/.config/opera", "~/.cache/opera"),
            (
                "~/snap/opera/current/.config/opera",
                "~/snap/opera/common/.cache/opera",
            ),
            (
                "~/.var/app/com.opera.Opera/config/opera",
                "~/.var/app/com.opera.Opera/cache/opera",
            ),
        ],
    },
    Browser {
        name: "Vivaldi",
        firefox: false,
        procs: &["vivaldi-bin", "vivaldi"],
        places: &[
            ("~/.config/vivaldi", "~/.cache/vivaldi"),
            (
                "~/.var/app/com.vivaldi.Vivaldi/config/vivaldi",
                "~/.var/app/com.vivaldi.Vivaldi/cache/vivaldi",
            ),
        ],
    },
    Browser {
        name: "Yandex Browser",
        firefox: false,
        procs: &["yandex_browser"],
        places: &[("~/.config/yandex-browser", "~/.cache/yandex-browser")],
    },
];

fn real_home() -> PathBuf {
    let home = files::home();
    home.canonicalize().unwrap_or(home)
}

/// A real path (not a link) strictly inside `home`.
fn inside(path: &Path, home: &Path) -> bool {
    !path.is_symlink()
        && path
            .canonicalize()
            .is_ok_and(|real| real.starts_with(home) && real != home)
}

/// Is one of these programs running?
fn running<S: AsRef<str>>(procs: &[S]) -> bool {
    files::list("/proc").iter().any(|p| {
        files::name(p).starts_with(|c: char| c.is_ascii_digit()) && {
            let name = files::read(p.join("comm"));
            procs.iter().any(|want| want.as_ref() == name.trim())
        }
    })
}

fn short(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The profile folders of one browser.
fn profiles(firefox: bool, root: &Path) -> Vec<PathBuf> {
    let mut found = files::list(root);
    if firefox {
        found.retain(|d| d.join("prefs.js").is_file() || d.join("times.json").is_file());
        return found;
    }
    found.retain(|d| {
        let name = files::name(d);
        matches!(
            name.as_str(),
            "Default" | "System Profile" | "Guest Profile"
        ) || name.starts_with("Profile ")
    });
    if found.is_empty() && root.join("Preferences").is_file() {
        found.push(root.to_owned()); // Opera keeps its single profile here
    }
    found
}

/// What exists of `names` for one browser folder.
fn paths_for(
    names: &[&str],
    firefox: bool,
    root: &Path,
    cache: &Path,
    home: &Path,
) -> Vec<PathBuf> {
    let profiles = profiles(firefox, root);
    let mut found: Vec<PathBuf> = Vec::new();
    for name in names {
        let (place, rel) = name.split_once(':').unwrap_or(("r", name));
        let paths: Vec<PathBuf> = match place {
            "r" => vec![root.join(rel)],
            "cr" => vec![cache.join(rel)],
            "p" => profiles.iter().map(|p| p.join(rel)).collect(),
            // The profile's twin in the cache folder.
            _ => profiles
                .iter()
                .map(|p| {
                    cache
                        .join(p.strip_prefix(root).unwrap_or(Path::new("")))
                        .join(rel)
                })
                .collect(),
        };
        for path in paths {
            if !found.contains(&path) && inside(&path, home) {
                found.push(path);
            }
        }
    }
    found
}

/// One group per installed browser that has something to clean.
pub fn scan() -> Vec<CleanerGroup> {
    native::parallel(BROWSERS, 4, scan_browser)
        .into_iter()
        .flatten()
        .collect()
}

fn scan_browser(browser: &Browser) -> Option<CleanerGroup> {
    let home = real_home();
    let roots: Vec<(PathBuf, PathBuf)> = browser
        .places
        .iter()
        .map(|(root, cache)| (files::expand(root), files::expand(cache)))
        .filter(|(root, cache)| root.is_dir() || cache.is_dir())
        .collect();
    let mut items: Vec<CleanerItem> = KINDS
        .iter()
        .filter_map(|kind| {
            let names = if browser.firefox {
                kind.firefox
            } else {
                kind.chromium
            };
            let paths: Vec<PathBuf> = roots
                .iter()
                .flat_map(|(root, cache)| paths_for(names, browser.firefox, root, cache, &home))
                .collect();
            let size: i64 = paths.iter().map(|p| files::size(p)).sum();
            let shown: Vec<String> = paths.iter().map(|p| short(p, &home)).collect();
            (size > 0).then(|| CleanerItem {
                label: kind.label.to_owned(),
                detail: kind.detail.to_owned(),
                size,
                selected: kind.selected,
                path: shown.join("\n"),
                paths: paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
                procs: browser.procs.iter().map(|p| (*p).to_owned()).collect(),
                ..Default::default()
            })
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    let live = running(browser.procs);
    if live {
        // Nothing ticked: it would be skipped anyway.
        items.iter_mut().for_each(|i| i.selected = false);
    }
    let count: usize = roots
        .iter()
        .map(|(r, _)| profiles(browser.firefox, r).len())
        .sum();
    let mut kinds: Vec<&str> = roots
        .iter()
        .map(|(root, _)| match root.to_string_lossy() {
            r if r.contains("/snap/") => "Snap",
            r if r.contains("/.var/app/") => "Flatpak",
            _ => "deb",
        })
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    let name = browser.name;
    Some(CleanerGroup {
        title: format!("{name} deep clean"),
        description: format!(
            "{count} profile{} ({}). Each row says what it deletes and lists the exact \
             folders. Bookmarks, passwords and extensions are never touched.",
            if count == 1 { "" } else { "s" },
            kinds.join(", ")
        ),
        note: if live {
            format!("{name} is running: close it first, or it is skipped.")
        } else {
            String::new()
        },
        granular: true,
        action: "delete".to_owned(),
        items,
        enabled: true,
        ..Default::default()
    })
}

/// Delete one picked row for good. False when anything was left.
pub fn delete(label: &str, paths: &[String], procs: &[String]) -> bool {
    if running(procs) {
        say(&format!(
            "skipped {label}: the browser is running, close it and try again"
        ));
        return false;
    }
    let home = real_home();
    let mut ok = true;
    for path in paths {
        let path = files::expand(path);
        if path.symlink_metadata().is_err() {
            continue; // already gone
        }
        if !inside(&path, &home) {
            say(&format!(
                "refused {}: not inside your home folder",
                path.display()
            ));
            ok = false;
            continue;
        }
        let done = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match done {
            Ok(()) => say(&format!("deleted {}", short(&path, &home))),
            Err(e) => {
                let why = native::reason(&e);
                say(&format!("could not delete {}: {why}", short(&path, &home)));
                ok = false;
            }
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_profiles_and_only_real_paths_inside_home() {
        let base = std::env::temp_dir().join(format!("hs-browser-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (home, out) = (base.join("home"), base.join("outside"));
        let (root, cache) = (home.join("cfg"), home.join("cache"));
        for dir in [
            root.join("Default/GPUCache"),
            root.join("Other/GPUCache"),
            cache.join("Default/Cache"),
            out.clone(),
        ] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::os::unix::fs::symlink(&out, root.join("ShaderCache")).unwrap();
        let home = home.canonicalize().unwrap();
        let (root, cache) = (home.join("cfg"), home.join("cache"));
        let names = ["c:Cache", "p:GPUCache", "r:ShaderCache", "r:Missing"];
        assert_eq!(
            paths_for(&names, false, &root, &cache, &home),
            [cache.join("Default/Cache"), root.join("Default/GPUCache")]
        );
        assert!(!inside(&home, &home));
        assert!(!inside(&home.join("../outside"), &home));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sees_running_programs() {
        let own = files::read("/proc/self/comm").trim().to_owned();
        assert!(running(&[own]));
        assert!(!running(&["no-such-program-here"]));
    }
}

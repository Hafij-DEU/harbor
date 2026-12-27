//! The in-app updater: looks for a newer release once a day and installs it
//! when the user presses Update. Used by Reefora Settings and Reefora Tasks.
//!
//! The release list comes from the developer's server, which asks GitHub with
//! its own key, so the 60 checks per hour and network do not apply. When it
//! does not answer, GitHub is asked directly. The package always comes from the
//! repository's own release page and must match the SHA-256 in the list.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const SOURCES: [&str; 2] = [
    "https://app-counter.hafijbd.workers.dev/v1/github",
    "https://api.github.com",
];
const DAY: u64 = 24 * 3600;
const NOTES: usize = 8;

pub struct Source {
    /// "owner/repository".
    pub repo: &'static str,
    /// What comes before the version in a release tag.
    pub tag: &'static str,
    /// The running version; one with "nightly" in it is older than its release.
    pub version: String,
    /// Remembers the last check, the skipped version and whether checks are on.
    pub state: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
    pub page: String,
    /// Address and SHA-256 of the package.
    package: Option<(String, String)>,
}

impl Release {
    /// Whether `install` can be used: a Debian system, this copy came from a
    /// package, and the release has one with a checksum.
    pub fn installable(&self) -> bool {
        self.package.is_some()
            && std::path::Path::new("/usr/bin/apt-get").exists()
            && std::env::current_exe().is_ok_and(|p| p.starts_with("/usr") || p.starts_with("/opt"))
    }
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .take(3)
        .collect()
}

fn newer(latest: &str, current: &str) -> bool {
    let (latest, now) = (numbers(latest), numbers(current));
    latest > now || (latest == now && current.contains("nightly"))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The running version; REEFORA_UPDATE_FROM=0.1 shows the pop-up for a test.
fn running(source: &Source) -> String {
    std::env::var("REEFORA_UPDATE_FROM").unwrap_or_else(|_| source.version.clone())
}

/// The newest release of this app in GitHub's list, when it is newer.
fn pick(source: &Source, list: &Value) -> Option<Release> {
    let page = format!("https://github.com/{}/releases/", source.repo);
    let found = list
        .as_array()?
        .iter()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .filter_map(|r| Some((r["tag_name"].as_str()?.strip_prefix(source.tag)?, r)))
        .filter(|(v, _)| v.starts_with(|c: char| c.is_ascii_digit()))
        .max_by_key(|(v, _)| numbers(v))?;
    let (version, release) = found;
    if !newer(version, &running(source)) {
        return None;
    }
    let package = release["assets"].as_array().into_iter().flatten().find_map(|a| {
        let url = a["browser_download_url"].as_str()?;
        let sum = a["digest"].as_str()?.strip_prefix("sha256:")?;
        (a["name"].as_str()?.ends_with("_amd64.deb")
            && url.starts_with(&format!("{page}download/"))
            && sum.len() == 64)
            .then(|| (url.to_owned(), sum.to_lowercase()))
    });
    let notes = release["body"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- ").or(l.trim().strip_prefix("* ")))
        .map(|l| l.replace("**", "").replace('`', ""))
        .take(NOTES)
        .collect();
    Some(Release {
        version: version.to_owned(),
        notes,
        page: format!("{page}tag/{}{version}", source.tag),
        package,
    })
}

impl Source {
    fn read(&self) -> Value {
        fs::read_to_string(&self.state)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}))
    }

    fn remember(&self, key: &str, value: Value) {
        let mut state = self.read();
        state[key] = value;
        if let Some(dir) = self.state.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(&self.state, state.to_string());
    }

    pub fn enabled(&self) -> bool {
        self.read()["off"] != true
    }

    pub fn set_enabled(&self, on: bool) {
        self.remember("off", Value::Bool(!on));
    }

    /// Do not offer this version again.
    pub fn skip(&self, version: &str) {
        self.remember("skipped", Value::from(version));
    }

    /// The check at start: at most one answer a day, never a skipped version.
    pub fn daily(&self) -> Option<Release> {
        let state = self.read();
        let last = state["checked"].as_u64().unwrap_or(0);
        if state["off"] == true || (last <= now() && now() - last < DAY) {
            return None;
        }
        let found = self.check().ok()?;
        self.remember("checked", Value::from(now()));
        found.filter(|r| state["skipped"] != r.version.as_str())
    }

    /// Ask now. `Ok(None)`: this is the newest version.
    pub fn check(&self) -> Result<Option<Release>, String> {
        let mut error = String::new();
        for from in SOURCES {
            let url = format!("{from}/repos/{}/releases?per_page=30", self.repo);
            match agent(20)
                .get(&url)
                .header("User-Agent", "reefora-update")
                .call()
                .and_then(|mut r| r.body_mut().read_to_string())
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
            {
                Ok(list) if list.is_array() => return Ok(pick(self, &list)),
                Ok(_) => error = "Unexpected answer".to_owned(),
                Err(e) => error = e,
            }
        }
        Err(error)
    }
}

fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into()
}

/// Download, compare the checksum, then install (asks for the password).
pub fn install(release: &Release) -> Result<(), String> {
    let (url, sum) = release.package.as_ref().ok_or("This release has no package")?;
    let dir = tempfile::Builder::new()
        .prefix("reefora-update-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let path = dir.path().join("update.deb");
    let mut file = fs::File::create(&path).map_err(|e| e.to_string())?;
    let answer = agent(900)
        .get(url)
        .header("User-Agent", "reefora-update")
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let mut body = answer.into_body().into_reader();
    let (mut hash, mut part) = (Sha256::new(), vec![0; 64 * 1024]);
    loop {
        let n = body
            .read(&mut part)
            .map_err(|e| format!("Download failed: {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&part[..n]);
        file.write_all(&part[..n]).map_err(|e| e.to_string())?;
    }
    drop(file);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != *sum {
        return Err("The download does not match its checksum, so it was not installed".into());
    }
    let out = Command::new("pkexec")
        .args(["apt-get", "install", "-y"])
        .arg(&path)
        .output()
        .map_err(|e| format!("Could not ask for the password: {e}"))?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126 | 127) => Err("Cancelled".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr)
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("The installation failed")
            .to_owned()),
    }
}

/// Start `command` again in a moment, after this copy has closed.
pub fn restart(command: &str) {
    let _ = Command::new("setsid")
        .args(["sh", "-c", "sleep 1; exec \"$0\"", command])
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source(version: &str) -> Source {
        Source {
            repo: "a/b",
            tag: "x-v",
            version: version.into(),
            state: std::env::temp_dir().join(format!("reefora-update-test-{}", std::process::id())),
        }
    }

    fn list(url: &str) -> Value {
        json!([
            {"tag_name": "y-v9.0.0", "assets": []},
            {"tag_name": "x-v3.0.0", "prerelease": true, "assets": []},
            {"tag_name": "x-v1.9.0", "assets": []},
            {"tag_name": "x-v1.10.0", "body": "## New\n- **One** `thing`\ntext",
             "assets": [{"name": "x_1.10.0_amd64.deb", "browser_download_url": url,
                         "digest": format!("sha256:{}", "A".repeat(64))}]}
        ])
    }

    #[test]
    fn offers_the_newest_release_of_this_app_only() {
        let own = "https://github.com/a/b/releases/download/x-v1.10.0/x.deb";
        let r = pick(&source("1.9.0"), &list(own)).unwrap();
        assert_eq!((r.version.as_str(), r.notes), ("1.10.0", vec!["One thing".to_owned()]));
        assert_eq!(r.package, Some((own.to_owned(), "a".repeat(64))));
        assert_eq!(pick(&source("1.10.0"), &list(own)), None);
        assert_eq!(pick(&source("2.0.0 nightly 20270101"), &list(own)), None);
        assert!(pick(&source("1.10.0 nightly 20270101"), &list(own)).is_some());
    }

    #[test]
    fn never_takes_a_package_from_elsewhere() {
        for url in ["https://example.com/x.deb", "https://github.com/a/c/releases/download/x.deb"] {
            assert_eq!(pick(&source("1.0.0"), &list(url)).unwrap().package, None);
        }
    }

    /// `cargo test -- --ignored`: asks the real server.
    #[test]
    #[ignore]
    fn live() {
        let s = Source { repo: "Hafij-DEU/harbor", tag: "taskmgr-v", ..source("0.1.0") };
        let r = s.check().unwrap().unwrap();
        assert!(r.package.is_some(), "{r:?}");
    }
}

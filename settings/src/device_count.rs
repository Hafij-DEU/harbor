//! Counts this device once a day, so the developer knows how many devices use
//! Settings. It sends the app's name, its version, the system and a code: a
//! hash of the app, the month and the device's own machine number, the same
//! all month and another one next month. The machine number never leaves the
//! device. "Count this device" on the Privacy page turns it off. The rules
//! are the same as in src/harbor/device_count.py (Tasks).

use serde_json::{json, Value};

use crate::native::{self, files};

const SERVER: &str = "https://app-counter.hafijbd.workers.dev/v1/count";
const APP: &str = "reefora-settings";
/// A new device waits, so that it can be turned off before anything is sent.
const FIRST_WAIT: u64 = 24 * 3600;
pub const TITLE: &str = "Count this device";
pub const HINT: &str =
    "Once a day: the version, the system and a code that changes monthly. No name, no files";

fn file() -> std::path::PathBuf {
    crate::welcome::config_file("device-count.json")
}

fn load() -> Value {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub fn enabled() -> bool {
    load()["off"] != json!(true)
}

fn save(data: &Value) -> std::io::Result<()> {
    let path = file();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    files::write_atomic(&path, &data.to_string(), 0o600)
}

pub fn set_enabled(on: bool) {
    let mut data = load();
    data["off"] = json!(!on);
    let _ = save(&data);
}

/// What to do now: nothing, note the first day, or send for this day.
#[derive(Debug, PartialEq)]
enum Next {
    Nothing,
    Start,
    Send(String),
}

fn next(data: &Value, now: u64) -> Next {
    if data["off"] == json!(true) {
        return Next::Nothing;
    }
    let Some(since) = data["since"].as_f64() else {
        return Next::Start;
    };
    let age = now as f64 - since;
    let day = native::utc_day(now);
    if (0.0..FIRST_WAIT as f64).contains(&age) || data["day"] == json!(day) {
        Next::Nothing
    } else {
        Next::Send(day)
    }
}

fn code(day: &str, machine: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(format!("{APP}|{}|{machine}", &day[..7]));
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// The number the system itself gives this computer.
fn machine() -> Option<String> {
    ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .iter()
        .map(|p| files::read(p).trim().to_owned())
        .find(|n| n.len() == 32)
}

fn tick() {
    let now = native::seconds();
    let mut data = load();
    match next(&data, now) {
        Next::Nothing => {}
        Next::Start => {
            data["since"] = json!(now);
            let _ = save(&data);
        }
        Next::Send(day) => {
            let Some(machine) = machine() else { return };
            let body = json!({"app": APP, "version": env!("CARGO_PKG_VERSION"), "os": "linux",
                              "code": code(&day, &machine)});
            // Offline: the next look tries again.
            let sent = native::agent()
                .post(SERVER)
                .header("Content-Type", "application/json")
                .header("User-Agent", "device-count")
                .send(body.to_string())
                .is_ok_and(|r| r.status() == 204);
            if sent {
                let mut data = load(); // the setting may have changed meanwhile
                data["day"] = json!(day);
                let _ = save(&data);
            }
        }
    }
}

/// Looks a few seconds from now and then every hour, while the window is open.
pub fn start() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(10));
        loop {
            tick();
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_a_day_then_sends_once_a_day() {
        let start = 1_700_000_000;
        assert_eq!(next(&json!({}), start), Next::Start);
        let mut data = json!({ "since": start });
        assert_eq!(next(&data, start + 3600), Next::Nothing);
        let later = start + FIRST_WAIT;
        assert_eq!(next(&data, later), Next::Send("2023-11-15".to_owned()));
        data["day"] = json!("2023-11-15");
        assert_eq!(next(&data, later), Next::Nothing);
        assert_eq!(next(&json!({"off": true}), later), Next::Nothing);
    }

    #[test]
    fn code_is_the_same_as_in_python() {
        // device_count.code("reefora-settings", "2026-12-27", "0" * 32)
        assert_eq!(
            code("2026-12-27", &"0".repeat(32)),
            "c00fc78568e62a5725c1d0e7a2bafd33c67c3d4c71a61d72f81cba7ccad43d3e"
        );
    }
}

//! Counts this device once a day, so the developer knows how many devices use Settings. The rules are in
//! src/harbor/device_count.py, which Files and Tasks use too; "Count this device" on the Privacy page turns it off.

use serde_json::{json, Value};

const SCRIPT: &str = include_str!("../../src/harbor/device_count.py");
pub const TITLE: &str = "Count this device";
pub const HINT: &str = "Once a day: the version, the system and a code that changes monthly. No name, no files";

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

pub fn set_enabled(on: bool) {
    let mut data = load();
    data["off"] = json!(!on);
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, data.to_string());
}

/// Looks a few seconds from now and then every hour, while the window is open.
pub fn start() {
    let run = format!("{SCRIPT}\ntry:\n    tick('reefora-settings', sys.argv[1], sys.argv[2])\nexcept (OSError, ValueError):\n    pass\n");
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(10));
        loop {
            if enabled() {
                let _ = std::process::Command::new("python3")
                    .args(["-I", "-c", &run, env!("CARGO_PKG_VERSION")])
                    .arg(file())
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    });
}

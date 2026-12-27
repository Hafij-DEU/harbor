//! Fusion Desk shell extension: detection, install and its glass (blur) switch.

use std::process::Command;

use eframe::egui::Context;

use super::*;
use crate::app::App;

pub(crate) const FUSION_SCHEMA: &str = "org.gnome.shell.extensions.fusion-desk";

pub(crate) const FUSION_UUID: &str = "fusion-desk@hafij-deu.github.io";

pub(crate) const FUSION_REPO: &str = "Hafij-DEU/Fusion-desk-gnome-extension";

const COMPANION_BIN: &str = "fusion-desk-control";

/// Extension schemas are not in the system schema path: point gsettings at
/// the extension's own `schemas` folder.
/// Whether Fusion Desk's settings schema is installed.
pub fn fusion_installed() -> bool {
    !schema_args(FUSION_SCHEMA).is_empty()
}

/// Fusion Desk's glass and whether it has the Lumina keys (v49+), or
/// `None` when it is not installed.
pub fn fusion_glass() -> Option<(crate::theme::Glass, bool)> {
    if !fusion_installed() {
        return None;
    }
    let values = gsettings_dump(FUSION_SCHEMA);
    if values.is_empty() {
        return None;
    }
    let mut glass = crate::theme::Glass::default();
    for (key, value) in &values {
        if key.starts_with("glass-") && !glass.set(key, &plain(value)) {
            eprintln!("reefora-settings: Fusion Desk {key}={value} not understood");
        }
    }
    Some((glass, values.iter().any(|(k, _)| k == "glass-lumina")))
}

/// Whether Fusion Desk is running and blurs the desktop behind Harbor
/// windows. Without it a see-through window shows sharp windows behind it,
/// so Settings stays solid. `REEFORA_SETTINGS_BLUR=0|1` overrides.
pub fn fusion_blurs_windows() -> bool {
    if let Ok(v) = std::env::var("REEFORA_SETTINGS_BLUR") {
        return v != "0";
    }
    let on = gsettings_dump(FUSION_SCHEMA)
        .iter()
        .any(|(k, v)| k == "harbor-glass-blur" && v == "true");
    if !on {
        return false;
    }
    let get = |key: &str| {
        Command::new("gsettings")
            .args(["get", "org.gnome.shell", key])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    get("enabled-extensions").contains(FUSION_UUID)
        && !get("disabled-extensions").contains(FUSION_UUID)
        && get("disable-user-extensions").trim() != "true"
}

/// Write every glass setting to Fusion Desk: one `dconf load`, so the shell
/// restyles once; without the dconf tool, one `gsettings set` per key.
pub fn set_fusion_glass(glass: &crate::theme::Glass) -> bool {
    use crate::theme::Glass;
    let extra = schema_args(FUSION_SCHEMA);
    if extra.is_empty() {
        return false;
    }
    let keys = || {
        Glass::KEYS
            .iter()
            .chain(Glass::LUMINA_KEYS.iter())
            .chain(Glass::DESKTOP_KEYS.iter())
    };
    let batch: String = std::iter::once("[/]\n".to_owned())
        .chain(keys().map(|k| format!("{k}={}\n", glass.get(k))))
        .collect();
    if dconf_load("/org/gnome/shell/extensions/fusion-desk/", &batch) {
        return true;
    }
    let set = |key: &str| {
        let ok = Command::new("gsettings")
            .args(&extra)
            .args(["set", FUSION_SCHEMA, key, &glass.get(key)])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("reefora-settings: gsettings set {key} failed");
        }
        ok
    };
    let ok = Glass::KEYS.iter().all(|key| set(key));
    // Fusion Desk before v49 has no Lumina settings and before v70 no Blush
    // switch: those may fail
    for key in Glass::LUMINA_KEYS.iter().chain(Glass::DESKTOP_KEYS.iter()) {
        set(key);
    }
    ok
}

/// `dconf load <dir>` with `keyfile` on stdin; false when dconf is missing
/// or fails (the caller falls back to gsettings).
fn dconf_load(dir: &str, keyfile: &str) -> bool {
    use std::io::Write;
    let Ok(mut child) = Command::new("dconf")
        .args(["load", dir])
        .stdin(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    else {
        return false;
    };
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut s| s.write_all(keyfile.as_bytes()).is_ok());
    match child.wait_with_output() {
        Ok(out) if wrote && out.status.success() => true,
        Ok(out) => {
            eprintln!(
                "reefora-settings: dconf load failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
            false
        }
        Err(_) => false,
    }
}

/// Whether Fusion Desk Companion (`fusion-desk-control`) is installed.
pub fn companion_installed() -> bool {
    if std::path::Path::new("/usr/bin/fusion-desk-control").is_file() {
        return true;
    }
    Command::new("which")
        .arg(COMPANION_BIN)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Launch Fusion Desk Companion.
pub fn open_companion() -> Result<(), String> {
    Command::new(COMPANION_BIN)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open Fusion Desk Companion: {e}"))
}

/// Download the latest Fusion Desk Companion `.deb` from GitHub and install it
/// via `pkexec apt-get install -y` (prompting for the administrator password).
pub fn start_install_companion(app: &mut App, ctx: &Context) {
    if app.desk.companion_installing {
        return;
    }
    app.desk.companion_installing = true;
    spawn(app, ctx, || Done::CompanionInstalled(install_companion()));
}

fn install_companion() -> Result<String, String> {
    let api = format!("https://api.github.com/repos/{FUSION_REPO}/releases/latest");
    let json_text = run(
        "curl",
        &[
            "-fsSL",
            "--max-time",
            "30",
            "-H",
            "Accept: application/vnd.github+json",
            &api,
        ],
    )
    .map_err(|e| format!("Could not check GitHub releases: {e}"))?;
    let v: serde_json::Value =
        serde_json::from_str(&json_text).map_err(|e| format!("Invalid release data: {e}"))?;
    let deb_url = v["assets"]
        .as_array()
        .and_then(|arr| {
            arr.iter().find_map(|a| {
                let name = a["name"].as_str()?;
                if name.starts_with("fusion-desk-companion") && name.ends_with(".deb") {
                    a["browser_download_url"].as_str().map(str::to_owned)
                } else {
                    None
                }
            })
        })
        .ok_or_else(|| "No Fusion Desk Companion .deb found in the latest release".to_owned())?;

    let dir = std::env::temp_dir().join(format!("harbor-fdc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let deb = dir.join("fusion-desk-companion.deb");
    let deb_path = deb.to_string_lossy().into_owned();
    if let Err(e) = run(
        "curl",
        &["-fsSL", "--max-time", "300", "-o", &deb_path, &deb_url],
    ) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("Download failed: {e}"));
    }

    let status = Command::new("pkexec")
        .args(["apt-get", "install", "-y", &deb_path])
        .output();
    let _ = std::fs::remove_dir_all(&dir);
    match status {
        Ok(o) if o.status.success() => {
            let _ = open_companion();
            Ok("Fusion Desk Companion installed".to_owned())
        }
        Ok(o) if matches!(o.status.code(), Some(126) | Some(127)) => {
            Err("Installation cancelled".to_owned())
        }
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr)
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("Install failed")
                .to_owned();
            Err(format!("Install failed: {err}"))
        }
        Err(e) => Err(format!("Could not run pkexec: {e}")),
    }
}

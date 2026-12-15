//! Shared Face Unlock backend wrapper (talks to `harbor-face` via `pkexec` for root actions).

use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct FaceStatus {
    #[serde(default)]
    pub enrolled: bool,
    #[serde(default)]
    pub samples: usize,
    #[serde(default)]
    pub pam_login: bool,
    #[serde(default)]
    pub pam_sudo: bool,
    #[serde(default)]
    pub camera: bool,
    #[serde(default)]
    pub deps_ready: bool,
}

pub fn face_helper_path() -> Option<&'static str> {
    for p in [
        "/usr/local/lib/win11-settings/harbor-face",
        "/usr/local/bin/harbor-face",
        "/usr/lib/fusion-desk-companion/harbor-face",
    ] {
        if Path::new(p).exists() {
            return Some(p);
        }
    }
    None
}

pub fn face_status(user: &str) -> FaceStatus {
    let Some(bin) = face_helper_path() else {
        return FaceStatus::default();
    };
    let Ok(out) = Command::new(bin).args(["status", user]).output() else {
        return FaceStatus::default();
    };
    if !out.status.success() {
        return FaceStatus::default();
    }
    serde_json::from_slice(&out.stdout).unwrap_or_default()
}

pub fn face_pkexec(args: &[String]) -> Result<String, String> {
    let Some(bin) = face_helper_path() else {
        return Err("harbor-face helper is not installed.".to_owned());
    };
    let mut cmd = Command::new("pkexec");
    cmd.arg(bin);
    for a in args {
        cmd.arg(a);
    }
    let out = cmd.output().map_err(|e| format!("Could not run pkexec: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if out.status.success() {
        Ok(if stdout.is_empty() { "Done.".to_owned() } else { stdout })
    } else {
        Err(if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            "Authentication cancelled or failed.".to_owned()
        })
    }
}

/// Make the login keyring open without a password (so it unlocks after Face
/// Unlock). The password goes to the helper on stdin once; nothing is stored.
pub fn keyring_blank(password: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;
    let bin = "/usr/local/lib/win11-settings/harbor-keyring-blank";
    if !Path::new(bin).exists() {
        return Err("The keyring helper is not installed.".to_owned());
    }
    let mut child = Command::new(bin)
        .arg("blank")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start the keyring helper: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(password.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("Keyring helper failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(if err.is_empty() {
            "Could not change the keyring.".to_owned()
        } else {
            err
        })
    }
}

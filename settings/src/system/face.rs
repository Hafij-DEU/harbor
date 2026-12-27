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
        "/usr/local/lib/reefora-settings/harbor-face",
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
    let out = cmd
        .output()
        .map_err(|e| format!("Could not run pkexec: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if out.status.success() {
        Ok(if stdout.is_empty() {
            "Done.".to_owned()
        } else {
            stdout
        })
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
/// Unlock). The password goes only to the keyring service, over D-Bus;
/// nothing is stored.
pub fn keyring_blank(password: &str) -> Result<(), String> {
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
    const NAME: &str = "org.freedesktop.secrets";
    const PATH: &str = "/org/freedesktop/secrets";
    if password.is_empty() {
        return Err("Enter your current login password.".to_owned());
    }
    let change = || -> zbus::Result<()> {
        let bus = zbus::blocking::connection::Builder::session()?
            .method_timeout(std::time::Duration::from_secs(30))
            .build()?;
        let reply = bus.call_method(
            Some(NAME),
            PATH,
            Some("org.freedesktop.Secret.Service"),
            "OpenSession",
            &("plain", Value::from("")),
        )?;
        let (_, session): (OwnedValue, OwnedObjectPath) = reply.body().deserialize()?;
        let login = ObjectPath::try_from("/org/freedesktop/secrets/collection/login")?;
        let none: &[u8] = &[];
        let secret = |value| (&session, none, value, "text/plain");
        bus.call_method(
            Some(NAME),
            PATH,
            Some("org.gnome.keyring.InternalUnsupportedGuiltRiddenInterface"),
            "ChangeWithMasterPassword",
            &(login, secret(password.as_bytes()), secret(none)),
        )?;
        Ok(())
    };
    change().map_err(|e| {
        let text = match &e {
            zbus::Error::MethodError(_, Some(text), _) => text.clone(),
            e => e.to_string(),
        };
        format!("Could not change the keyring: {text}")
    })
}

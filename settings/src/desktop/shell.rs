//! GNOME Shell's extension service (D-Bus) and extensions.gnome.org.

use std::collections::HashMap;
use std::time::Duration;

use zbus::zvariant::{DynamicType, OwnedValue, Type, Value};

use super::extensions::Extension;
use super::Found;
use crate::native;

const NAME: &str = "org.gnome.Shell.Extensions";

fn call<B, R>(method: &str, body: &B, seconds: u64) -> Result<R, String>
where
    B: serde::Serialize + DynamicType,
    R: serde::de::DeserializeOwned + Type,
{
    zbus::blocking::connection::Builder::session()
        .map(|b| b.method_timeout(Duration::from_secs(seconds)))
        .and_then(|b| b.build())
        .and_then(|bus| {
            let path = "/org/gnome/Shell/Extensions";
            let reply = bus.call_method(Some(NAME), path, Some(NAME), method, body)?;
            reply.body().deserialize()
        })
        .map_err(|e| match e {
            zbus::Error::MethodError(name, text, _) => text.unwrap_or_else(|| name.to_string()),
            e => e.to_string(),
        })
}

/// Are the user's extensions on at all, and every extension.
pub fn list() -> Result<(bool, Vec<Extension>), String> {
    let all: HashMap<String, HashMap<String, OwnedValue>> = call("ListExtensions", &(), 5)?;
    let setting = |key: &str| native::run(&["gsettings", "get", "org.gnome.shell", key], 10).out;
    let on = quoted(&setting("enabled-extensions"));
    let list = all
        .into_iter()
        .map(|(uuid, d)| {
            let text = |key: &str| d.get(key).map(|v| plain(v)).unwrap_or_default();
            let number =
                |key: &str, other: i64| text(key).parse::<f64>().map_or(other, |n| n as i64);
            let version = match text("version-name") {
                v if v.is_empty() => text("version"),
                v => v,
            };
            let disk = disk_version(&text("path"));
            Extension {
                name: match text("name") {
                    n if n.is_empty() => uuid.clone(),
                    n => n,
                },
                description: text("description").lines().next().unwrap_or("").to_owned(),
                enabled: on.contains(&uuid),
                state: number("state", 0),
                user: number("type", 2) == 2,
                has_prefs: text("hasPrefs") == "true",
                pending: if disk == version { String::new() } else { disk },
                version,
                uuid,
            }
        })
        .collect();
    Ok((setting("disable-user-extensions").trim() != "true", list))
}

/// A D-Bus value as text; a whole number without ".0".
fn plain(value: &Value) -> String {
    match value {
        Value::Str(s) => s.to_string(),
        Value::F64(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::I32(n) => n.to_string(),
        Value::U32(n) => n.to_string(),
        Value::I64(n) => n.to_string(),
        Value::U64(n) => n.to_string(),
        Value::Value(v) => plain(v),
        _ => String::new(),
    }
}

/// The version in an extension's folder ("" when it cannot be read).
fn disk_version(folder: &str) -> String {
    let text = native::files::read(format!("{folder}/metadata.json"));
    let data: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    match data.get("version-name").or(data.get("version")) {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Number(n)) => n.as_f64().map_or(String::new(), |n| n.to_string()),
        _ => String::new(),
    }
}

/// The strings in a GVariant list such as `['a@b', 'c@d']`.
fn quoted(text: &str) -> Vec<String> {
    text.split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

/// Ask GNOME Shell to install an extension; it shows its own question.
/// Answers "successful" or "cancelled".
pub fn install(uuid: &str) -> Result<String, String> {
    call("InstallRemoteExtension", &(uuid,), 600)
}

/// Search extensions.gnome.org for this GNOME version.
pub fn search(text: &str, shell: &str) -> Result<Vec<Found>, String> {
    let body = native::http_get(&format!(
        "https://extensions.gnome.org/extension-query/?search={}&shell_version={}&n_per_page=20",
        native::url_encode(text),
        native::url_encode(shell)
    ))?;
    let data: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let text = |e: &serde_json::Value, key: &str| e[key].as_str().unwrap_or("").to_owned();
    Ok(data["extensions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| Found {
            uuid: text(e, "uuid"),
            name: text(e, "name"),
            description: text(e, "description")
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(160)
                .collect(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values() {
        assert_eq!(quoted("['a@b', 'c@d']"), ["a@b", "c@d"]);
        assert!(quoted("@as []").is_empty());
        assert_eq!(plain(&Value::F64(71.0)), "71");
        assert_eq!(plain(&Value::F64(1.5)), "1.5");
    }
}

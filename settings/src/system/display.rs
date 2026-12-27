//! Monitors (Mutter D-Bus / xrandr), scale, brightness and night light.

use std::fs;
use std::process::Command;

use super::*;

/// Mutter's DisplayConfig D-Bus API, which is what GNOME Settings itself uses.
/// On Wayland `xrandr` cannot change anything, so this is the only way to make
/// resolution, refresh rate and scale actually apply.
mod mutter {
    use std::collections::HashMap;
    use zbus::zvariant::{OwnedValue, Value};

    pub type Props = HashMap<String, OwnedValue>;
    /// connector, vendor, product, serial
    pub type Spec = (String, String, String, String);
    /// id, width, height, rate, preferred scale, scales, properties
    pub type Mode = (String, i32, i32, f64, f64, Vec<f64>, Props);
    pub type Monitor = (Spec, Vec<Mode>, Props);
    /// x, y, scale, transform, primary, monitors, properties
    pub type Logical = (i32, i32, f64, u32, bool, Vec<Spec>, Props);
    pub type State = (u32, Vec<Monitor>, Vec<Logical>, Props);

    type NewMonitor<'a> = (&'a str, &'a str, HashMap<&'a str, Value<'a>>);
    type NewLogical<'a> = (i32, i32, f64, u32, bool, Vec<NewMonitor<'a>>);

    /// How `ApplyMonitorsConfig` applies a layout.
    #[derive(Clone, Copy)]
    pub enum Method {
        /// Only check it.
        #[cfg_attr(not(test), allow(dead_code))]
        Verify = 0,
        /// Use it and keep it for the next login.
        Keep = 2,
    }

    fn call<B, R>(method: &str, body: &B) -> Result<R, String>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        const NAME: &str = "org.gnome.Mutter.DisplayConfig";
        zbus::blocking::Connection::session()
            .and_then(|bus| {
                let path = "/org/gnome/Mutter/DisplayConfig";
                let reply = bus.call_method(Some(NAME), path, Some(NAME), method, body)?;
                reply.body().deserialize()
            })
            .map_err(|e| e.to_string())
    }

    pub fn state() -> Result<State, String> {
        call("GetCurrentState", &())
    }

    pub fn is_current(mode: &Mode) -> bool {
        mode.6
            .get("is-current")
            .is_some_and(|v| matches!(**v, Value::Bool(true)))
    }

    /// Two scales that are the same to three decimals (the page shows them so).
    fn same_scale(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.002
    }

    pub fn apply(
        state: &State,
        connector: &str,
        mode_id: &str,
        scale: f64,
        method: Method,
    ) -> Result<(), String> {
        let (serial, monitors, logical, props) = state;
        let mode = monitors
            .iter()
            .filter(|m| m.0 .0 == connector)
            .flat_map(|m| &m.1)
            .find(|m| m.0 == mode_id)
            .ok_or("unknown mode")?;
        // Mutter wants its own exact value back.
        let scale = match mode.5.iter().find(|s| same_scale(**s, scale)) {
            Some(exact) => *exact,
            None if mode.5.is_empty() => scale,
            None => return Err("unsupported scale".to_owned()),
        };
        let current = |name: &str| {
            monitors
                .iter()
                .filter(|m| m.0 .0 == name)
                .flat_map(|m| &m.1)
                .find(|m| is_current(m))
                .map_or("", |m| m.0.as_str())
        };
        let layout: Vec<NewLogical> = logical
            .iter()
            .map(|(x, y, old, transform, primary, specs, _)| {
                let changed = specs.iter().any(|s| s.0 == connector);
                let monitors = specs
                    .iter()
                    .map(|s| {
                        let id = if s.0 == connector {
                            mode_id
                        } else {
                            current(&s.0)
                        };
                        (s.0.as_str(), id, HashMap::new())
                    })
                    .collect();
                let scale = if changed { scale } else { *old };
                (*x, *y, scale, *transform, *primary, monitors)
            })
            .collect();
        let mut options: HashMap<&str, Value> = HashMap::new();
        if let Some(v) = props.get("layout-mode") {
            if let Value::U32(mode) = **v {
                options.insert("layout-mode", Value::U32(mode));
            }
        }
        call(
            "ApplyMonitorsConfig",
            &(*serial, method as u32, layout, options),
        )
    }

    #[cfg(test)]
    mod tests {
        /// Needs a running GNOME session: checks the current layout, changes nothing.
        #[test]
        #[ignore]
        fn mutter_accepts_the_current_layout() {
            let state = super::state().unwrap();
            let logical = &state.2[0];
            let connector = &logical.5[0].0;
            let monitor = state.1.iter().find(|m| &m.0 .0 == connector).unwrap();
            let mode = monitor.1.iter().find(|m| super::is_current(m)).unwrap();
            let verify = super::Method::Verify;
            super::apply(&state, connector, &mode.0, logical.2, verify).unwrap();
            assert!(super::apply(&state, connector, "no-such-mode", 1.0, verify).is_err());
            assert!(super::apply(&state, connector, &mode.0, 9.0, verify).is_err());
        }
    }
}

/// The mode `~/.config/monitors.xml` has for a monitor: the fallback for
/// compositors that do not say which one is in use.
fn saved_mode(connector: &str) -> Option<(i32, i32, f64)> {
    let text = crate::native::files::read(crate::native::files::expand("~/.config/monitors.xml"));
    let wanted = format!("<connector>{connector}</connector>");
    let block = text
        .split("<monitor>")
        .skip(1)
        .find(|b| b.contains(&wanted))?;
    let tag = |name: &str| -> Option<f64> {
        let (_, rest) = block.split_once(&format!("<{name}>"))?;
        rest.split_once("</")?.0.trim().parse().ok()
    };
    Some((tag("width")? as i32, tag("height")? as i32, tag("rate")?))
}

/// Read the compositor's real mode list; falls back to parsing `xrandr` when
/// the DisplayConfig service is unavailable (X11 without Mutter).
pub(crate) fn display_monitors() -> Vec<DisplayMonitor> {
    let round = |v: f64| ((v * 1000.0).round() / 1000.0) as f32;
    let Ok((_, monitors, logical, _)) = mutter::state() else {
        return display_monitors_xrandr();
    };
    let found: Vec<DisplayMonitor> = monitors
        .iter()
        .filter(|(_, modes, _)| !modes.is_empty())
        .map(|(spec, modes, _)| {
            let connector = &spec.0;
            let current = modes.iter().find(|m| mutter::is_current(m)).or_else(|| {
                let (w, h, rate) = saved_mode(connector)?;
                modes
                    .iter()
                    .find(|m| (m.1, m.2) == (w, h) && (m.3 - rate).abs() < 0.1)
            });
            let mut list: Vec<DisplayMode> = modes
                .iter()
                .map(|m| DisplayMode {
                    id: m.0.clone(),
                    width: m.1.max(0) as u32,
                    height: m.2.max(0) as u32,
                    rate: round(m.3),
                    scales: m.5.iter().map(|s| round(*s)).collect(),
                    current: current.is_some_and(|c| c.0 == m.0),
                })
                .collect();
            // Largest and fastest first.
            list.sort_by(|a, b| {
                (b.width * b.height)
                    .cmp(&(a.width * a.height))
                    .then(b.rate.total_cmp(&a.rate))
            });
            DisplayMonitor {
                connector: connector.clone(),
                scale: logical
                    .iter()
                    .find(|l| l.5.iter().any(|s| &s.0 == connector))
                    .map_or(1.0, |l| l.2 as f32),
                modes: list,
            }
        })
        .collect();
    if found.is_empty() {
        display_monitors_xrandr()
    } else {
        found
    }
}

pub(crate) fn display_monitors_xrandr() -> Vec<DisplayMonitor> {
    let out = sh("xrandr --current 2>/dev/null");
    let mut monitors: Vec<DisplayMonitor> = Vec::new();
    for line in out.lines() {
        let indented = line.starts_with(' ') || line.starts_with('\t');
        let fields: Vec<&str> = line.split_whitespace().collect();
        if !indented {
            if fields.len() < 2 || !fields[1].starts_with("connected") {
                continue;
            }
            monitors.push(DisplayMonitor {
                connector: fields[0].to_owned(),
                scale: 1.0,
                modes: Vec::new(),
            });
            continue;
        }
        let Some(monitor) = monitors.last_mut() else {
            continue;
        };
        let Some(mode) = fields.first() else { continue };
        let (Some(w), Some(h)) = (
            mode.split('x').next().and_then(|v| v.parse::<u32>().ok()),
            mode.split('x').nth(1).and_then(|v| v.parse::<u32>().ok()),
        ) else {
            continue;
        };
        for token in &fields[1..] {
            let current = token.contains('*');
            let hz = token.trim_end_matches(['*', '+']);
            let Ok(rate) = hz.parse::<f32>() else {
                continue;
            };
            monitor.modes.push(DisplayMode {
                id: (*mode).to_owned(),
                width: w,
                height: h,
                rate,
                scales: vec![1.0],
                current,
            });
        }
    }
    monitors
}

/// Current resolution and refresh rate, taken from whichever display model
/// reports the active mode.
pub(crate) fn display_mode(monitors: &[DisplayMonitor]) -> (String, String) {
    for monitor in monitors {
        if let Some(mode) = monitor.modes.iter().find(|m| m.current) {
            return (
                format!("{} × {}", mode.width, mode.height),
                format!("{:.0} Hz", mode.rate),
            );
        }
    }
    ("Unknown".to_owned(), "—".to_owned())
}

/// Apply a mode (and optionally a fractional scale) through the compositor.
pub fn set_display_mode(connector: &str, mode_id: &str, scale: f32) -> Result<(), String> {
    let state = mutter::state()
        .map_err(|_| "display settings need a running GNOME desktop session".to_owned())?;
    mutter::apply(
        &state,
        connector,
        mode_id,
        scale.into(),
        mutter::Method::Keep,
    )
}

pub(crate) fn text_scale() -> String {
    let raw = gsettings_text("org.gnome.desktop.interface", "text-scaling-factor");
    let factor = raw.parse::<f32>().unwrap_or(1.0);
    format!("{:.0}%", factor * 100.0)
}

pub(crate) fn brightness() -> Option<u8> {
    let entries = fs::read_dir("/sys/class/backlight").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let cur = fs::read_to_string(dir.join("brightness"))
            .ok()?
            .trim()
            .parse::<f32>()
            .ok()?;
        let max = fs::read_to_string(dir.join("max_brightness"))
            .ok()?
            .trim()
            .parse::<f32>()
            .ok()?;
        if max > 0.0 {
            return Some((cur / max * 100.0).round() as u8);
        }
    }
    None
}

pub fn set_night_light(on: bool) -> bool {
    gs_set_bool(
        "org.gnome.settings-daemon.plugins.color",
        "night-light-enabled",
        on,
    )
}

/// Change the panel backlight through systemd-logind, which grants the active
/// session write access without root (the same path GNOME Settings uses).
pub(crate) fn logind_brightness(device: &str, value: u32) -> bool {
    let call = if command_exists("busctl") {
        sh(&format!(
            "busctl call org.freedesktop.login1 /org/freedesktop/login1/session/auto \
             org.freedesktop.login1.Session SetBrightness ssu backlight {} {} 2>/dev/null",
            shell_quote(device),
            value
        ))
    } else {
        sh(&format!(
            "gdbus call --system --dest org.freedesktop.login1 \
             --object-path /org/freedesktop/login1/session/auto \
             --method org.freedesktop.login1.Session.SetBrightness backlight {} {} 2>/dev/null",
            shell_quote(device),
            value
        ))
    };
    let _ = call;
    read_trim(&format!("/sys/class/backlight/{device}/brightness")) == value.to_string()
}

pub fn set_brightness(pct: u8) -> Result<(), String> {
    // logind first: it needs no password prompt and works for the active session.
    if let Ok(entries) = fs::read_dir("/sys/class/backlight") {
        for entry in entries.flatten() {
            let device = entry.file_name().to_string_lossy().into_owned();
            let Ok(max) = fs::read_to_string(entry.path().join("max_brightness")) else {
                continue;
            };
            let Ok(max) = max.trim().parse::<f32>() else {
                continue;
            };
            let value = ((max * pct as f32 / 100.0).round() as u32).max(1);
            if logind_brightness(&device, value) {
                return Ok(());
            }
        }
    }
    // Prefer brightnessctl (works for users in the video group, no password prompt).
    if command_exists("brightnessctl") {
        let out = Command::new("brightnessctl")
            .args(["set", &format!("{}%", pct)])
            .output()
            .map_err(|e| e.to_string())?;
        return if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
        };
    }
    // Fall back to writing sysfs directly; this only works when the node is writable.
    if let Ok(entries) = fs::read_dir("/sys/class/backlight") {
        for entry in entries.flatten() {
            let dir = entry.path();
            if let (Ok(max), Ok(_cur)) = (
                fs::read_to_string(dir.join("max_brightness")),
                fs::read_to_string(dir.join("brightness")),
            ) {
                if let Ok(max) = max.trim().parse::<f32>() {
                    let value = (max * pct as f32 / 100.0).round() as u32;
                    if fs::write(dir.join("brightness"), value.to_string()).is_ok() {
                        return Ok(());
                    }
                }
            }
        }
    }
    Err("Backlight is not writable. Install brightnessctl and join the video group.".to_owned())
}

pub const NIGHT_LIGHT_DEFAULT_FROM: f32 = 20.0;

pub const NIGHT_LIGHT_DEFAULT_TO: f32 = 6.0;

/// A 00:00-24:00 window is how "no schedule" is represented in GSettings.
pub fn night_light_all_day(from: f32, to: f32) -> bool {
    from <= 0.01 && to >= 23.99
}

/// Turn the time window on or off. Off means the master switch applies at
/// once, which is what Windows does; GNOME otherwise keeps a manual window.
pub fn set_night_light_scheduled(on: bool, auto: bool, from: f32, to: f32) -> bool {
    if !on {
        return set_night_light_schedule(false, 0.0, 24.0);
    }
    if night_light_all_day(from, to) {
        return set_night_light_schedule(auto, NIGHT_LIGHT_DEFAULT_FROM, NIGHT_LIGHT_DEFAULT_TO);
    }
    set_night_light_schedule(auto, from, to)
}

pub fn set_night_light_schedule(auto: bool, from: f32, to: f32) -> bool {
    gs_set_bool(
        "org.gnome.settings-daemon.plugins.color",
        "night-light-schedule-automatic",
        auto,
    ) && set_double(
        "org.gnome.settings-daemon.plugins.color",
        "night-light-schedule-from",
        from,
    ) && set_double(
        "org.gnome.settings-daemon.plugins.color",
        "night-light-schedule-to",
        to,
    )
}

pub fn set_night_light_temp(temp: u32) -> bool {
    gsettings_set_uint(
        "org.gnome.settings-daemon.plugins.color",
        "night-light-temperature",
        temp,
    )
}

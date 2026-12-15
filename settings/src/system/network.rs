//! Wi-Fi and wired (nmcli), Bluetooth (bluetoothctl), proxy and host name.

use std::process::Command;

use super::*;

/// Delete the active Wi-Fi connection profile (NetworkManager; no root needed).
pub fn forget_active_wifi() -> Result<String, String> {
    let out = sh("nmcli -t -f UUID,TYPE connection show --active 2>/dev/null");
    let mut uuid = None;
    for line in out.lines() {
        let mut fields = line.splitn(2, ':');
        let id = fields.next().unwrap_or("");
        let kind = fields.next().unwrap_or("");
        if kind.contains("wireless") || kind.contains("wifi") {
            uuid = Some(id.to_owned());
            break;
        }
    }
    let Some(uuid) = uuid else {
        return Err("No active Wi-Fi connection was found.".to_owned());
    };
    let result = Command::new("nmcli")
        .args(["connection", "delete", "uuid", &uuid])
        .output()
        .map_err(|e| format!("Could not run nmcli: {e}"))?;
    if result.status.success() {
        Ok("Wi-Fi network forgotten.".to_owned())
    } else {
        let err = String::from_utf8_lossy(&result.stderr).trim().to_owned();
        Err(if err.is_empty() {
            "Could not forget the network.".to_owned()
        } else {
            err
        })
    }
}

pub(crate) fn bluetooth_devices() -> Vec<BluetoothDevice> {
    let out = sh("bluetoothctl devices 2>/dev/null");
    let mut devices = Vec::new();
    for line in out.lines() {
        let mut parts = line.splitn(3, ' ');
        if parts.next() != Some("Device") {
            continue;
        }
        let mac = parts.next().unwrap_or("").to_owned();
        let name = parts.next().unwrap_or("").to_owned();
        if mac.is_empty() {
            continue;
        }
        let info = sh(&format!("bluetoothctl info {} 2>/dev/null", mac));
        let paired = info.lines().any(|l| l.trim() == "Paired: yes");
        let connected = info.lines().any(|l| l.trim() == "Connected: yes");
        devices.push(BluetoothDevice {
            mac,
            name,
            paired,
            connected,
        });
        if devices.len() >= 10 {
            break;
        }
    }
    devices
}

pub(crate) fn wifi_networks(rescan: bool) -> Vec<WifiNetwork> {
    let out = sh(&format!(
        "nmcli -t --escape no -f SSID,SECURITY,SIGNAL,IN-USE device wifi list --rescan {} 2>/dev/null",
        if rescan { "yes" } else { "no" }
    ));
    let mut networks = Vec::new();
    for line in out.lines() {
        let fields = nmcli_split(line);
        if fields.len() < 4 || fields[0].trim().is_empty() {
            continue;
        }
        let ssid = fields[0].trim().to_owned();
        if networks
            .iter()
            .any(|network: &WifiNetwork| network.ssid == ssid)
        {
            continue;
        }
        networks.push(WifiNetwork {
            ssid,
            security: fields[1].trim().to_owned(),
            signal: fields[2].trim().parse().unwrap_or(0),
            active: fields[3].trim() == "*",
        });
        if networks.len() >= 16 {
            break;
        }
    }
    networks
}

/// Split an nmcli `-t` line on unescaped colons (\: is an escaped colon).
pub(crate) fn nmcli_split(line: &str) -> Vec<String> {
    pub(crate) const PLACEHOLDER: char = '\u{1}';
    line.replace("\\:", &PLACEHOLDER.to_string())
        .split(':')
        .map(|field| field.replace(PLACEHOLDER, ":"))
        .collect()
}

pub(crate) fn net_devices() -> Vec<NetDevice> {
    let out = sh("nmcli -t -f DEVICE,TYPE,STATE,CONNECTION device status 2>/dev/null");
    let mut result = Vec::new();
    for line in out.lines() {
        let fields = nmcli_split(line);
        if fields.len() < 4 {
            continue;
        }
        let name = fields[0].to_owned();
        if name == "lo" {
            continue;
        }
        let address = sh(&format!(
            "nmcli -t -f IP4.ADDRESS device show {} 2>/dev/null | head -1 | cut -d: -f2 | cut -d/ -f1",
            shell_quote(&name)
        ));
        result.push(NetDevice {
            name,
            kind: fields[1].to_owned(),
            state: fields[2].to_owned(),
            connection: fields[3].to_owned(),
            address,
        });
        if result.len() >= 6 {
            break;
        }
    }
    result
}

pub fn set_bluetooth(on: bool) -> Result<(), String> {
    let out = Command::new("bluetoothctl")
        .args(["power", if on { "on" } else { "off" }])
        .output()
        .map_err(|e| format!("Could not run bluetoothctl: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

pub fn connect_bluetooth(mac: &str, connect: bool) -> Result<(), String> {
    let out = Command::new("bluetoothctl")
        .args([if connect { "connect" } else { "disconnect" }, mac])
        .output()
        .map_err(|e| format!("Could not run bluetoothctl: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let out = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        Err(if err.is_empty() { out } else { err })
    }
}

pub fn pair_bluetooth(mac: &str) -> Result<(), String> {
    let out = Command::new("bluetoothctl")
        .args(["--timeout", "25", "pair", mac])
        .output()
        .map_err(|e| format!("Could not run bluetoothctl: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let out = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        Err(if err.is_empty() { out } else { err })
    }
}

pub fn scan_bluetooth() -> Result<(), String> {
    // `--timeout` stops the scan itself; `timeout` is a hard cap in case
    // bluetoothctl or the adapter wedges and never returns.
    let mut command = if command_exists("timeout") {
        let mut command = Command::new("timeout");
        command.args(["20", "bluetoothctl", "--timeout", "8", "scan", "on"]);
        command
    } else {
        let mut command = Command::new("bluetoothctl");
        command.args(["--timeout", "8", "scan", "on"]);
        command
    };
    let out = command
        .output()
        .map_err(|e| format!("Could not run bluetoothctl: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

pub fn connect_wifi(ssid: &str, password: Option<&str>) -> Result<(), String> {
    let mut command = Command::new("nmcli");
    command.args(["device", "wifi", "connect", ssid]);
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        command.args(["password", password]);
    }
    let out = command
        .output()
        .map_err(|e| format!("Could not run nmcli: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let out = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        Err(if err.is_empty() { out } else { err })
    }
}

pub fn rename_hostname(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 63
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err("Use only letters, digits, '-' and '.' (max 63 characters).".to_owned());
    }
    if !command_exists("pkexec") {
        return Err("pkexec (PolicyKit) is required to change the device name.".to_owned());
    }
    let out = Command::new("pkexec")
        .args(["hostnamectl", "set-hostname", name])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        if err.is_empty() {
            Err("Authentication was cancelled.".to_owned())
        } else {
            Err(err)
        }
    }
}

/// Write a proxy configuration (mode: none/manual/auto).
pub fn set_proxy(
    mode: &str,
    http_host: &str,
    http_port: u32,
    socks_host: &str,
    socks_port: u32,
    ignore: &str,
) -> bool {
    let hosts = ignore
        .split([',', ' ', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("'{}'", s.replace('\'', "")))
        .collect::<Vec<_>>()
        .join(", ");
    gsettings_set_enum("org.gnome.system.proxy", "mode", mode)
        && gsettings_set_string("org.gnome.system.proxy.http", "host", http_host)
        && gsettings_set_uint("org.gnome.system.proxy.http", "port", http_port)
        && gsettings_set_string("org.gnome.system.proxy.socks", "host", socks_host)
        && gsettings_set_uint("org.gnome.system.proxy.socks", "port", socks_port)
        && gsettings_set_raw(
            "org.gnome.system.proxy",
            "ignore-hosts",
            &format!("[{hosts}]"),
        )
}

/// Turn the Wi-Fi radio itself on or off.
pub fn set_wifi_enabled(on: bool) -> Result<(), String> {
    let state = if on { "on" } else { "off" };
    let out = sh(&format!("nmcli radio wifi {state} 2>&1"));
    if out.contains("Error") || out.contains("not authorized") {
        Err(clean_error(&out, "NetworkManager refused the change"))
    } else {
        Ok(())
    }
}

const HARBOR_HOTSPOT_PROFILE: &str = "Harbor Hotspot";
const HARBOR_HOTSPOT_STATE_DIR: &str = "/run/harbor-hotspot";

/// Active non-hotspot Wi-Fi connection `(uuid, device, connection_name)`.
pub fn active_wifi_connection() -> Option<(String, String, String)> {
    let out = sh("nmcli -t -f UUID,TYPE,DEVICE,NAME connection show --active 2>/dev/null");
    for line in out.lines() {
        let f = nmcli_split(line);
        if f.len() >= 4
            && (f[1].contains("wireless") || f[1].contains("wifi"))
            && !f[2].starts_with("p2p-")
            && f[3] != HARBOR_HOTSPOT_PROFILE
        {
            return Some((f[0].clone(), f[2].clone(), f[3].clone()));
        }
    }
    None
}

/// Configured band of the active Wi-Fi profile: `""` (Auto), `"a"` (5 GHz), or `"bg"` (2.4 GHz).
pub fn active_wifi_band() -> (String, String) {
    let Some((uuid, dev, _)) = active_wifi_connection() else {
        return (String::new(), String::new());
    };
    let band = sh(&format!(
        "nmcli -g 802-11-wireless.band connection show uuid {} 2>/dev/null",
        shell_quote(&uuid)
    ))
    .trim()
    .to_owned();
    let freq = sh(&format!(
        "iw dev {} info 2>/dev/null | sed -n 's/.*channel \\([0-9]*\\) (\\([0-9]*\\) MHz).*/\\2 MHz (ch \\1)/p'",
        shell_quote(&dev)
    ))
    .trim()
    .to_owned();
    (band, freq)
}

/// Set the preferred Wi-Fi band (`""` = Auto, `"a"` = 5 GHz, `"bg"` = 2.4 GHz) on the active Wi-Fi profile.
pub fn set_wifi_band(band: &str) -> Result<(), String> {
    let Some((uuid, _, name)) = active_wifi_connection() else {
        return Err("Connect to a Wi-Fi network first.".to_owned());
    };
    let val = match band {
        "a" | "bg" => band,
        _ => "",
    };
    let mod_out = Command::new("nmcli")
        .args(["connection", "modify", "uuid", &uuid, "802-11-wireless.band", val])
        .output()
        .map_err(|e| format!("Could not run nmcli: {e}"))?;
    if !mod_out.status.success() {
        let err = String::from_utf8_lossy(&mod_out.stderr).trim().to_owned();
        return Err(if err.is_empty() {
            "Could not change Wi-Fi band.".to_owned()
        } else {
            err
        });
    }
    let up = Command::new("nmcli")
        .args(["connection", "up", "uuid", &uuid])
        .output()
        .map_err(|e| format!("Could not reconnect Wi-Fi: {e}"))?;
    if up.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&up.stderr).trim().to_owned();
        Err(if err.is_empty() {
            format!("Could not reconnect \"{name}\" on the selected band.")
        } else {
            err
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
struct SavedHotspot {
    ssid: String,
    password: String,
}

fn hotspot_config_path() -> std::path::PathBuf {
    let base = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_owned());
    std::path::PathBuf::from(base)
        .join(".config")
        .join("harbor")
        .join("hotspot.json")
}

fn default_p2p_ssid() -> String {
    let host: String = sh("hostname 2>/dev/null")
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(18)
        .collect();
    if host.is_empty() {
        "DIRECT-HB-Harbor".to_owned()
    } else {
        format!("DIRECT-HB-{host}")
    }
}

/// Load or create a persistent Wi-Fi Direct P2P-GO SSID (`DIRECT-HB-*`) and password so phones
/// reconnect automatically with the same credentials every time.
pub fn saved_hotspot_creds() -> (String, String) {
    let path = hotspot_config_path();
    let mut existing_pass: Option<String> = None;
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<SavedHotspot>(&raw) {
            if cfg.password.len() >= 8 {
                if cfg.ssid.starts_with("DIRECT-") && cfg.ssid.len() >= 10 && cfg.ssid.len() <= 32 {
                    return (cfg.ssid, cfg.password);
                }
                existing_pass = Some(cfg.password);
            }
        }
    }
    let ssid = default_p2p_ssid();
    let password = existing_pass.unwrap_or_else(|| {
        format!(
            "harbor{:04}",
            (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() % 10000)
                .unwrap_or(2026))
        )
    });
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let cfg = SavedHotspot {
        ssid: ssid.clone(),
        password: password.clone(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&cfg) {
        let _ = std::fs::write(&path, json);
    }
    (ssid, password)
}

/// Returns `(active, ssid, password)` for the Harbor concurrent Wi-Fi Direct hotspot.
pub fn hotspot_status() -> (bool, String, String) {
    let (saved_ssid, saved_password) = saved_hotspot_creds();
    let state_dir = std::path::Path::new(HARBOR_HOTSPOT_STATE_DIR);
    if let Ok(iface) = std::fs::read_to_string(state_dir.join("iface")) {
        let iface = iface.trim();
        if !iface.is_empty() && std::path::Path::new("/sys/class/net").join(iface).exists() {
            let ssid = std::fs::read_to_string(state_dir.join("ssid"))
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or(saved_ssid);
            let password = std::fs::read_to_string(state_dir.join("password"))
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or(saved_password);
            return (true, ssid, password);
        }
    }
    let nm_active = sh("nmcli -t -f NAME connection show --active 2>/dev/null")
        .lines()
        .any(|l| l.trim() == HARBOR_HOTSPOT_PROFILE);
    (nm_active, saved_ssid, saved_password)
}

/// Start or stop a concurrent Mobile Hotspot using Wi-Fi Direct Autonomous Group Owner (`P2P-GO`),
/// the exact same virtual-adapter architecture Windows Mobile Hotspot uses on Intel Wi-Fi cards.
/// This keeps the router Wi-Fi connected (even on 5 GHz, using `#channels <= 2`) and shares internet
/// via NAT + DHCP without NetworkManager fighting over a second `managed` interface.
pub fn set_hotspot_enabled(on: bool) -> Result<(), String> {
    if !on {
        let _ = Command::new("nmcli")
            .args(["connection", "delete", "id", HARBOR_HOTSPOT_PROFILE])
            .output();
        let state_dir = std::path::Path::new(HARBOR_HOTSPOT_STATE_DIR);
        let has_p2p = state_dir.exists()
            || sh("ls -d /sys/class/net/p2p-*-* 2>/dev/null")
                .lines()
                .any(|l| !l.contains("p2p-dev-"));
        if has_p2p {
            let stop_script = r#"
STATE_DIR="/run/harbor-hotspot"
CTRL_DIR="/run/wpa_supplicant"
[ -d "$CTRL_DIR" ] || CTRL_DIR="/var/run/wpa_supplicant"
if [ -f "$STATE_DIR/dnsmasq.pid" ]; then
  kill "$(cat "$STATE_DIR/dnsmasq.pid")" 2>/dev/null || true
fi
GO_IF="$(cat "$STATE_DIR/iface" 2>/dev/null || true)"
P2P_IF="$(cat "$STATE_DIR/p2p_if" 2>/dev/null || true)"
UPLINK="$(cat "$STATE_DIR/uplink" 2>/dev/null || true)"
if [ -n "$GO_IF" ]; then
  iptables -D INPUT -i "$GO_IF" -p udp --dport 67:68 -j ACCEPT 2>/dev/null || true
  iptables -D INPUT -i "$GO_IF" -s 10.42.10.0/24 -j ACCEPT 2>/dev/null || true
  if [ -n "$UPLINK" ]; then
    iptables -D FORWARD -i "$GO_IF" -o "$UPLINK" -j ACCEPT 2>/dev/null || true
    iptables -D FORWARD -i "$UPLINK" -o "$GO_IF" -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT 2>/dev/null || true
    iptables -t nat -D POSTROUTING -s 10.42.10.0/24 -o "$UPLINK" -j MASQUERADE 2>/dev/null || true
  fi
  if [ -n "$P2P_IF" ]; then
    wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_remove "$GO_IF" >/dev/null 2>&1 || true
  fi
  /usr/sbin/iw dev "$GO_IF" del 2>/dev/null || iw dev "$GO_IF" del 2>/dev/null || true
fi
rm -rf "$STATE_DIR"
"#;
            let _ = Command::new("pkexec")
                .args(["sh", "-c", stop_script])
                .output();
        }
        return Ok(());
    }

    let (ssid, password) = saved_hotspot_creds();
    let active = active_wifi_connection();
    let Some((_uuid, dev, _conn_name)) = active else {
        let dev = sh("nmcli -t -f DEVICE,TYPE device status 2>/dev/null | awk -F: '$2==\"wifi\"{print $1; exit}'")
            .trim()
            .to_owned();
        if dev.is_empty() {
            return Err("No Wi-Fi adapter found.".to_owned());
        }
        let _ = Command::new("nmcli")
            .args(["connection", "delete", "id", HARBOR_HOTSPOT_PROFILE])
            .output();
        let out = Command::new("nmcli")
            .args([
                "device", "wifi", "hotspot", "ifname", &dev, "con-name", HARBOR_HOTSPOT_PROFILE,
                "ssid", &ssid, "band", "bg", "password", &password,
            ])
            .output()
            .map_err(|e| format!("Could not start hotspot: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        return Err(clean_error(
            &String::from_utf8_lossy(&out.stderr),
            "Could not start hotspot",
        ));
    };

    // Match the active 2.4 GHz channel if already on 2.4 GHz (zero channel switching),
    // otherwise use 2.4 GHz ch 6 (2437 MHz, no-IR-free) while main Wi-Fi stays on 5 GHz.
    let active_freq: u32 = sh(&format!(
        "iw dev {} info 2>/dev/null | sed -n 's/.*channel [0-9]* (\\([0-9]*\\) MHz).*/\\1/p'",
        shell_quote(&dev)
    ))
    .trim()
    .parse()
    .unwrap_or(0);
    let target_freq = if (2412..=2472).contains(&active_freq) {
        active_freq.to_string()
    } else {
        "2437".to_owned()
    };

    let start_script = r#"
set -e
DEV="$1"
SSID="$2"
PASS="$3"
FREQ="$4"
STATE_DIR="/run/harbor-hotspot"
mkdir -p "$STATE_DIR"
chmod 755 "$STATE_DIR"

CTRL_DIR="/run/wpa_supplicant"
[ -d "$CTRL_DIR" ] || CTRL_DIR="/var/run/wpa_supplicant"
if [ -S "$CTRL_DIR/p2p-dev-$DEV" ]; then
  P2P_IF="p2p-dev-$DEV"
elif [ -S "$CTRL_DIR/$DEV" ]; then
  P2P_IF="$DEV"
else
  echo "wpa_supplicant control socket not found in $CTRL_DIR" >&2
  exit 1
fi

if [ -f "$STATE_DIR/dnsmasq.pid" ]; then
  kill "$(cat "$STATE_DIR/dnsmasq.pid")" 2>/dev/null || true
  rm -f "$STATE_DIR/dnsmasq.pid"
fi
for old in /sys/class/net/p2p-"$DEV"-* /sys/class/net/p2p-*; do
  [ -e "$old" ] || continue
  bn="$(basename "$old")"
  case "$bn" in p2p-dev-*) continue ;; esac
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_remove "$bn" >/dev/null 2>&1 || true
done

for nid in $(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" list_networks 2>/dev/null | awk 'NR>1 && $2 ~ /^DIRECT-HB-/ {print $1}'); do
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" remove_network "$nid" >/dev/null 2>&1 || true
done

STARTED=0
NET_ID="$(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" add_network 2>/dev/null | tail -n1 | tr -d '[:space:]')"
if [ -n "$NET_ID" ] && [ "$NET_ID" != "FAIL" ]; then
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" ssid "\"$SSID\"" >/dev/null 2>&1 || true
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" psk "\"$PASS\"" >/dev/null 2>&1 || true
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" key_mgmt WPA-PSK >/dev/null 2>&1 || true
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" proto RSN >/dev/null 2>&1 || true
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" pairwise CCMP >/dev/null 2>&1 || true
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" auth_alg OPEN >/dev/null 2>&1 || true
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" mode 3 >/dev/null 2>&1 || true
  wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" set_network "$NET_ID" disabled 2 >/dev/null 2>&1 || true
  RES="$(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_add persistent="$NET_ID" freq="$FREQ" 2>&1 || true)"
  if echo "$RES" | grep -q "^OK"; then
    STARTED=1
  else
    RES="$(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_add persistent="$NET_ID" 2>&1 || true)"
    if echo "$RES" | grep -q "^OK"; then
      STARTED=1
    fi
  fi
fi

if [ "$STARTED" -eq 0 ]; then
  RES="$(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_add freq="$FREQ" 2>&1 || true)"
  if echo "$RES" | grep -q "^OK"; then
    STARTED=1
  else
    RES="$(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_add 2>&1 || true)"
    if echo "$RES" | grep -q "^OK"; then
      STARTED=1
    fi
  fi
fi

if [ "$STARTED" -eq 0 ] && [ "$P2P_IF" != "$DEV" ] && [ -S "$CTRL_DIR/$DEV" ]; then
  P2P_IF="$DEV"
  RES="$(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_add freq="$FREQ" 2>&1 || true)"
  if echo "$RES" | grep -q "^OK"; then
    STARTED=1
  else
    RES="$(wpa_cli -p "$CTRL_DIR" -i "$P2P_IF" p2p_group_add 2>&1 || true)"
    if echo "$RES" | grep -q "^OK"; then
      STARTED=1
    fi
  fi
fi

if [ "$STARTED" -eq 0 ]; then
  echo "Wi-Fi Direct P2P-GO failed on $P2P_IF: $RES" >&2
  exit 1
fi

GO_IF=""
for _ in $(seq 1 25); do
  for cand in /sys/class/net/p2p-"$DEV"-* /sys/class/net/p2p-*; do
    [ -e "$cand" ] || continue
    bn="$(basename "$cand")"
    case "$bn" in p2p-dev-*) continue ;; esac
    GO_IF="$bn"
    break
  done
  [ -n "$GO_IF" ] && break
  sleep 0.2
done
if [ -z "$GO_IF" ]; then
  echo "Wi-Fi Direct virtual interface did not appear after p2p_group_add." >&2
  exit 1
fi

sleep 0.4
LIVE_SSID="$(wpa_cli -p "$CTRL_DIR" -i "$GO_IF" status 2>/dev/null | sed -n 's/^ssid=//p' | head -n1)"
LIVE_PASS="$(wpa_cli -p "$CTRL_DIR" -i "$GO_IF" p2p_get_passphrase 2>/dev/null | tail -n1 | tr -d '\r')"
[ -n "$LIVE_SSID" ] || LIVE_SSID="$SSID"
if [ -z "$LIVE_PASS" ] || [ "$LIVE_PASS" = "FAIL" ]; then
  LIVE_PASS="$PASS"
fi

nmcli device set "$GO_IF" managed no >/dev/null 2>&1 || true
ip addr flush dev "$GO_IF" 2>/dev/null || true
ip addr add 10.42.10.1/24 dev "$GO_IF"
ip link set "$GO_IF" up

UPLINK="$(ip route show default 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i=="dev"){print $(i+1); exit}}')"
[ -n "$UPLINK" ] || UPLINK="$DEV"

sysctl -w net.ipv4.ip_forward=1 >/dev/null 2>&1 || true
iptables -C INPUT -i "$GO_IF" -p udp --dport 67:68 -j ACCEPT 2>/dev/null || \
  iptables -I INPUT 1 -i "$GO_IF" -p udp --dport 67:68 -j ACCEPT
iptables -C INPUT -i "$GO_IF" -s 10.42.10.0/24 -j ACCEPT 2>/dev/null || \
  iptables -I INPUT 1 -i "$GO_IF" -s 10.42.10.0/24 -j ACCEPT
iptables -C FORWARD -i "$GO_IF" -o "$UPLINK" -j ACCEPT 2>/dev/null || \
  iptables -I FORWARD 1 -i "$GO_IF" -o "$UPLINK" -j ACCEPT
iptables -C FORWARD -i "$UPLINK" -o "$GO_IF" -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT 2>/dev/null || \
  iptables -I FORWARD 1 -i "$UPLINK" -o "$GO_IF" -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT
iptables -t nat -C POSTROUTING -s 10.42.10.0/24 -o "$UPLINK" -j MASQUERADE 2>/dev/null || \
  iptables -t nat -I POSTROUTING 1 -s 10.42.10.0/24 -o "$UPLINK" -j MASQUERADE

/usr/sbin/dnsmasq \
  --conf-file=/dev/null \
  --interface="$GO_IF" \
  --bind-interfaces \
  --except-interface=lo \
  --listen-address=10.42.10.1 \
  --port=0 \
  --no-resolv \
  --no-hosts \
  --dhcp-range=10.42.10.10,10.42.10.200,255.255.255.0,12h \
  --dhcp-option=option:router,10.42.10.1 \
  --dhcp-option=option:dns-server,1.1.1.1,8.8.8.8 \
  --dhcp-leasefile="$STATE_DIR/dnsmasq.leases" \
  --pid-file="$STATE_DIR/dnsmasq.pid"

printf '%s\n' "$GO_IF" > "$STATE_DIR/iface"
printf '%s\n' "$P2P_IF" > "$STATE_DIR/p2p_if"
printf '%s\n' "$UPLINK" > "$STATE_DIR/uplink"
printf '%s\n' "$LIVE_SSID" > "$STATE_DIR/ssid"
printf '%s\n' "$LIVE_PASS" > "$STATE_DIR/password"
chmod 644 "$STATE_DIR/iface" "$STATE_DIR/p2p_if" "$STATE_DIR/uplink" "$STATE_DIR/ssid"
if [ -n "${PKEXEC_UID:-}" ]; then
  chown "$PKEXEC_UID" "$STATE_DIR/password" 2>/dev/null || true
  chmod 600 "$STATE_DIR/password" 2>/dev/null || chmod 644 "$STATE_DIR/password"
else
  chmod 644 "$STATE_DIR/password"
fi
"#;

    let pk = Command::new("pkexec")
        .args(["sh", "-c", start_script, "--", &dev, &ssid, &password, &target_freq])
        .output()
        .map_err(|e| format!("Could not run pkexec: {e}"))?;
    if pk.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&pk.stderr).trim().to_owned();
        let out = String::from_utf8_lossy(&pk.stdout).trim().to_owned();
        let msg = if !err.is_empty() { err } else { out };
        Err(if msg.is_empty() {
            "Authentication cancelled or failed while starting Wi-Fi Direct hotspot.".to_owned()
        } else {
            msg
        })
    }
}

pub fn set_discoverable(on: bool) -> Result<(), String> {
    let value = if on { "on" } else { "off" };
    let out = sh(&format!("bluetoothctl discoverable {value} 2>&1"));
    if out.to_lowercase().contains("failed") {
        Err(clean_error(&out, "Bluetooth refused the change"))
    } else {
        Ok(())
    }
}

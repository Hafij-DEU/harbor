use super::*;
use std::collections::{BTreeMap, HashSet};
pub fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
pub fn dirs(p: impl AsRef<Path>) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|x| x.path())
}
pub fn num(s: &str) -> u64 {
    s.trim().parse().unwrap_or_default()
}
pub fn field(s: &str, k: &str) -> u64 {
    s.lines()
        .find_map(|l| l.strip_prefix(k)?.split_whitespace().next().map(num))
        .unwrap_or_default()
}
pub fn size(n: u64) -> String {
    let mut x = n as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if x < 1024. || unit == "TiB" {
            return format!("{x:.1} {unit}");
        }
        x /= 1024.
    }
    unreachable!()
}
pub fn values(s: &str) -> Vec<u64> {
    s.split_whitespace().map(num).collect()
}
#[derive(Default, Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub start: u64,
    pub parent: u32,
    pub nice: i32,
    pub name: String,
    pub cmd: String,
    pub exe: PathBuf,
    pub user: String,
    pub group: usize,
    pub app: String,
    pub state: String,
    pub ram: u64,
    pub swap: u64,
    pub cpu: f64,
    pub threads: u64,
    pub handles: u64,
    pub rate: u64,
    pub sockets: u64,
    pub locked: bool,
    pub ticks: u64,
    pub bytes: u64,
}
fn stat(pid: u32) -> Option<String> {
    Some(
        read(format!("/proc/{pid}/stat"))
            .rsplit_once(") ")?
            .1
            .into(),
    )
}
impl Proc {
    pub fn verify(&self) -> Result<(), String> {
        if self.pid == std::process::id()
            || self.locked
            || self.pid <= 1
            || self.start == 0
            || stat(self.pid).and_then(|s| values(&s).get(19).copied()) != Some(self.start)
        {
            Err(format!("PID {} is protected or has changed", self.pid))
        } else {
            Ok(())
        }
    }
}
#[derive(Clone, Default)]
pub struct Model {
    pub procs: BTreeMap<u32, Proc>,
    pub graphs: BTreeMap<String, Vec<(f64, f64)>>,
    pub details: BTreeMap<String, String>,
    pub memory: String,
    pub roots: Vec<PathBuf>,
    pub zram: Vec<Value>,
    pub busy: HashSet<PathBuf>,
    prev: BTreeMap<String, (u64, u64)>,
    last: Option<Instant>,
}
impl Model {
    fn delta(&mut self, key: &str, a: u64, b: u64) -> (u64, u64) {
        let (x, y) = self.prev.insert(key.into(), (a, b)).unwrap_or((a, b));
        (a.saturating_sub(x), b.saturating_sub(y))
    }
    fn record(&mut self, k: &str, a: f64, b: f64, d: String) {
        let now = epoch();
        let v = self.graphs.entry(k.into()).or_default();
        v.retain(|(t, _)| now - *t < 60.);
        v.push((now, a));
        self.details.insert(
            k.into(),
            format!(
                "{d}{}",
                if b > 0. {
                    format!("  •  Out {}/s", size(b as _))
                } else {
                    String::new()
                }
            ),
        );
    }
    pub fn mem(&self, k: &str) -> u64 {
        field(&self.memory, k) * 1024
    }
    pub fn used(&self) -> u64 {
        self.mem("MemTotal:")
            .saturating_sub(self.mem("MemAvailable:"))
    }
    pub fn sample(&mut self, h: &mut Value, sweep: bool) {
        let dt = self
            .last
            .replace(Instant::now())
            .map(|i| i.elapsed().as_secs_f64())
            .unwrap_or(1.)
            .max(0.001);
        self.memory = read("/proc/meminfo");
        let cpu = read("/proc/cpuinfo");
        let model = cpu
            .lines()
            .find(|l| l.starts_with("model name"))
            .unwrap_or_default();
        let mut cores = 0;
        for l in read("/proc/stat")
            .lines()
            .take_while(|l| l.starts_with("cpu"))
        {
            let k = l.split_whitespace().next().unwrap();
            let v = values(l);
            if v.len() < 6 {
                continue;
            }
            let (total, idle) = self.delta(k, v.iter().skip(1).take(8).sum(), v[4] + v[5]);
            let pct = 100. * total.saturating_sub(idle) as f64 / total.max(1) as f64;
            let name = if k == "cpu" {
                "CPU".into()
            } else {
                cores += 1;
                k.to_uppercase()
            };
            self.record(&name, pct, 0., format!("{model}  •  {pct:.1}%"));
        }
        let total = self.mem("MemTotal:");
        let swap = self.mem("SwapTotal:");
        let used = swap.saturating_sub(self.mem("SwapFree:"));
        self.zram.clear();
        for p in dirs("/sys/block") {
            let v = values(&read(p.join("mm_stat")));
            if v.len() > 2 {
                self.zram.push(json!({"device":p.file_name().unwrap().to_string_lossy(),"stored":v[0],"ram":v[2]}))
            }
        }
        self.record(
            "Memory",
            100. * self.used() as f64 / total.max(1) as f64,
            0.,
            format!(
                "{} / {}   •   Available {}   •   Cached {}\n{}",
                size(self.used()),
                size(total),
                size(self.mem("MemAvailable:")),
                size(self.mem("Cached:")),
                self.zram
                    .iter()
                    .map(|z| format!(
                        "{} compressed to {}",
                        size(n(&z["stored"])),
                        size(n(&z["ram"]))
                    ))
                    .collect::<Vec<_>>()
                    .join("  ")
            ),
        );
        let vm = read("/proc/vmstat");
        let (a, b) = self.delta("swap", field(&vm, "pswpin"), field(&vm, "pswpout"));
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64;
        self.record("IO Swap", a as f64 * page / dt, 0., String::new());
        self.record("Out Swap", b as f64 * page / dt, 0., String::new());
        self.record(
            "Swap",
            100. * used as f64 / swap.max(1) as f64,
            0.,
            format!(
                "{} / {}   •   In {} /s   •   Out {} /s\n{}",
                size(used),
                size(swap),
                size((a as f64 * page / dt) as _),
                size((b as f64 * page / dt) as _),
                read("/proc/swaps")
            ),
        );
        for l in read("/proc/diskstats").lines() {
            let Some(k) = l.split_whitespace().nth(2) else {
                continue;
            };
            let p = PathBuf::from("/sys/block").join(k);
            let v = values(l);
            if k.starts_with("zram")
                || k.starts_with("loop")
                || k.starts_with("ram")
                || !p.exists()
                || v.len() < 14
            {
                continue;
            }
            let (a, b) = self.delta(k, v[5], v[9]);
            let (ops, latency) = self.delta(&format!("latency{k}"), v[3] + v[7], v[6] + v[10]);
            self.record(
                &format!("IO Disk · {k}"),
                a as f64 * 512. / dt,
                0.,
                format!("{:.1} ms", latency as f64 / ops.max(1) as f64),
            );
            self.record(
                &format!("Out Disk · {k}"),
                b as f64 * 512. / dt,
                0.,
                String::new(),
            );
            let (ms, _) = self.delta(&format!("busy{k}"), v[12], 0);
            self.record(
                &format!("Disk · {k}"),
                (ms as f64 / dt / 10.).min(100.),
                0.,
                format!(
                    "{}   {}   •   Read {}/s   •   Write {}/s",
                    read(p.join("device/model")).trim(),
                    size(num(&read(p.join("size"))) * 512),
                    size((a as f64 * 512. / dt) as _),
                    size((b as f64 * 512. / dt) as _)
                ),
            );
        }
        for l in read("/proc/net/dev").lines() {
            if let Some((k, s)) = l.split_once(':') {
                let k = k.trim();
                let v = values(s);
                if v.len() < 9
                    || k == "lo"
                    || !Path::new(&format!("/sys/class/net/{k}/device")).exists()
                        && dirs("/sys/class/net").any(|p| p.join("device").exists())
                {
                    continue;
                }
                let name = format!("Network · {k}");
                let (a, b) = self.delta(&name, v[0], v[8]);
                self.record(&format!("IO {name}"), a as f64 / dt, 0., String::new());
                self.record(&format!("Out {name}"), b as f64 / dt, 0., String::new());
                self.record(
                    &name,
                    (a + b) as f64 / dt,
                    b as f64 / dt,
                    format!(
                        "{}   •   In {}/s",
                        read(format!("/sys/class/net/{k}/address")).trim(),
                        size((a as f64 / dt) as _)
                    ),
                );
            }
        }
        let mut intel = vec![];
        for p in dirs("/sys/class/drm") {
            let k = p.file_name().unwrap().to_string_lossy();
            if !k.starts_with("card") || k.contains('-') {
                continue;
            }
            let d = p.join("device");
            let load = read(d.join("gpu_busy_percent"));
            let info = read(d.join("uevent"));
            let slot = info
                .lines()
                .find_map(|l| l.strip_prefix("PCI_SLOT_NAME="))
                .unwrap_or_default();
            if info.contains("DRIVER=nvidia") {
                let result = out(
                    "nvidia-smi",
                    &[
                        "-i",
                        slot,
                        "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu",
                        "--format=csv,noheader,nounits",
                    ],
                );
                let v: Vec<_> = result.split(',').map(str::trim).collect();
                if v.len() == 5 {
                    self.record(
                        &format!("GPU · {k}"),
                        num(v[1]) as _,
                        0.,
                        format!(
                            "{}    {}%    VRAM {} / {} MiB    {} °C",
                            v[0], v[1], v[2], v[3], v[4]
                        ),
                    );
                    continue;
                }
            }
            if load.is_empty() && (info.contains("DRIVER=i915") || info.contains("DRIVER=xe")) {
                intel.push((format!("GPU · {k}"), slot.to_string()));
                continue;
            }
            self.record(
                &format!("GPU · {k}"),
                num(&load) as _,
                0.,
                format!(
                    "{}   •   {}   •   VRAM {} / {}",
                    info.lines()
                        .find(|s| s.starts_with("DRIVER"))
                        .unwrap_or_default(),
                    if load.is_empty() {
                        "Load unavailable".into()
                    } else {
                        format!("{}%", load.trim())
                    },
                    size(num(&read(d.join("mem_info_vram_used")))),
                    size(num(&read(d.join("mem_info_vram_total"))))
                ),
            );
        }
        self.roots = read("/proc/mounts")
            .lines()
            .filter_map(|l| {
                let mut w = l.split_whitespace().skip(1);
                let path = w.next()?;
                (matches!(path, "/tmp" | "/dev/shm") && w.next()? == "tmpfs").then(|| path.into())
            })
            .collect();
        let users: BTreeMap<_, _> = read("/etc/passwd")
            .lines()
            .filter_map(|s| {
                let mut w = s.split(':');
                Some((w.clone().nth(2)?.to_owned(), w.next()?.to_owned()))
            })
            .collect();
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
        let old = std::mem::take(&mut self.procs);
        self.busy.clear();
        let mut sockets = HashSet::new();
        for proto in ["tcp", "tcp6", "udp", "udp6"] {
            for l in read(format!("/proc/net/{proto}")).lines().skip(1) {
                let w: Vec<_> = l.split_whitespace().collect();
                if w.len() > 9 && w[3] != "0A" {
                    sockets.insert(format!("socket:[{}]", w[9]));
                }
            }
        }
        let mut clients = HashSet::new();
        let mut engines = BTreeMap::<(String, String), u64>::new();
        for p in dirs("/proc") {
            let Ok(pid) = p.file_name().unwrap().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let Some(s) = stat(pid) else { continue };
            let v = values(&s);
            if v.len() < 20 {
                continue;
            }
            let status = read(p.join("status"));
            let uid = field(&status, "Uid:");
            let id = uid.to_string();
            let exe = fs::read_link(p.join("exe")).unwrap_or_default();
            let cmd = read(p.join("cmdline")).replace('\0', " ").trim().to_owned();
            let name = exe
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| read(p.join("comm")).trim().into());
            let name = name.trim_end_matches(" (deleted)").to_string();
            let cg = read(p.join("cgroup"));
            let app = if pid == std::process::id() {
                Some("harbor-taskmgr".into())
            } else {
                cg.split('/').rev().find_map(|u| app_id(u.trim()))
            };
            let group = if uid != unsafe { libc::getuid() } as u64 {
                2
            } else if app.is_some() {
                0
            } else {
                1
            };
            let io = read(p.join("io"));
            let bytes = field(&io, "read_bytes:") + field(&io, "write_bytes:");
            let ticks = v[11] + v[12];
            let (sec, delta) = old
                .get(&pid)
                .filter(|o| o.start == v[19])
                .map(|o| {
                    (
                        ticks.saturating_sub(o.ticks) as f64 / hz,
                        bytes.saturating_sub(o.bytes),
                    )
                })
                .unwrap_or_default();
            let app = app
                .filter(|k| !k.is_empty())
                .unwrap_or_else(|| name.clone());
            if group == 0 && h["apps"].is_object() {
                let e = &mut h["apps"][&app];
                if e.is_null() {
                    *e = json!({"name":name,"icon":""})
                }
                if e.is_object() {
                    e["cpu"] = json!(f(&e["cpu"]) + sec);
                    e["disk"] = json!(n(&e["disk"]).saturating_add(delta));
                }
            }
            let mut connections = 0;
            let mut handles = 0;
            for fd in dirs(p.join("fd")) {
                handles += 1;
                if let Ok(link) = fs::read_link(&fd) {
                    if !intel.is_empty() && link.starts_with("/dev/dri") {
                        let text = read(p.join("fdinfo").join(fd.file_name().unwrap()));
                        let prop = |key: &str| {
                            text.lines()
                                .find_map(|l| l.strip_prefix(key).map(str::trim))
                        };
                        if let (Some(dev), Some(client)) =
                            (prop("drm-pdev:"), prop("drm-client-id:"))
                            && clients.insert((dev.to_string(), client.to_string()))
                        {
                            for l in text.lines().filter(|l| l.starts_with("drm-engine-")) {
                                if let Some((key, value)) = l.split_once(':') {
                                    let ns = value
                                        .split_whitespace()
                                        .next()
                                        .map(num)
                                        .unwrap_or_default();
                                    let (delta, _) =
                                        self.delta(&format!("{dev}/{client}/{key}"), ns, 0);
                                    *engines.entry((dev.to_string(), key.into())).or_default() +=
                                        delta;
                                }
                            }
                        }
                    }
                    if sockets.contains(link.to_string_lossy().as_ref()) {
                        connections += 1
                    }
                    if sweep && self.roots.iter().any(|r| link.starts_with(r)) {
                        self.busy.insert(link);
                    }
                }
            }
            if sweep {
                for name in ["cwd", "exe"] {
                    if let Ok(target) = fs::read_link(p.join(name)) {
                        self.busy.insert(target);
                    }
                }
                for line in read(p.join("maps")).lines() {
                    if let Some((_, tail)) = line.split_once("/") {
                        self.busy.insert(PathBuf::from(format!("/{tail}")));
                    }
                }
                for arg in cmd.split_whitespace().filter(|a| a.starts_with("/")) {
                    self.busy.insert(arg.into());
                }
            }
            let roll = if sweep {
                read(p.join("smaps_rollup"))
            } else {
                String::new()
            };
            let locked = pid <= 1
                || PROTECTED.split_whitespace().any(|k| name == k)
                || ["gvfs", "gsd-", "ibus-"]
                    .iter()
                    .any(|k| name.starts_with(k));
            self.procs.insert(
                pid,
                Proc {
                    pid,
                    parent: v[1] as _,
                    start: v[19],
                    ticks,
                    bytes,
                    nice: s
                        .split_whitespace()
                        .nth(16)
                        .unwrap()
                        .parse()
                        .unwrap_or_default(),
                    name,
                    cmd,
                    exe,
                    app,
                    user: users.get(&id).cloned().unwrap_or(id),
                    state: s[..1].into(),
                    group,
                    ram: 1024
                        * if roll.is_empty() {
                            field(&status, "RssAnon:") + field(&status, "RssShmem:")
                        } else {
                            field(&roll, "Pss:")
                        },
                    swap: 1024
                        * if roll.is_empty() {
                            field(&status, "VmSwap:")
                        } else {
                            field(&roll, "SwapPss:")
                        },
                    cpu: 100. * sec / dt / cores.max(1) as f64,
                    threads: v[17],
                    handles,
                    rate: (delta as f64 / dt) as _,
                    sockets: connections,
                    locked,
                },
            );
        }
        for (k, dev) in intel {
            let ns = engines
                .iter()
                .filter(|((d, _), _)| *d == dev)
                .map(|(_, v)| *v)
                .max();
            let pct = (ns.unwrap_or_default() as f64 / dt / 1e7).min(100.);
            self.record(
                &k,
                pct,
                0.,
                if ns.is_some() {
                    format!("Intel GPU   •   busiest visible engine {pct:.1}%")
                } else {
                    "Intel GPU   •   Load unavailable".into()
                },
            );
        }
        let mut pid = std::process::id();
        while let Some(p) = self.procs.get_mut(&pid) {
            p.locked = true;
            pid = p.parent;
            if pid == 0 {
                break;
            }
        }
    }
}
const PROTECTED: &str = "Xwayland at-spi-bus-launcher at-spi2-registryd dbus-broker dbus-broker-launch dbus-daemon dconf-service gdm-wayland-session gdm-x-session gnome-keyring-daemon gnome-session-binary gnome-session-ctl gnome-session-service gnome-shell gnome-shell-calendar-server goa-daemon gvfsd ibus-daemon mount.ntfs mount.ntfs-3g mutter-x11-frames ntfs-3g pipewire pipewire-pulse polkit-gnome-authentication-agent-1 rclone sshfs systemd wireplumber xdg-desktop-portal xdg-desktop-portal-gnome xdg-desktop-portal-gtk xdg-document-portal xdg-permission-store";
fn app_id(unit: &str) -> Option<String> {
    if let Some(s) = unit
        .strip_prefix("snap.")
        .and_then(|u| u.strip_suffix(".scope"))
    {
        return Some(s.split_once('.')?.0.into());
    }
    let unit = unit.strip_prefix("app-")?;
    let core = if let Some(s) = unit.strip_suffix(".scope") {
        s.rsplit_once('-')?.0
    } else {
        unit.strip_suffix(".service")?.split('@').next()?
    };
    let id = match core.split_once('-') {
        Some(("gnome" | "flatpak" | "KDE" | "kde" | "gio" | "dbus", name)) => name,
        _ => core,
    };
    (!id.is_empty()).then(|| id.replace("\\x2d", "-"))
}
#[test]
fn desktop_ids() {
    for (unit, id) in [
        ("app-gnome-google\\x2dchrome-999.scope", "google-chrome"),
        (
            "app-flatpak-org.mozilla.firefox-4242.scope",
            "org.mozilla.firefox",
        ),
        ("app-gnome-org.gnome.Software.service", "org.gnome.Software"),
        ("snap.brave.brave-ab-c.scope", "brave"),
    ] {
        assert_eq!(app_id(unit).unwrap(), id)
    }
    assert_eq!(app_id("app.slice"), None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pid_reuse_guard() {
        let mut child = Command::new("sleep").arg("2").spawn().unwrap();
        let result = process::apply(child.id(), u64::MAX, "End task");
        assert!(result.is_err());
        assert!(child.try_wait().unwrap().is_none());
        child.wait().unwrap();
    }
    #[test]
    fn counters_reset() {
        let mut model = Model::default();
        assert_eq!(model.delta("sda", 23, 13), (0, 0));
        assert_eq!(model.delta("sda", 33, 20), (10, 7));
        assert_eq!(model.delta("sda", 1, 0), (0, 0))
    }
    #[test]
    fn report_groups() {
        let mut m = Model::default();
        for (pid, parent, cmd) in [
            (2, 1, "browser"),
            (3, 2, "browser --type=gpu"),
            (4, 2, "browser"),
            (5, 4, "browser --type=renderer"),
        ] {
            m.procs.insert(
                pid,
                Proc {
                    pid,
                    parent,
                    name: "browser".into(),
                    ram: 25 << 20,
                    cmd: cmd.into(),
                    ..Default::default()
                },
            );
        }
        let r = m.report();
        assert_eq!(r["apps"][0]["extras"][0]["pid"], 4);
        assert_eq!(r["apps"][0]["ram"], 100 << 20);
    }
    #[test]
    fn system_fields() {
        let text = "MemAvailable: 1234 kB\nSwapTotal: 10 kB";
        assert_eq!(field(text, "MemAvailable:"), 1234);
        assert_eq!(field(text, "Other:"), 0)
    }
}

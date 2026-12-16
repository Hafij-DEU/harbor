//! Polkit entry point. Validate the complete request before performing any work.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    process::Command,
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const CONF: &str = "/etc/default/zramswap";
fn parse(args: impl Iterator<Item = String>) -> Result<BTreeMap<String, String>> {
    let mut values = BTreeMap::new();
    for a in args {
        let (k, v) = a.split_once('=').ok_or("Expected key=value")?;
        let range = |s: &str, min, max| s.parse::<u32>().is_ok_and(|x| x >= min && x <= max);
        let ok = match k {
            "tools" => matches!(v, "install" | "reinstall" | "remove"),
            "zram" => v.split_once(':').is_some_and(|(p, algo)| {
                range(p, 0, 150) && matches!(algo, "lz4" | "zstd" | "lzo-rle")
            }),
            "zswap" => matches!(v, "0" | "1"),
            "file" => range(v, 1, 64),
            "swappiness" => range(v, 0, 200),
            "cache_pressure" => range(v, 1, 500),
            _ => false,
        };
        if !ok || values.insert(k.to_string(), v.to_string()).is_some() {
            return Err("Invalid memory setting".into());
        }
    }
    if values.is_empty() {
        return Err("No changes".into());
    }
    Ok(values)
}
fn command(bin: &str, args: &[&str]) -> Result {
    if !Command::new(bin)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .status()?
        .success()
    {
        return Err(format!("{bin} failed").into());
    }
    Ok(())
}
fn fits(dev: &str) -> Result {
    let mem = fs::read_to_string("/proc/meminfo")?;
    let mut available: i64 = mem
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|s| s.split_whitespace().next())
        .ok_or("Memory information unavailable")?
        .parse()?;
    for l in fs::read_to_string("/proc/swaps")?.lines().skip(1) {
        let w: Vec<_> = l.split_whitespace().collect();
        if w.len() < 4 {
            return Err("Invalid swap record".into());
        }
        let used = w[3].parse::<i64>()?;
        if w[0] == dev || (dev == "zram" && w[0].starts_with("/dev/zram")) {
            available -= used
        } else {
            available += w[2].parse::<i64>()? - used
        }
    }
    if available <= 524288 {
        return Err("Insufficient available memory to turn off swap".into());
    }
    Ok(())
}
fn resize(gb: u64) -> Result {
    let swaps = fs::read_to_string("/proc/swaps")?;
    let fstab = fs::read_to_string("/etc/fstab")?;
    let active = swaps.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let path = it.next()?;
        (it.next()? == "file").then_some(path)
    });
    let configured = fstab
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let p = it.next()?;
            (it.nth(1)? == "swap" && p.starts_with('/') && !p.starts_with("/dev/")).then_some(p)
        })
        .collect::<Vec<_>>();
    let name = active
        .or(configured.first().copied())
        .unwrap_or("/swap.img");
    let path = Path::new(name);
    let dir = path.parent().ok_or("Invalid swap file")?;
    if !path.is_absolute() || dir.canonicalize()? != dir || name.contains('\\') {
        return Err("Unsupported swap path".into());
    }
    for p in dir.ancestors() {
        let m = p.metadata()?;
        if m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("Swap directory must be controlled by root".into());
        }
    }
    if path.try_exists()? {
        let m = path.symlink_metadata()?;
        if (active.is_none() && !configured.contains(&name))
            || !m.is_file()
            || m.uid() != 0
            || m.nlink() != 1
        {
            return Err("Refusing to replace unrelated file".into());
        }
    }
    let c = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes())?;
    unsafe {
        let mut st = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut st) != 0 {
            return Err(io::Error::last_os_error().into());
        }
        if st.f_type == libc::BTRFS_SUPER_MAGIC {
            return Err("Btrfs swap files are unsupported".into());
        }
        if st.f_bavail * (st.f_bsize as u64) < ((gb + 2) << 30) {
            return Err("Insufficient free space to stage new swap safely".into());
        }
    }
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    let staged = tmp.path().to_str().ok_or("Invalid path")?;
    command("/usr/bin/fallocate", &["-l", &format!("{gb}G"), staged])?;
    command("/usr/sbin/mkswap", &[staged])?;
    let backup = tempfile::NamedTempFile::new_in(dir)?;
    let exists = path.try_exists()?;
    if active.is_some() {
        fits(name)?;
        command("/usr/sbin/swapoff", &[name])?
    }
    if exists && let Err(e) = fs::rename(path, backup.path()) {
        if active.is_some() {
            let _ = command("/usr/sbin/swapon", &[name]);
        }
        return Err(e.into());
    }
    let result = fs::rename(staged, path)
        .map_err(Into::into)
        .and_then(|_| command("/usr/sbin/swapon", &[name]));
    if result.is_err() {
        if exists {
            let (_, saved) = backup.keep()?;
            fs::rename(saved, path)?;
            if active.is_some() {
                command("/usr/sbin/swapon", &[name])?
            }
        } else if path.exists() {
            fs::remove_file(path)?
        }
        return result;
    }
    if !configured.contains(&name) {
        writeln!(
            fs::OpenOptions::new().append(true).open("/etc/fstab")?,
            "\n{name}\tnone\tswap\tsw\t0\t0"
        )?
    }
    Ok(())
}
fn change(k: &str, v: &str) -> Result {
    match k {
        "tools" => {
            if v == "remove" {
                fits("zram")?
            }
            let mut args = vec!["-y", "-q", if v == "remove" { "purge" } else { "install" }];
            if v == "reinstall" {
                args.push("--reinstall")
            }
            args.push("zram-tools");
            command("/usr/bin/apt-get", &args)?
        }
        "zram" => {
            let (p, algo) = v.split_once(':').unwrap();
            let text = fs::read_to_string(CONF)?;
            if !Path::new("/usr/sbin/zramswap").exists() {
                return Err("Install zram-tools first".into());
            }
            fits("zram")?;
            let kept = text
                .lines()
                .filter(|l| !l.starts_with("ALGO=") && !l.starts_with("PERCENT="))
                .collect::<Vec<_>>()
                .join("\n");
            let mut tmp = tempfile::NamedTempFile::new_in("/etc/default")?;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o644))?;
            writeln!(tmp, "{kept}\nPERCENT={p}\nALGO={algo}")?;
            tmp.persist(CONF)?;
            if p.parse::<u32>()? == 0 {
                command(
                    "/usr/bin/systemctl",
                    &["disable", "--now", "zramswap.service"],
                )?
            } else {
                command("/usr/bin/systemctl", &["enable", "zramswap.service"])?;
                command("/usr/bin/systemctl", &["restart", "zramswap.service"])?
            }
        }
        "file" => resize(v.parse()?)?,
        "zswap" => {
            let boot = "/etc/tmpfiles.d/harbor-zswap.conf";
            let base = "/sys/module/zswap/parameters";
            if v == "1" {
                let _ = fs::write(format!("{base}/compressor"), "zstd");
            }
            fs::write(format!("{base}/enabled"), v)?;
            if v == "1" {
                let algo = fs::read_to_string(format!("{base}/compressor"))?;
                fs::write(
                    boot,
                    format!(
                        "w {base}/compressor - - - - {}\nw {base}/enabled - - - - 1\n",
                        algo.trim()
                    ),
                )?
            } else {
                for p in [boot, "/etc/tmpfiles.d/memory-sweep-zswap.conf"] {
                    if Path::new(p).exists() {
                        fs::remove_file(p)?
                    }
                }
            }
        }
        "swappiness" | "cache_pressure" => {
            let s = "/proc/sys/vm/swappiness";
            let c = "/proc/sys/vm/vfs_cache_pressure";
            fs::write(if k == "swappiness" { s } else { c }, v)?;
            fs::write(
                "/etc/sysctl.d/91-harbor-memory.conf",
                format!(
                    "vm.swappiness = {}\nvm.vfs_cache_pressure = {}\n",
                    fs::read_to_string(s)?.trim(),
                    fs::read_to_string(c)?.trim()
                ),
            )?
        }
        _ => unreachable!(),
    }
    println!("ok {k}");
    Ok(())
}
fn main() -> Result {
    let mut values = parse(std::env::args().skip(1))?;
    if unsafe { libc::geteuid() } != 0 {
        return Err("Administrator authentication required".into());
    }
    if values.get("tools").is_some_and(|v| v != "remove") {
        change("tools", &values.remove("tools").unwrap())?
    }
    for k in [
        "zram",
        "file",
        "zswap",
        "swappiness",
        "cache_pressure",
        "tools",
    ] {
        if let Some(v) = values.get(k) {
            change(k, v)?
        }
    }
    Ok(())
}
#[test]
fn validate() {
    for invalid in [
        "file=0",
        "file=65",
        "tools=other",
        "zswap=true",
        "zram=99:other",
        "cache_pressure=0",
        "swappiness=201",
        "zram=151:lz4",
    ] {
        assert!(parse([invalid.to_string()].into_iter()).is_err())
    }
    assert!(
        parse(
            ["zram=100:lz4", "file=4", "swappiness=100"]
                .into_iter()
                .map(String::from)
        )
        .is_ok()
    )
}

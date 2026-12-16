//! Long-lived, unprivileged /proc sampler. One request and one JSON snapshot
//! per line on private pipes. No process arguments or counters go to disk.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, Write},
    path::Path,
    time::Instant,
};

fn read(path: &Path, name: &str) -> String {
    String::from_utf8_lossy(&fs::read(path.join(name)).unwrap_or_default()).into_owned()
}
fn field(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|s| s.strip_prefix(key)?.split_whitespace().next()?.parse().ok())
}

#[derive(Default)]
struct Counters {
    start: u64,
    ticks: u64,
    io: Option<u64>,
}
fn stat(text: &str) -> Option<Value> {
    let (pid, rest) = text.split_once('(')?;
    let (comm, tail) = rest.rsplit_once(") ")?;
    let words: Vec<_> = tail.split_whitespace().collect();
    let n = |i: usize| words.get(i)?.parse::<u64>().ok();
    Some(json!([
        pid.trim().parse::<u32>().ok()?,
        comm,
        words.first()?,
        n(1)?,
        n(6)?,
        n(11)?,
        n(12)?,
        words.get(16)?.parse::<i32>().ok()?,
        n(17)?,
        n(19)?,
        n(21)?
    ]))
}
fn rates(
    current: &Counters,
    previous: Option<&Counters>,
    dt: f64,
    hz: f64,
    cores: f64,
) -> (u64, f64, f64, u64, f64) {
    let Some(prev) = previous.filter(|p| p.start == current.start && dt > 0.) else {
        return (0, 0., 0., 0, 0.);
    };
    let ticks = current.ticks.saturating_sub(prev.ticks);
    let seconds = ticks as f64 / hz;
    let bytes = current
        .io
        .zip(prev.io)
        .map(|(a, b)| a.saturating_sub(b))
        .unwrap_or_default();
    (
        ticks,
        seconds,
        100. * seconds / dt / cores,
        bytes,
        bytes as f64 / dt,
    )
}
#[derive(Default)]
struct Sampler {
    prev: HashMap<u32, Counters>,
    last: Option<Instant>,
}
impl Sampler {
    fn sample(&mut self) -> io::Result<Vec<Value>> {
        let mut rows = Vec::new();
        let dt = self
            .last
            .replace(Instant::now())
            .map(|i| i.elapsed().as_secs_f64())
            .unwrap_or_default();
        let old = std::mem::take(&mut self.prev);
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        let cores = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }.max(1) as f64;
        let user = unsafe { libc::getuid() } as u64;
        for entry in fs::read_dir("/proc")?.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let dir = entry.path();
            let Some(meta) = stat(&read(&dir, "stat")) else {
                continue;
            };
            let status = read(&dir, "status");
            let uid = field(&status, "Uid:");
            let private = (field(&status, "RssAnon:").unwrap_or_default()
                + field(&status, "RssShmem:").unwrap_or_default())
                * 1024;
            let io = if uid == Some(user) {
                let text = read(&dir, "io");
                field(&text, "read_bytes:")
                    .zip(field(&text, "write_bytes:"))
                    .map(|(a, b)| a.saturating_add(b))
            } else {
                None
            };
            let current = Counters {
                start: meta[9].as_u64().unwrap(),
                ticks: meta[5].as_u64().unwrap() + meta[6].as_u64().unwrap(),
                io,
            };
            let usage = rates(&current, old.get(&pid), dt, hz, cores);
            let argv = read(&dir, "cmdline");
            let argv = argv.trim_end_matches('\0');
            let args = if argv.is_empty() {
                vec![]
            } else {
                argv.split('\0').collect()
            };
            let exe = fs::read_link(dir.join("exe")).unwrap_or_default();
            let group = read(&dir, "cgroup");
            self.prev.insert(pid, current);
            rows.push(json!([
                meta,
                uid,
                private,
                io,
                args,
                exe.to_string_lossy(),
                group,
                usage
            ]));
        }
        Ok(rows)
    }
}
fn main() -> io::Result<()> {
    let mut sampler = Sampler::default();
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        if line? != "sample" {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        serde_json::to_writer(&mut out, &sampler.sample()?)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_fields() {
        let value = stat("123 (a) (b) S 42 0 0 0 0 0 0 0 0 0 10 2 0 0 0 -5 4 0 202 0 503").unwrap();
        assert_eq!(
            value,
            json!([123, "a) (b", "S", 42, 0, 10, 2, -5, 4, 202, 503])
        );
        assert_eq!(
            field("Name: RssAnon: 1337\nRssAnon: 12 kB", "RssAnon:"),
            Some(12)
        );
        assert!(stat("broken").is_none());
    }
    #[test]
    fn counters() {
        let mut a = Counters {
            start: 3,
            ticks: 50,
            io: Some(10),
        };
        let b = Counters {
            start: 3,
            ticks: 100,
            io: Some(80),
        };
        assert_eq!(rates(&b, Some(&a), 1., 100., 2.), (50, 0.5, 25., 70, 70.));
        a.start = 4;
        assert_eq!(rates(&b, Some(&a), 1., 100., 2.), (0, 0., 0., 0, 0.));
    }
    #[test]
    fn self_in_snapshot() {
        let rows = Sampler::default().sample().unwrap();
        assert!(
            rows.iter()
                .any(|r| r[0][0] == std::process::id() && r[0][9].as_u64().unwrap() > 0)
        );
    }
}

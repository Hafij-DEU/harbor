//! DNS servers of the active connection (NetworkManager).

use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

use crate::native::{exec, run, stream, Output};

/// The main active connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub uuid: String,
    pub name: String,
    pub device: String,
}

pub fn active_connection() -> Option<Connection> {
    let o = run(
        &[
            "nmcli",
            "-t",
            "-f",
            "UUID,NAME,TYPE,DEVICE",
            "connection",
            "show",
            "--active",
        ],
        30,
    );
    if o.ok() {
        parse_active(&o.out)
    } else {
        None
    }
}

fn parse_active(text: &str) -> Option<Connection> {
    text.lines().find_map(|line| {
        let f = split_escaped(line);
        let [uuid, name, kind, device, ..] = f.as_slice() else {
            return None;
        };
        let real = !matches!(kind.as_str(), "loopback" | "bridge" | "tun") && !device.is_empty();
        real.then(|| Connection {
            uuid: uuid.clone(),
            name: name.clone(),
            device: device.clone(),
        })
    })
}

/// nmcli's `-t` fields: separated by ":", with "\:" inside a value.
fn split_escaped(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ':' => fields.push(String::new()),
            '\\' => fields.last_mut().unwrap().extend(chars.next()),
            c => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

/// The servers in use now, each once.
pub fn current() -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for line in run(&["resolvectl", "dns"], 10).out.lines() {
        let servers = line.split_once(':').map_or("", |(_, s)| s);
        for server in servers.split_whitespace() {
            if !seen.iter().any(|s| s == server) {
                seen.push(server.to_owned());
            }
        }
    }
    seen
}

/// Middle reply time of three questions in ms; `None` when there is no answer.
pub fn latency(server: &str) -> Option<f64> {
    let address: Ipv4Addr = server.parse().ok()?;
    let mut times: Vec<f64> = (0..3u16)
        .filter_map(|i| {
            let id = 0x4700 + i;
            let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
            socket
                .set_read_timeout(Some(Duration::from_millis(1500)))
                .ok()?;
            socket.connect((address, 53)).ok()?;
            let start = Instant::now();
            socket.send(&question("example.com", id)).ok()?;
            let mut reply = [0u8; 512];
            let n = socket.recv(&mut reply).ok()?;
            answers(&reply[..n], id).then(|| start.elapsed().as_secs_f64() * 1000.0)
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times.get(times.len() / 2).copied()
}

/// A DNS question for the A record of `name`.
fn question(name: &str, id: u16) -> Vec<u8> {
    let mut packet = Vec::new();
    for word in [id, 0x0100, 1, 0, 0, 0] {
        packet.extend(word.to_be_bytes());
    }
    for part in name.split('.') {
        packet.push(part.len() as u8);
        packet.extend(part.as_bytes());
    }
    packet.extend([0, 0, 1, 0, 1]);
    packet
}

/// Is this a good reply with at least one answer?
fn answers(reply: &[u8], id: u16) -> bool {
    if reply.len() < 12 {
        return false;
    }
    let word = |at: usize| u16::from_be_bytes([reply[at], reply[at + 1]]);
    word(0) == id && word(2) & 0x8000 != 0 && word(2) & 0x000F == 0 && word(6) > 0
}

/// Use `servers` for the connection (none: automatic) and reconnect.
pub fn set(uuid: &str, servers: &[String]) -> Result<(), String> {
    if servers.iter().any(|s| s.parse::<Ipv4Addr>().is_err()) {
        return Err("not an IPv4 address".to_owned());
    }
    if active_connection().is_none_or(|c| c.uuid != uuid) {
        return Err("the active connection changed; reopen the page".to_owned());
    }
    let list = servers.join(" ");
    let ignore = if servers.is_empty() { "no" } else { "yes" };
    let modify = [
        "nmcli",
        "connection",
        "modify",
        uuid,
        "ipv4.dns",
        &list,
        "ipv4.ignore-auto-dns",
        ignore,
    ];
    for argv in [&modify[..], &["nmcli", "connection", "up", uuid]] {
        let mut text = String::new();
        let code = stream(exec::command(argv), |line| {
            text += line;
            text.push('\n');
        });
        if code != 0 {
            return Err(text.trim().to_owned());
        }
    }
    Ok(())
}

pub fn flush() -> Output {
    run(&["resolvectl", "flush-caches"], 30)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_connection_skips_virtual_ones_and_unescapes_names() {
        let text =
            "u0:lo:loopback:lo\nu1:docker0:bridge:docker0\nu2:Home\\: 5G:802-11-wireless:wlp1s0\n";
        let c = parse_active(text).unwrap();
        assert_eq!(
            (c.uuid.as_str(), c.name.as_str(), c.device.as_str()),
            ("u2", "Home: 5G", "wlp1s0")
        );
        assert_eq!(parse_active("u0:lo:loopback:lo\n"), None);
    }

    #[test]
    fn dns_packets() {
        let q = question("example.com", 0x4700);
        assert_eq!(q.len(), 12 + 13 + 4);
        assert_eq!(&q[..3], &[0x47, 0x00, 0x01]);
        let mut reply = [0u8; 12];
        reply[..8].copy_from_slice(&[0x47, 0, 0x81, 0x80, 0, 1, 0, 1]);
        assert!(answers(&reply, 0x4700));
        assert!(!answers(&reply, 0x4701));
        reply[3] = 0x83; // name not found
        assert!(!answers(&reply, 0x4700));
    }
}

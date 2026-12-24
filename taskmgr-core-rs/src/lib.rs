//! Native Rust `/proc` scanner for Harbor Task Manager.
//!
//! Exposed as a C ABI (`cdylib`) loaded by `harbor.taskmgr_proc` via `ctypes`.
//! Zero external crates so builds stay fast and self-contained.

use std::ffi::{CStr, CString};
use std::fmt::Write as _;
use std::fs;
use std::os::raw::c_char;
use std::path::Path;

fn escape_json(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct ParsedStat {
    pid: i32,
    comm: String,
    state: char,
    ppid: i32,
    flags: u64,
    utime: u64,
    stime: u64,
    nice: i32,
    threads: i32,
    start: u64,
    vsize: u64,
    rss: i64,
}

fn parse_stat_bytes(data: &[u8]) -> Option<ParsedStat> {
    let s = String::from_utf8_lossy(data);
    let lp = s.find('(')?;
    let rp = s.rfind(')')?;
    if rp <= lp {
        return None;
    }
    let pid: i32 = s[..lp].trim().parse().ok()?;
    let comm = s[lp + 1..rp].to_string();
    let rest: Vec<&str> = s[rp + 1..].split_whitespace().collect();
    if rest.len() < 22 {
        return None;
    }
    let state = rest[0].chars().next().unwrap_or('?');
    let ppid: i32 = rest[1].parse().ok()?;
    let flags: u64 = rest[6].parse().ok()?;
    let utime: u64 = rest[11].parse().ok()?;
    let stime: u64 = rest[12].parse().ok()?;
    let nice: i32 = rest[16].parse().ok()?;
    let threads: i32 = rest[17].parse().ok()?;
    let start: u64 = rest[19].parse().ok()?;
    let vsize: u64 = rest[20].parse().ok()?;
    let rss: i64 = rest[21].parse().ok()?;
    Some(ParsedStat {
        pid,
        comm,
        state,
        ppid,
        flags,
        utime,
        stime,
        nice,
        threads,
        start,
        vsize,
        rss,
    })
}

fn parse_kb_field(text: &str, key: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            if let Some(tok) = rest.split_whitespace().next() {
                if let Ok(kb) = tok.parse::<u64>() {
                    return Some(kb * 1024);
                }
            }
        }
    }
    None
}

fn parse_status(data: &[u8]) -> (i32, u64, u64) {
    let text = String::from_utf8_lossy(data);
    let mut uid: i32 = -1;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            if let Some(tok) = rest.split_whitespace().next() {
                if let Ok(v) = tok.parse::<i32>() {
                    uid = v;
                }
            }
            break;
        }
    }
    let anon = parse_kb_field(&text, "RssAnon:");
    let rss = parse_kb_field(&text, "VmRSS:");
    let shmem = parse_kb_field(&text, "RssShmem:").unwrap_or(0);
    let private = anon.map(|a| a + shmem).or(rss).unwrap_or(0);
    (uid, private, parse_kb_field(&text, "VmSwap:").unwrap_or(0))
}

fn parse_io_total(data: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(data);
    let mut r = 0u64;
    let mut w = 0u64;
    let mut seen = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("read_bytes:") {
            if let Ok(v) = rest.trim().parse::<u64>() {
                r = v;
                seen = true;
            }
        } else if let Some(rest) = line.strip_prefix("write_bytes:") {
            if let Ok(v) = rest.trim().parse::<u64>() {
                w = v;
                seen = true;
            }
        }
    }
    if seen { Some(r + w) } else { None }
}

/// Scan `/proc` (or a custom root) and return a JSON array of process stat records:
/// `[{"pid":..,"comm":..,"state":..,"ppid":..,"pgrp":..,"utime":..,"stime":..,"nice":..,"threads":..,"start":..,"vsize":..,"rss":..,"uid":..,"private":..,"swap":..,"io":..}, ...]`
///
/// Caller must free the returned pointer with `harbor_tm_free_string`.
#[no_mangle]
pub extern "C" fn harbor_tm_scan_procs(root: *const c_char, my_uid: i32) -> *mut c_char {
    let root_str = if root.is_null() {
        "/proc"
    } else {
        match unsafe { CStr::from_ptr(root) }.to_str() {
            Ok(s) if !s.is_empty() => s,
            _ => "/proc",
        }
    };
    let root_path = Path::new(root_str);
    let mut out = String::with_capacity(65536);
    out.push('[');
    let mut first = true;

    if let Ok(entries) = fs::read_dir(root_path) {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(name_str) = fname.to_str() else {
                continue;
            };
            if !name_str.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let pdir = entry.path();
            let Ok(stat_bytes) = fs::read(pdir.join("stat")) else {
                continue;
            };
            let Some(st) = parse_stat_bytes(&stat_bytes) else {
                continue;
            };
            let (uid, private, swap) = if st.vsize == 0 {
                (0, 0, 0)
            } else if let Ok(sbytes) = fs::read(pdir.join("status")) {
                parse_status(&sbytes)
            } else {
                (-1, 0, 0)
            };
            let io_val: i64 = if st.vsize > 0 && uid == my_uid {
                fs::read(pdir.join("io"))
                    .ok()
                    .and_then(|b| parse_io_total(&b))
                    .map(|v| v as i64)
                    .unwrap_or(-1)
            } else {
                -1
            };

            if !first {
                out.push(',');
            }
            first = false;
            out.push_str("{\"pid\":");
            let _ = write!(out, "{}", st.pid);
            out.push_str(",\"comm\":");
            escape_json(&st.comm, &mut out);
            out.push_str(",\"state\":");
            let mut sb = [0u8; 4];
            escape_json(st.state.encode_utf8(&mut sb), &mut out);
            let _ = write!(
                out,
                ",\"ppid\":{},\"flags\":{},\"utime\":{},\"stime\":{},\"nice\":{},\"threads\":{},\"start\":{},\"vsize\":{},\"rss\":{},\"uid\":{},\"private\":{},\"swap\":{},\"io\":{}}}",
                st.ppid, st.flags, st.utime, st.stime, st.nice, st.threads, st.start, st.vsize, st.rss, uid, private, swap, io_val
            );
        }
    }
    out.push(']');
    match CString::new(out) {
        Ok(c) => c.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn harbor_tm_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_memory_and_swap_are_counted() {
        let s = b"Name:\tx\nUid:\t7 7 7 7\nVmRSS:\t900 kB\nRssAnon:\t100 kB\nRssFile:\t750 kB\nRssShmem:\t50 kB\nVmSwap:\t30 kB\n";
        assert_eq!(parse_status(s), (7, 150 * 1024, 30 * 1024));
        assert_eq!(parse_status(b"Uid:\t7\nVmRSS:\t9 kB\n"), (7, 9 * 1024, 0));
    }
}

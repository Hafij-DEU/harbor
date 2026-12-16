//! Native Rust hot-path filesystem engine for Harbor Files.
//!
//! Zero-dependency C ABI loaded via Python `ctypes`:
//! - `hb_tree_size`: multi-threaded recursive byte/file/folder counting
//! - `hb_dir_size`: multi-threaded same-filesystem recursive size with time/entry budgets
//! - `hb_space_scan`: multi-threaded child size breakdown for "What's using space"
//! - `hb_search_walk`: fast recursive case-insensitive substring & glob search
//! - `hb_copy_file`: zero-copy Linux `copy_file_range` (with 2 MiB buffer fallback),
//!   live progress, pause, and cancel support

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

type CancelCb = Option<extern "C" fn() -> i32>;
type PauseCb = Option<extern "C" fn() -> i32>;
type ProgressCb = Option<extern "C" fn(u64)>;
type EmitCb = Option<extern "C" fn(*const u8, usize, *mut std::ffi::c_void) -> i32>;
type SpaceEmitCb = Option<
    extern "C" fn(
        *const u8, // name_ptr
        usize,     // name_len
        *const u8, // path_ptr
        usize,     // path_len
        i32,       // is_dir
        u64,       // size
        i32,       // complete
        *mut std::ffi::c_void,
    ),
>;

extern "C" {
    fn copy_file_range(
        fd_in: i32,
        off_in: *mut i64,
        fd_out: i32,
        off_out: *mut i64,
        len: usize,
        flags: u32,
    ) -> isize;
}

#[inline]
fn is_cancelled(cb: CancelCb) -> bool {
    match cb {
        Some(f) => f() != 0,
        None => false,
    }
}

unsafe fn path_from_raw(ptr: *const u8, len: usize) -> Option<PathBuf> {
    if ptr.is_null() || len == 0 {
        return None;
    }
    let bytes = slice::from_raw_parts(ptr, len);
    Some(PathBuf::from(OsStr::from_bytes(bytes)))
}

fn worker_count(tasks: usize) -> usize {
    let cores = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(8);
    tasks.min(cores).max(1)
}

fn walk_tree_subtree(root: PathBuf, stop: &AtomicBool) -> (u64, u64, u64) {
    let (mut size, mut files, mut folders) = (0u64, 0u64, 0u64);
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                folders += 1;
                stack.push(entry.path());
            } else {
                files += 1;
                if let Ok(m) = entry.metadata() {
                    size = size.saturating_add(m.len());
                }
            }
        }
    }
    (size, files, folders)
}

/// Multi-threaded recursive (bytes, files, folders) below `path`, never following symlinks.
#[no_mangle]
pub unsafe extern "C" fn hb_tree_size(
    path_ptr: *const u8,
    path_len: usize,
    cancel_cb: CancelCb,
    out_bytes: *mut u64,
    out_files: *mut u64,
    out_folders: *mut u64,
) -> i32 {
    if out_bytes.is_null() || out_files.is_null() || out_folders.is_null() {
        return -1;
    }
    *out_bytes = 0;
    *out_files = 0;
    *out_folders = 0;

    let Some(root) = path_from_raw(path_ptr, path_len) else {
        return 0;
    };
    let meta = match fs::symlink_metadata(&root) {
        Ok(m) => m,
        Err(_) => return 0,
    };
    if !meta.file_type().is_dir() {
        *out_bytes = meta.len();
        *out_files = 1;
        return 0;
    }

    let mut top_size: u64 = 0;
    let mut top_files: u64 = 0;
    let mut subdirs: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            if is_cancelled(cancel_cb) {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                subdirs.push(entry.path());
            } else {
                top_files += 1;
                if let Ok(m) = entry.metadata() {
                    top_size = top_size.saturating_add(m.len());
                }
            }
        }
    }

    let top_folders = subdirs.len() as u64;
    if subdirs.is_empty() || is_cancelled(cancel_cb) {
        *out_bytes = top_size;
        *out_files = top_files;
        *out_folders = top_folders;
        return 0;
    }

    let total_bytes = AtomicU64::new(top_size);
    let total_files = AtomicU64::new(top_files);
    let total_folders = AtomicU64::new(top_folders);
    let next_idx = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let n_threads = worker_count(subdirs.len());

    thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= subdirs.len() {
                    break;
                }
                let (b, f, d) = walk_tree_subtree(subdirs[i].clone(), &stop);
                total_bytes.fetch_add(b, Ordering::Relaxed);
                total_files.fetch_add(f, Ordering::Relaxed);
                total_folders.fetch_add(d, Ordering::Relaxed);
            });
        }
        // Main thread polls cancel_cb cleanly (safe for Python GIL callbacks!)
        if cancel_cb.is_some() {
            while next_idx.load(Ordering::Relaxed) < subdirs.len() {
                if is_cancelled(cancel_cb) {
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    });

    *out_bytes = total_bytes.load(Ordering::Relaxed);
    *out_files = total_files.load(Ordering::Relaxed);
    *out_folders = total_folders.load(Ordering::Relaxed);
    0
}

fn dir_size_internal(
    root: PathBuf,
    cancel_cb: CancelCb,
    budget: Option<Duration>,
    max_entries: u64,
) -> Option<(u64, bool)> {
    let root_meta = fs::symlink_metadata(&root).ok()?;
    let root_dev = root_meta.dev();
    let start = Instant::now();

    let mut top_bytes: u64 = 0;
    let mut top_count: u64 = 0;
    let mut subdirs: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            top_count += 1;
            let Ok(m) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if m.file_type().is_dir() {
                if m.dev() == root_dev {
                    subdirs.push(entry.path());
                }
            } else {
                top_bytes = top_bytes.saturating_add(m.len());
            }
        }
    }

    if is_cancelled(cancel_cb) {
        return None;
    }
    if (max_entries > 0 && top_count > max_entries)
        || budget.map_or(false, |b| start.elapsed() > b)
    {
        return Some((top_bytes, false));
    }
    if subdirs.is_empty() {
        return Some((top_bytes, true));
    }

    let total_bytes = AtomicU64::new(top_bytes);
    let total_count = AtomicU64::new(top_count);
    let next_idx = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let cancelled_flag = AtomicBool::new(false);
    let truncated = AtomicBool::new(false);
    let n_threads = worker_count(subdirs.len());

    thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= subdirs.len() {
                    break;
                }
                let mut stack = vec![subdirs[i].clone()];
                let mut local_bytes: u64 = 0;
                let mut local_count: u64 = 0;
                while let Some(dir) = stack.pop() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(entries) = fs::read_dir(&dir) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        local_count += 1;
                        let Ok(m) = fs::symlink_metadata(entry.path()) else {
                            continue;
                        };
                        if m.file_type().is_dir() {
                            if m.dev() == root_dev {
                                stack.push(entry.path());
                            }
                        } else {
                            local_bytes = local_bytes.saturating_add(m.len());
                        }
                    }
                    if local_count >= 512 {
                        let cur = total_count.fetch_add(local_count, Ordering::Relaxed) + local_count;
                        local_count = 0;
                        if (max_entries > 0 && cur > max_entries)
                            || budget.map_or(false, |b| start.elapsed() > b)
                        {
                            truncated.store(true, Ordering::Relaxed);
                            stop.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
                total_bytes.fetch_add(local_bytes, Ordering::Relaxed);
                if local_count > 0 {
                    let cur = total_count.fetch_add(local_count, Ordering::Relaxed) + local_count;
                    if (max_entries > 0 && cur > max_entries)
                        || budget.map_or(false, |b| start.elapsed() > b)
                    {
                        truncated.store(true, Ordering::Relaxed);
                        stop.store(true, Ordering::Relaxed);
                    }
                }
            });
        }

        if cancel_cb.is_some() || budget.is_some() {
            while next_idx.load(Ordering::Relaxed) < subdirs.len() && !stop.load(Ordering::Relaxed) {
                if is_cancelled(cancel_cb) {
                    cancelled_flag.store(true, Ordering::Relaxed);
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                if budget.map_or(false, |b| start.elapsed() > b) {
                    truncated.store(true, Ordering::Relaxed);
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
        }
    });

    if cancelled_flag.load(Ordering::Relaxed) || is_cancelled(cancel_cb) {
        return None;
    }
    Some((total_bytes.load(Ordering::Relaxed), !truncated.load(Ordering::Relaxed)))
}

/// Multi-threaded recursive directory size staying on the same filesystem (`st_dev`),
/// with optional time budget (ms) and max_entries cap.
/// Returns 0 on success (complete=1 or 0), -1 on lstat error or cancellation.
#[no_mangle]
pub unsafe extern "C" fn hb_dir_size(
    path_ptr: *const u8,
    path_len: usize,
    cancel_cb: CancelCb,
    budget_ms: u64,
    max_entries: u64,
    out_bytes: *mut u64,
    out_complete: *mut i32,
) -> i32 {
    if out_bytes.is_null() || out_complete.is_null() {
        return -1;
    }
    *out_bytes = 0;
    *out_complete = 0;

    let Some(root) = path_from_raw(path_ptr, path_len) else {
        return -1;
    };
    let budget = if budget_ms > 0 {
        Some(Duration::from_millis(budget_ms))
    } else {
        None
    };

    match dir_size_internal(root, cancel_cb, budget, max_entries) {
        Some((bytes, complete)) => {
            *out_bytes = bytes;
            *out_complete = if complete { 1 } else { 0 };
            0
        }
        None => -1,
    }
}

/// Multi-threaded child space breakdown for "What's using space".
/// Walks all child directories in parallel across CPU cores, sorts biggest-first,
/// and emits each child via `emit_cb`.
#[no_mangle]
pub unsafe extern "C" fn hb_space_scan(
    folder_ptr: *const u8,
    folder_len: usize,
    budget_ms: u64,
    cancel_cb: CancelCb,
    emit_cb: SpaceEmitCb,
    user_data: *mut std::ffi::c_void,
) -> i32 {
    let (Some(root), Some(emit)) = (path_from_raw(folder_ptr, folder_len), emit_cb) else {
        return -1;
    };
    let Ok(rd) = fs::read_dir(&root) else {
        return 0;
    };

    let start = Instant::now();
    let total_budget = if budget_ms > 0 {
        Some(Duration::from_millis(budget_ms))
    } else {
        None
    };

    let mut items: Vec<(String, PathBuf, bool, u64)> = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        let Ok(m) = fs::symlink_metadata(&p) else {
            continue;
        };
        let name = ent.file_name().to_string_lossy().to_string();
        let is_dir = m.file_type().is_dir();
        let sz = if is_dir { 0 } else { m.len() };
        items.push((name, p, is_dir, sz));
    }

    if items.is_empty() || is_cancelled(cancel_cb) {
        return 0;
    }

    let results: Vec<std::sync::Mutex<Option<(String, PathBuf, bool, u64, bool)>>> =
        (0..items.len()).map(|_| std::sync::Mutex::new(None)).collect();
    let next_idx = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let n_threads = worker_count(items.len());

    thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let (ref name, ref path, is_dir, file_sz) = items[i];
                if !is_dir {
                    *results[i].lock().unwrap() = Some((name.clone(), path.clone(), false, file_sz, true));
                    continue;
                }
                let rem = total_budget.map(|b| b.saturating_sub(start.elapsed()).max(Duration::from_millis(500)));
                if let Some((sz, comp)) = dir_size_internal(path.clone(), None, rem, 300_000) {
                    *results[i].lock().unwrap() = Some((name.clone(), path.clone(), true, sz, comp));
                }
            });
        }
        if cancel_cb.is_some() {
            while next_idx.load(Ordering::Relaxed) < items.len() {
                if is_cancelled(cancel_cb) {
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    });

    if stop.load(Ordering::Relaxed) || is_cancelled(cancel_cb) {
        return 0;
    }

    let mut rows: Vec<(String, PathBuf, bool, u64, bool)> = results
        .into_iter()
        .filter_map(|m| m.into_inner().ok().flatten())
        .collect();
    rows.sort_unstable_by(|a, b| b.3.cmp(&a.3));

    for (name, path, is_dir, size, complete) in rows {
        let nb = name.as_bytes();
        let pb = path.as_os_str().as_bytes();
        emit(
            nb.as_ptr(),
            nb.len(),
            pb.as_ptr(),
            pb.len(),
            if is_dir { 1 } else { 0 },
            size,
            if complete { 1 } else { 0 },
            user_data,
        );
    }
    0
}

enum Matcher {
    Empty,
    Glob(Vec<char>),
    Words(Vec<String>),
}

impl Matcher {
    fn new(query: &str) -> Self {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Matcher::Empty;
        }
        if q.contains('*') || q.contains('?') || q.contains('[') {
            Matcher::Glob(q.chars().collect())
        } else {
            let words = q.split_whitespace().map(|s| s.to_string()).collect();
            Matcher::Words(words)
        }
    }

    fn matches(&self, name: &str) -> bool {
        match self {
            Matcher::Empty => false,
            Matcher::Words(words) => {
                let low = name.to_lowercase();
                words.iter().all(|w| low.contains(w.as_str()))
            }
            Matcher::Glob(pat) => {
                let text: Vec<char> = name.to_lowercase().chars().collect();
                glob_match(pat, &text)
            }
        }
    }
}

fn glob_match(pat: &[char], text: &[char]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None::<usize>, 0usize);

    while ti < text.len() {
        if pi < pat.len() && pat[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if pi < pat.len() && pat[pi] == '?' {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == '[' {
            if let Some((end, matched)) = match_bracket(&pat[pi + 1..], text[ti]) {
                if matched {
                    pi = pi + 1 + end + 1;
                    ti += 1;
                    continue;
                }
            }
            if let Some(sp) = star_pi {
                pi = sp + 1;
                star_ti += 1;
                ti = star_ti;
            } else {
                return false;
            }
        } else if pi < pat.len() && pat[pi] == text[ti] {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == '*' {
        pi += 1;
    }
    pi == pat.len()
}

fn match_bracket(slice: &[char], ch: char) -> Option<(usize, bool)> {
    let mut i = 0;
    let negate = if i < slice.len() && (slice[i] == '!' || slice[i] == '^') {
        i += 1;
        true
    } else {
        false
    };
    let mut matched = false;
    let start = i;
    while i < slice.len() {
        if slice[i] == ']' && i > start {
            return Some((i, if negate { !matched } else { matched }));
        }
        if i + 2 < slice.len() && slice[i + 1] == '-' && slice[i + 2] != ']' {
            if ch >= slice[i] && ch <= slice[i + 2] {
                matched = true;
            }
            i += 3;
        } else {
            if ch == slice[i] {
                matched = true;
            }
            i += 1;
        }
    }
    None
}

/// Recursive case-insensitive search below `root` (no symlink following).
#[no_mangle]
pub unsafe extern "C" fn hb_search_walk(
    root_ptr: *const u8,
    root_len: usize,
    query_ptr: *const u8,
    query_len: usize,
    show_hidden: i32,
    limit: u64,
    cancel_cb: CancelCb,
    emit_cb: EmitCb,
    user_data: *mut std::ffi::c_void,
) -> i32 {
    let Some(root) = path_from_raw(root_ptr, root_len) else {
        return 0;
    };
    let Some(emit) = emit_cb else {
        return 0;
    };
    if query_ptr.is_null() || query_len == 0 {
        return 0;
    }
    let query_str = String::from_utf8_lossy(slice::from_raw_parts(query_ptr, query_len));
    let matcher = Matcher::new(&query_str);
    if matches!(matcher, Matcher::Empty) {
        return 0;
    }

    let show_hidden = show_hidden != 0;
    let mut stack = vec![root];
    let mut found: u64 = 0;

    while let Some(folder) = stack.pop() {
        if is_cancelled(cancel_cb) {
            return 0;
        }
        let entries = match fs::read_dir(&folder) {
            Ok(it) => it,
            Err(_) => continue,
        };
        let mut subdirs: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            if is_cancelled(cancel_cb) {
                return 0;
            }
            let os_name = entry.file_name();
            let name_bytes = os_name.as_bytes();
            if !show_hidden && name_bytes.first() == Some(&b'.') {
                continue;
            }
            let name_str = os_name.to_string_lossy();
            let path = entry.path();
            if matcher.matches(&name_str) {
                let pb = path.as_os_str().as_bytes();
                if emit(pb.as_ptr(), pb.len(), user_data) != 0 {
                    return 0;
                }
                found += 1;
                if limit > 0 && found >= limit {
                    return 0;
                }
            }
            if let Ok(ft) = entry.file_type() {
                if ft.is_dir() {
                    subdirs.push(path);
                }
            }
        }
        subdirs.sort_unstable_by(|a, b| b.cmp(a));
        stack.extend(subdirs);
    }
    0
}

/// Zero-copy Linux `copy_file_range` (4 MiB chunks) with seamless fallback to
/// 2 MiB userspace buffered I/O, live progress, pause, and cancel callbacks.
///
/// Returns: `0` on success, `1` if cancelled, `-1` on I/O error.
#[no_mangle]
pub unsafe extern "C" fn hb_copy_file(
    src_ptr: *const u8,
    src_len: usize,
    dst_ptr: *const u8,
    dst_len: usize,
    overwrite: i32,
    cancel_cb: CancelCb,
    pause_cb: PauseCb,
    progress_cb: ProgressCb,
) -> i32 {
    let (Some(src), Some(dst)) = (path_from_raw(src_ptr, src_len), path_from_raw(dst_ptr, dst_len))
    else {
        return -1;
    };
    let meta = match fs::symlink_metadata(&src) {
        Ok(m) if m.file_type().is_file() => m,
        _ => return -1,
    };

    let mut reader = match File::open(&src) {
        Ok(f) => f,
        Err(_) => return -1,
    };
    let mut opts = OpenOptions::new();
    opts.write(true);
    if overwrite != 0 {
        opts.create(true).truncate(true);
    } else {
        opts.create_new(true);
    }
    let mut writer = match opts.open(&dst) {
        Ok(f) => f,
        Err(_) => return -1,
    };

    let fd_in = reader.as_raw_fd();
    let fd_out = writer.as_raw_fd();
    let mut use_cfr = true;
    let mut buf: Vec<u8> = Vec::new();
    let mut copied: u64 = 0;

    loop {
        if is_cancelled(cancel_cb) {
            drop(writer);
            let _ = fs::remove_file(&dst);
            return 1;
        }
        while pause_cb.map_or(false, |p| p() != 0) {
            if is_cancelled(cancel_cb) {
                drop(writer);
                let _ = fs::remove_file(&dst);
                return 1;
            }
            thread::sleep(Duration::from_millis(40));
        }

        if use_cfr {
            let n = copy_file_range(
                fd_in,
                std::ptr::null_mut(),
                fd_out,
                std::ptr::null_mut(),
                4 * 1024 * 1024,
                0,
            );
            if n == 0 {
                break;
            } else if n > 0 {
                copied = copied.saturating_add(n as u64);
                if let Some(cb) = progress_cb {
                    cb(copied);
                }
                continue;
            } else {
                // Fallback to userspace buffered copy (e.g., EXDEV / EOPNOTSUPP)
                use_cfr = false;
                buf.resize(2 * 1024 * 1024, 0);
            }
        }

        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => {
                drop(writer);
                let _ = fs::remove_file(&dst);
                return -1;
            }
        };
        if writer.write_all(&buf[..n]).is_err() {
            drop(writer);
            let _ = fs::remove_file(&dst);
            return -1;
        }
        copied = copied.saturating_add(n as u64);
        if let Some(cb) = progress_cb {
            cb(copied);
        }
    }

    let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(meta.mode() & 0o7777));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_matcher_words_and_globs() {
        let m = Matcher::new("hello world");
        assert!(m.matches("Hello_World.txt"));
        assert!(!m.matches("Hello.txt"));

        let g = Matcher::new("*.py");
        assert!(g.matches("FILES_CORE.PY"));
        assert!(!g.matches("files.rs"));

        let b = Matcher::new("img_[0-9].png");
        assert!(b.matches("IMG_5.png"));
        assert!(!b.matches("IMG_a.png"));
    }

    #[test]
    fn test_parallel_tree_and_dir_size() {
        let tmp = std::env::temp_dir().join(format!("hb_core_par_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("sub1")).unwrap();
        fs::create_dir_all(tmp.join("sub2")).unwrap();
        fs::write(tmp.join("a.bin"), vec![0u8; 100]).unwrap();
        fs::write(tmp.join("sub1/b.bin"), vec![0u8; 250]).unwrap();
        fs::write(tmp.join("sub2/c.bin"), vec![0u8; 400]).unwrap();

        let p = tmp.as_os_str().as_bytes();
        let (mut b, mut f, mut d) = (0u64, 0u64, 0u64);
        unsafe {
            assert_eq!(hb_tree_size(p.as_ptr(), p.len(), None, &mut b, &mut f, &mut d), 0);
        }
        assert_eq!((b, f, d), (750, 3, 2));

        let (mut db, mut comp) = (0u64, 0i32);
        unsafe {
            assert_eq!(hb_dir_size(p.as_ptr(), p.len(), None, 5000, 10000, &mut db, &mut comp), 0);
        }
        assert_eq!((db, comp), (750, 1));
        let _ = fs::remove_dir_all(&tmp);
    }
}

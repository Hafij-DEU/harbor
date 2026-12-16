//! Native Rust hot-path filesystem engine for Harbor Files.
//!
//! Exposes a zero-dependency C ABI loaded via Python `ctypes` for:
//! - `hb_tree_size`: fast recursive byte/file/folder counting (no symlink following)
//! - `hb_dir_size`: same-filesystem recursive size with time/entry budgets
//! - `hb_search_walk`: fast recursive case-insensitive substring & glob search

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::slice;
use std::time::{Duration, Instant};

type CancelCb = Option<extern "C" fn() -> i32>;
type EmitCb = Option<extern "C" fn(*const u8, usize, *mut std::ffi::c_void) -> i32>;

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

/// Recursive (bytes, files, folders) below `path`, never following symlinks.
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

    let mut size: u64 = 0;
    let mut files: u64 = 0;
    let mut folders: u64 = 0;
    let mut stack = vec![root];

    while let Some(dir) = stack.pop() {
        if is_cancelled(cancel_cb) {
            break;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(it) => it,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let ft = match entry.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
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

    *out_bytes = size;
    *out_files = files;
    *out_folders = folders;
    0
}

/// Recursive directory size staying on the same filesystem (`st_dev`), with
/// optional time budget (ms) and max_entries cap.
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
    let root_meta = match fs::symlink_metadata(&root) {
        Ok(m) => m,
        Err(_) => return -1,
    };
    let root_dev = root_meta.dev();
    let start = Instant::now();
    let budget = if budget_ms > 0 {
        Some(Duration::from_millis(budget_ms))
    } else {
        None
    };

    let mut total: u64 = 0;
    let mut count: u64 = 0;
    let mut stack = vec![root];

    while let Some(dir) = stack.pop() {
        if is_cancelled(cancel_cb) {
            return -1;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(it) => it,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            count += 1;
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.file_type().is_dir() {
                if meta.dev() == root_dev {
                    stack.push(entry.path());
                }
            } else {
                total = total.saturating_add(meta.len());
            }
        }
        if (max_entries > 0 && count > max_entries)
            || budget.map_or(false, |b| start.elapsed() > b)
        {
            *out_bytes = total;
            *out_complete = 0;
            return 0;
        }
    }

    *out_bytes = total;
    *out_complete = 1;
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
/// Calls `emit_cb(path_bytes, path_len, user_data)` for each match up to `limit`.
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
    fn test_tree_and_dir_size_on_temp() {
        let tmp = std::env::temp_dir().join(format!("hb_core_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("sub")).unwrap();
        fs::write(tmp.join("a.bin"), vec![0u8; 123]).unwrap();
        fs::write(tmp.join("sub/b.bin"), vec![0u8; 456]).unwrap();

        let p = tmp.as_os_str().as_bytes();
        let (mut b, mut f, mut d) = (0u64, 0u64, 0u64);
        unsafe {
            assert_eq!(hb_tree_size(p.as_ptr(), p.len(), None, &mut b, &mut f, &mut d), 0);
        }
        assert_eq!((b, f, d), (579, 2, 1));

        let (mut db, mut comp) = (0u64, 0i32);
        unsafe {
            assert_eq!(hb_dir_size(p.as_ptr(), p.len(), None, 5000, 10000, &mut db, &mut comp), 0);
        }
        assert_eq!((db, comp), (579, 1));
        let _ = fs::remove_dir_all(&tmp);
    }
}

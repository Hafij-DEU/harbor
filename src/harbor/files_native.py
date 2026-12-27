"""Reefora Files: optional native Rust core bridge (libharbor_files_core.so).

Uses lock-free atomic flags (ctypes.c_int / ctypes.c_uint64) instead of libffi
Python callbacks during multi-threaded walks and file copies, preventing heap
corruption on Python 3.14 + GTK4.
"""

import ctypes
import os
import threading

_EMIT_CB = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p)
_SPACE_EMIT_CB = ctypes.CFUNCTYPE(
    None,
    ctypes.c_void_p,
    ctypes.c_size_t,
    ctypes.c_void_p,
    ctypes.c_size_t,
    ctypes.c_int,
    ctypes.c_uint64,
    ctypes.c_int,
    ctypes.c_void_p,
)


def _load_lib():
    if os.environ.get("HARBOR_NO_RUST_CORE") == "1":
        return None
    here = os.path.dirname(os.path.abspath(__file__))
    candidates = (
        os.path.join(here, "data", "libharbor_files_core.so"),
        os.path.join(here, "libharbor_files_core.so"),
    )
    for path in candidates:
        if not os.path.isfile(path):
            continue
        try:
            lib = ctypes.CDLL(path)
            lib.hb_tree_size.argtypes = [
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.POINTER(ctypes.c_int),
                ctypes.POINTER(ctypes.c_uint64),
                ctypes.POINTER(ctypes.c_uint64),
                ctypes.POINTER(ctypes.c_uint64),
            ]
            lib.hb_tree_size.restype = ctypes.c_int

            lib.hb_dir_size.argtypes = [
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.POINTER(ctypes.c_int),
                ctypes.c_uint64,
                ctypes.c_uint64,
                ctypes.POINTER(ctypes.c_uint64),
                ctypes.POINTER(ctypes.c_int),
            ]
            lib.hb_dir_size.restype = ctypes.c_int

            lib.hb_search_walk.argtypes = [
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.c_int,
                ctypes.c_uint64,
                ctypes.POINTER(ctypes.c_int),
                ctypes.c_void_p,
                ctypes.c_void_p,
            ]
            lib.hb_search_walk.restype = ctypes.c_int

            lib.hb_copy_file.argtypes = [
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.c_int,
                ctypes.POINTER(ctypes.c_int),
                ctypes.POINTER(ctypes.c_int),
                ctypes.POINTER(ctypes.c_uint64),
            ]
            lib.hb_copy_file.restype = ctypes.c_int

            lib.hb_space_scan.argtypes = [
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.c_uint64,
                ctypes.POINTER(ctypes.c_int),
                ctypes.c_void_p,
                ctypes.c_void_p,
            ]
            lib.hb_space_scan.restype = ctypes.c_int
            return lib
        except OSError:
            continue
    return None


_LIB = _load_lib()


def available():
    """True when the native Rust core library is loaded."""
    return _LIB is not None


def _watch_cancel(check_fn, cancel_flag, done_ev):
    """Poll a Python cancel predicate in pure Python and flip the atomic C int."""
    while not done_ev.wait(0.04):
        try:
            if check_fn():
                cancel_flag.value = 1
                return
        except Exception:
            cancel_flag.value = 1
            return


def tree_size(path, cancel=None):
    """Native Rust implementation of files_core.tree_size; None if unavailable."""
    if _LIB is None:
        return None
    if cancel is not None and cancel.is_set():
        return 0, 0, 0
    pb = os.fsencode(path)
    out_b = ctypes.c_uint64(0)
    out_f = ctypes.c_uint64(0)
    out_d = ctypes.c_uint64(0)
    cflag = ctypes.c_int(0)
    done_ev = threading.Event()
    watcher = None
    if cancel is not None:
        watcher = threading.Thread(
            target=_watch_cancel, args=(cancel.is_set, cflag, done_ev), daemon=True
        )
        watcher.start()
    try:
        rc = _LIB.hb_tree_size(
            pb, len(pb), ctypes.byref(cflag), ctypes.byref(out_b), ctypes.byref(out_f), ctypes.byref(out_d)
        )
    finally:
        done_ev.set()
        if watcher is not None:
            watcher.join(timeout=0.2)
    if rc != 0:
        return None
    return int(out_b.value), int(out_f.value), int(out_d.value)


def dir_size(path, cancelled=None, budget=5.0, max_entries=300000):
    """Native Rust implementation of files_core.dir_size; None if unavailable."""
    if _LIB is None:
        return None
    if cancelled is not None and cancelled():
        return None, False
    pb = os.fsencode(path)
    out_b = ctypes.c_uint64(0)
    out_comp = ctypes.c_int(0)
    cflag = ctypes.c_int(0)
    done_ev = threading.Event()
    watcher = None
    if cancelled is not None:
        watcher = threading.Thread(
            target=_watch_cancel, args=(cancelled, cflag, done_ev), daemon=True
        )
        watcher.start()
    budget_ms = int(max(0.0, float(budget or 0.0)) * 1000.0)
    try:
        rc = _LIB.hb_dir_size(
            pb,
            len(pb),
            ctypes.byref(cflag),
            budget_ms,
            int(max_entries or 0),
            ctypes.byref(out_b),
            ctypes.byref(out_comp),
        )
    finally:
        done_ev.set()
        if watcher is not None:
            watcher.join(timeout=0.2)
    if rc != 0 or cflag.value != 0:
        return None, False
    return int(out_b.value), bool(out_comp.value)


def search_walk(root, query, cancel=None, show_hidden=False, limit=5000):
    """Native Rust implementation of files_core.search_walk; None if unavailable."""
    if _LIB is None:
        return None
    if cancel is not None and cancel.is_set():
        return []
    rb = os.fsencode(root)
    qb = (query or "").encode("utf-8", "surrogateescape")
    if not qb.strip():
        return []
    results = []
    cflag = ctypes.c_int(0)
    done_ev = threading.Event()
    watcher = None
    if cancel is not None:
        watcher = threading.Thread(
            target=_watch_cancel, args=(cancel.is_set, cflag, done_ev), daemon=True
        )
        watcher.start()

    def on_match(ptr, length, _ud):
        raw = ctypes.string_at(ptr, length)
        results.append(os.fsdecode(raw))
        return 0

    emit = _EMIT_CB(on_match)
    try:
        _LIB.hb_search_walk(
            rb,
            len(rb),
            qb,
            len(qb),
            1 if show_hidden else 0,
            int(limit or 0),
            ctypes.byref(cflag),
            ctypes.cast(emit, ctypes.c_void_p),
            None,
        )
    finally:
        done_ev.set()
        if watcher is not None:
            watcher.join(timeout=0.2)
    return results


def copy_file(src, dst, overwrite=False, is_cancelled=None, is_paused=None, on_progress=None):
    """Native Rust zero-copy / 2 MiB buffered file copy using lock-free atomic flags."""
    if _LIB is None:
        return None
    if is_cancelled is not None and is_cancelled():
        return 1
    sb = os.fsencode(src)
    db = os.fsencode(dst)
    cflag = ctypes.c_int(0)
    pflag = ctypes.c_int(0)
    prog_out = ctypes.c_uint64(0)
    done_ev = threading.Event()

    def pump():
        last_prog = 0
        while not done_ev.wait(0.05):
            if is_cancelled is not None and is_cancelled():
                cflag.value = 1
                return
            if is_paused is not None:
                pflag.value = 1 if is_paused() else 0
            if on_progress is not None:
                cur = prog_out.value
                if cur != last_prog:
                    last_prog = cur
                    on_progress(int(cur))

    watcher = None
    if is_cancelled or is_paused or on_progress:
        watcher = threading.Thread(target=pump, daemon=True)
        watcher.start()

    try:
        rc = _LIB.hb_copy_file(
            sb,
            len(sb),
            db,
            len(db),
            1 if overwrite else 0,
            ctypes.byref(cflag),
            ctypes.byref(pflag),
            ctypes.byref(prog_out),
        )
    finally:
        done_ev.set()
        if watcher is not None:
            watcher.join(timeout=0.2)
        if on_progress is not None and prog_out.value > 0:
            on_progress(int(prog_out.value))

    if rc == 0:
        return 0
    if rc == 1:
        return 1
    return None


def space_scan(folder, cancelled=None, budget=20.0):
    """Multi-threaded native Rust child space scan for files_space.scan."""
    if _LIB is None:
        return None
    if cancelled is not None and cancelled():
        return []
    fb = os.fsencode(folder)
    rows = []
    cflag = ctypes.c_int(0)
    done_ev = threading.Event()
    watcher = None
    if cancelled is not None:
        watcher = threading.Thread(
            target=_watch_cancel, args=(cancelled, cflag, done_ev), daemon=True
        )
        watcher.start()

    def on_row(n_ptr, n_len, p_ptr, p_len, is_dir, size, complete, _ud):
        name = os.fsdecode(ctypes.string_at(n_ptr, n_len))
        path = os.fsdecode(ctypes.string_at(p_ptr, p_len))
        rows.append((name, path, bool(is_dir), int(size), bool(complete)))

    emit = _SPACE_EMIT_CB(on_row)
    budget_ms = int(max(0.0, float(budget or 0.0)) * 1000.0)
    try:
        rc = _LIB.hb_space_scan(
            fb,
            len(fb),
            budget_ms,
            ctypes.byref(cflag),
            ctypes.cast(emit, ctypes.c_void_p),
            None,
        )
    finally:
        done_ev.set()
        if watcher is not None:
            watcher.join(timeout=0.2)
    if rc != 0:
        return None
    return rows

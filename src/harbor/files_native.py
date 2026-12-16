"""Harbor Files: optional native Rust core bridge (libharbor_files_core.so).

Accelerates recursive directory traversal (`tree_size`, `dir_size`, `search_walk`)
via `ctypes`, with automatic fallback to pure Python if the shared library is
unavailable or built for a different architecture.
"""

import ctypes
import os

_CANCEL_CB = ctypes.CFUNCTYPE(ctypes.c_int)
_EMIT_CB = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p)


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
                ctypes.c_void_p,
                ctypes.POINTER(ctypes.c_uint64),
                ctypes.POINTER(ctypes.c_uint64),
                ctypes.POINTER(ctypes.c_uint64),
            ]
            lib.hb_tree_size.restype = ctypes.c_int

            lib.hb_dir_size.argtypes = [
                ctypes.c_char_p,
                ctypes.c_size_t,
                ctypes.c_void_p,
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
                ctypes.c_void_p,
                ctypes.c_void_p,
                ctypes.c_void_p,
            ]
            lib.hb_search_walk.restype = ctypes.c_int
            return lib
        except OSError:
            continue
    return None


_LIB = _load_lib()


def available():
    """True when the native Rust core library is loaded."""
    return _LIB is not None


def tree_size(path, cancel=None):
    """Native Rust implementation of files_core.tree_size; None if unavailable."""
    if _LIB is None:
        return None
    pb = os.fsencode(path)
    out_b = ctypes.c_uint64(0)
    out_f = ctypes.c_uint64(0)
    out_d = ctypes.c_uint64(0)
    cb = _CANCEL_CB(lambda: 1 if cancel.is_set() else 0) if cancel is not None else None
    cb_ptr = ctypes.cast(cb, ctypes.c_void_p) if cb is not None else None
    rc = _LIB.hb_tree_size(
        pb, len(pb), cb_ptr, ctypes.byref(out_b), ctypes.byref(out_f), ctypes.byref(out_d)
    )
    if rc != 0:
        return None
    return int(out_b.value), int(out_f.value), int(out_d.value)


def dir_size(path, cancelled=None, budget=5.0, max_entries=300000):
    """Native Rust implementation of files_core.dir_size; None if unavailable."""
    if _LIB is None:
        return None
    pb = os.fsencode(path)
    out_b = ctypes.c_uint64(0)
    out_comp = ctypes.c_int(0)
    cb = _CANCEL_CB(lambda: 1 if cancelled() else 0) if cancelled is not None else None
    cb_ptr = ctypes.cast(cb, ctypes.c_void_p) if cb is not None else None
    budget_ms = int(max(0.0, float(budget or 0.0)) * 1000.0)
    rc = _LIB.hb_dir_size(
        pb,
        len(pb),
        cb_ptr,
        budget_ms,
        int(max_entries or 0),
        ctypes.byref(out_b),
        ctypes.byref(out_comp),
    )
    if rc != 0:
        return None, False
    return int(out_b.value), bool(out_comp.value)


def search_walk(root, query, cancel=None, show_hidden=False, limit=5000):
    """Native Rust implementation of files_core.search_walk; None if unavailable."""
    if _LIB is None:
        return None
    rb = os.fsencode(root)
    qb = (query or "").encode("utf-8", "surrogateescape")
    if not qb.strip():
        return []
    results = []

    def on_match(ptr, length, _ud):
        raw = ctypes.string_at(ptr, length)
        results.append(os.fsdecode(raw))
        return 0

    emit = _EMIT_CB(on_match)
    emit_ptr = ctypes.cast(emit, ctypes.c_void_p)
    cb = _CANCEL_CB(lambda: 1 if cancel.is_set() else 0) if cancel is not None else None
    cb_ptr = ctypes.cast(cb, ctypes.c_void_p) if cb is not None else None
    _LIB.hb_search_walk(
        rb,
        len(rb),
        qb,
        len(qb),
        1 if show_hidden else 0,
        int(limit or 0),
        cb_ptr,
        emit_ptr,
        None,
    )
    return results

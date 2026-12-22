import threading

from harbor import files_core as fc
from harbor import files_native as fn


def test_native_rust_core_loaded():
    assert fn.available()


def test_native_tree_and_dir_size_match_python(tmp_path):
    sub = tmp_path / "sub"
    sub.mkdir()
    (tmp_path / "a.txt").write_bytes(b"a" * 123)
    (sub / "b.txt").write_bytes(b"b" * 456)
    (sub / ".hidden").write_bytes(b"h" * 10)

    r_tree = fn.tree_size(str(tmp_path))
    assert r_tree == (589, 3, 1)

    r_dir = fn.dir_size(str(tmp_path), budget=5.0, max_entries=10000)
    assert r_dir == (589, True)

    # Cancelled dir_size returns (None, False)
    assert fn.dir_size(str(tmp_path), cancelled=lambda: True) == (None, False)


def test_native_search_walk_words_globs_and_hidden(tmp_path):
    sub = tmp_path / "FolderA"
    sub.mkdir()
    (tmp_path / "Report_Final.pdf").write_text("x")
    (sub / "report_draft.txt").write_text("y")
    (sub / ".secret_report.txt").write_text("z")

    hits = list(fc.search_walk(str(tmp_path), "report", show_hidden=False))
    names = sorted(p.rsplit("/", 1)[-1] for p in hits)
    assert names == ["Report_Final.pdf", "report_draft.txt"]

    hits_hidden = list(fc.search_walk(str(tmp_path), "report", show_hidden=True))
    names_h = sorted(p.rsplit("/", 1)[-1] for p in hits_hidden)
    assert names_h == [".secret_report.txt", "Report_Final.pdf", "report_draft.txt"]

    glob_hits = list(fc.search_walk(str(tmp_path), "*.pdf"))
    assert [p.rsplit("/", 1)[-1] for p in glob_hits] == ["Report_Final.pdf"]

    ev = threading.Event()
    ev.set()
    assert list(fc.search_walk(str(tmp_path), "report", cancel=ev)) == []


def test_native_copy_file_progress_and_cancel(tmp_path):
    src = tmp_path / "src.bin"
    dst = tmp_path / "dst.bin"
    payload = b"harbor-rust-io" * 50_000
    src.write_bytes(payload)

    prog = []
    rc = fn.copy_file(str(src), str(dst), overwrite=False, on_progress=prog.append)
    assert rc == 0
    assert dst.read_bytes() == payload
    assert prog and prog[-1] == len(payload)

    # Cancelled copy removes partial destination file
    dst2 = tmp_path / "dst2.bin"
    rc2 = fn.copy_file(str(src), str(dst2), overwrite=True, is_cancelled=lambda: True)
    assert rc2 == 1
    assert not dst2.exists()


def test_native_space_scan_orders_biggest_first(tmp_path):
    big = tmp_path / "big_dir"
    small = tmp_path / "small_dir"
    big.mkdir()
    small.mkdir()
    (big / "huge.bin").write_bytes(b"x" * 2000)
    (small / "tiny.bin").write_bytes(b"y" * 100)
    (tmp_path / "mid.bin").write_bytes(b"z" * 500)

    from harbor import files_space
    rows = files_space.scan(str(tmp_path))
    assert [(r[0], r[2], r[3], r[4]) for r in rows] == [
        ("big_dir", True, 2000, True),
        ("mid.bin", False, 500, True),
        ("small_dir", True, 100, True),
    ]


def test_whats_new_shows_last_4_updates():
    from harbor import files_whats_new as wn
    recent = wn.recent_releases()
    assert len(recent) == 4
    assert recent[0][0] == wn.VERSION
    assert all(kind in ("New", "Improved", "Fixed", "Removed") for r in recent for kind, _ in r[2])


def test_whats_new_tags_last_3_days_from_first_launch():
    from harbor import files_whats_new as wn

    class S(dict):
        def set(self, k, v):
            self[k] = v
    s, day = S(first_launch={"version": "0.0.1", "time": 5}), 86400
    wn.note_launch(s, now=1000)
    assert s["first_launch"] == {"version": wn.VERSION, "time": 1000}
    wn.note_launch(s, now=1000 + day)            # later launches keep the first time
    assert wn.badge_seconds_remaining(1000 + 2 * day) == day
    assert wn.badge_seconds_remaining(1000 + 3 * day) == 0

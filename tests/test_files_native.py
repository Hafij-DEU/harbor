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

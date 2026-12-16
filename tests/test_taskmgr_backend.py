"""Integration between the native sampler, GTK model and saved 0.4.0 settings."""
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
from harbor import taskmgr_backend as backend
from harbor import taskmgr_news as news
from harbor import taskmgr_proc as tp
from harbor import taskmgr_store as store


def test_sampler_and_identity():
    s = backend.Sampler()
    try:
        me = s.sample()[os.getpid()]
        assert me.start == tp.read_start(me.pid)
        assert me.uid == os.getuid() and me.argv and me.mem > 0
        assert me.cpu == 0 and me.disk_delta == 0
        first = s.last
        assert s.sample()[me.pid] is me
        assert s.last > first
        assert me.cpu >= 0 and me.disk >= 0
    finally:
        s.close()


def test_release_and_upgrade(tmp_path):
    path = str(tmp_path / "taskmgr.json")
    store.save_json(path, {"last_seen_version": "0.4.0", "first_launch": {"0.4.0": 1},
                           "hidden_columns": ["mem"], "theme_custom": True})
    s = store.Settings(path)
    assert news.first_launch(s, 100)
    s = store.Settings(path)
    assert not news.first_launch(s, 110)
    assert s["first_launch"] == {"0.4.0": 1, news.VERSION: 100}
    assert s["theme_custom"] and s["hidden_columns"] == ["mem"]
    assert news.fresh(s, 100 + 259199)
    assert not news.fresh(s, 100 + 259200)
    assert len(news.RELEASES) == 4
    assert news.first_launch(store.Settings(str(tmp_path / "new.json")), 100)


def test_damaged_preferences_remain_untouched(tmp_path):
    path = tmp_path / "taskmgr.json"
    path.write_text("{broken")
    s = store.Settings(str(path))
    s["interval"] = "Low"
    assert path.read_text() == "{broken"


def test_changed_item_is_not_removed(tmp_path):
    from harbor import taskmgr_sweep as sweep
    root = tmp_path / "ram"
    root.mkdir()
    file = root / "example"
    file.write_text("abc")
    items = sweep.list_items(roots=[str(root)], markers=(set(), set()))
    replacement = tmp_path / "replacement"
    replacement.write_text("def")
    replacement.replace(file)
    count, _, skipped = sweep.remove_unused(items, roots=[str(root)], dry_run=False)
    assert count == 0 and len(skipped) == 1 and file.read_text() == "def"

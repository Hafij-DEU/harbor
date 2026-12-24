"""Task Manager must stay responsive when one app has thousands of processes."""
import os
import sys
import time

import pytest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))

from harbor import taskmgr_model as tm  # noqa: E402
from harbor import taskmgr_proc as tp  # noqa: E402
from harbor import taskmgr_whats_new as wn  # noqa: E402
from harbor.taskmgr import next_delay  # noqa: E402

APPS = [{"id": "org.big.App", "name": "Big", "icon": None, "visible": True,
         "wmclass": "", "exec": "/usr/bin/bigapp"}]


def procs(n):
    out = {}
    for pid in range(100, 100 + n):
        p = tp.Proc(tp.Stat(pid, "bash", "S", 1, 0, 0, 0, 0, 1, pid, 10), 0.0)
        p.uid = os.getuid()
        p.exe = "/usr/bin/bigapp" if pid == 100 else "/usr/bin/bash"
        p.cgroup = ("/user.slice/user-1000.slice/user@1000.service/app.slice/"
                    "app-other-5.scope")
        p.app, p.unit = tp.app_of_cgroup(p.cgroup)
        out[pid] = p
    return out


def test_unit_is_resolved_once_per_update():
    lookup = tm.AppLookup(APPS)
    calls = []
    real = lookup.resolve
    lookup.resolve = lambda app, exes=(): (calls.append(1), real(app, exes))[1]
    models = tm.ProcModels(lookup)
    models.update(procs(500))
    assert len(calls) == 1
    # any executable of the unit may still name the app
    assert [c.name for (g, _k), c in models.containers.items() if g == "apps"] == ["Big"]


def test_thousands_of_processes_update_quickly():
    models = tm.ProcModels(tm.AppLookup(APPS))
    ps = procs(5000)
    models.update(ps)
    t = time.monotonic()
    models.update(ps)
    assert time.monotonic() - t < 2


def test_slow_refresh_leaves_time_to_draw():
    assert next_delay(1000, 100) == 900
    assert next_delay(1000, 10000) == 20000
    assert next_delay(500, 499) >= 499


def test_whats_new_state():
    s = {"last_seen_version": "0.4.1", "first_launch": {"0.4.1": 1}}
    rel = [["0.4.3", "2026-12-22", []]]
    assert wn.pending(s, rel)
    wn.mark_seen(s, "0.4.3", now=1000)
    assert not wn.pending(s, rel)
    wn.mark_seen(s, "0.4.3", now=5000)
    assert s["first_launch"]["0.4.3"] == 1000
    assert wn.is_new(s, "0.4.3", now=1000 + 3 * 86400 - 1)
    assert not wn.is_new(s, "0.4.3", now=1000 + 3 * 86400)
    assert 1 <= len(wn.load_releases()) <= 4


def test_background_groups_and_protection():
    from harbor.taskmgr_pages import background_group, background_note, background_removable
    assert background_group({"kind": "service"}) == "service"
    assert background_group({"kind": "app", "system": True}) == "system"
    assert background_group({"kind": "app", "system": False}) == "mine"
    assert not background_removable({"system": True, "remembered": True}, "Not running")
    assert background_note("mine", 5, 20, 9).startswith("5 of your apps")


def test_hidden_override_keeps_the_system_name(tmp_path):
    from harbor import taskmgr_store as ts
    user, system = tmp_path / "u", tmp_path / "s"
    user.mkdir(), system.mkdir()
    (system / "a.desktop").write_text("[Desktop Entry]\nType=Application\nName=Real\nExec=x\n")
    (user / "a.desktop").write_text("[Desktop Entry]\nType=Application\nName=off\nHidden=true\n")
    [e] = ts.list_autostart(str(user), [str(system)])
    assert (e["name"], e["enabled"]) == ("Real", False)
    assert ts.find_autostart([e], "other", "real") is e
    ts.set_autostart_enabled(e, True, str(user))
    [e] = ts.list_autostart(str(user), [str(system)])
    assert e["enabled"]
    assert e["exec"] == "x"


def test_added_startup_app_can_be_removed_but_system_one_cannot(tmp_path):
    from harbor import taskmgr_store as ts
    user, system = tmp_path / "user", tmp_path / "system"
    system.mkdir()
    text = "[Desktop Entry]\nType=Application\nName=%s\nExec=true\n"
    (tmp_path / "mine.desktop").write_text(text % "Mine")
    (system / "sys.desktop").write_text(text % "Sys")
    ts.add_autostart(str(tmp_path / "mine.desktop"), "mine.desktop", str(user))
    rows = {e["id"]: e for e in ts.list_autostart(str(user), [str(system)])}
    assert ts.can_remove_autostart(rows["mine.desktop"])
    assert not ts.can_remove_autostart(rows["sys.desktop"])
    ts.set_autostart_enabled(rows["sys.desktop"], False, str(user))
    rows = {e["id"]: e for e in ts.list_autostart(str(user), [str(system)])}
    assert not ts.can_remove_autostart(rows["sys.desktop"])


def test_background_remove_rules():
    from harbor.taskmgr_pages import background_removable as r
    assert r({"pinned": True}, "Running")
    assert r({"remembered": True}, "Not running")
    assert not r({"remembered": True}, "Running")
    assert not r({}, "Not running")


def fake_proc(root, pid, anon, shmem, pss, rss=100):
    d = root / str(pid)
    d.mkdir(exist_ok=True)
    fields = ["S", "1"] + ["0"] * 15 + ["1", "0", "5", "4096", str(rss)]
    (d / "stat").write_text("%d (app) %s\n" % (pid, " ".join(fields)))
    (d / "status").write_text("Name:\tapp\nUid:\t%d 0 0 0\nVmRSS:\t%d kB\nRssAnon:\t%d kB\n"
                              "RssShmem:\t%d kB\nVmSwap:\t80 kB\n" % (os.getuid(), anon + shmem, anon, shmem))
    if pss is not None:
        (d / "smaps_rollup").write_text("0-1 ---p 0 00:00 0 [rollup]\nRss: 9 kB\nPss: %d kB\n"
                                        "Pss_Anon: 1 kB\nSwap: 80 kB\nSwapPss: 60 kB\n" % pss)


@pytest.mark.parametrize("rust", [True, False])
def test_memory_is_pss_and_follows_growth(tmp_path, monkeypatch, rust):
    if not rust:
        monkeypatch.setattr(tp, "_RUST_CORE", None)
    elif tp._load_rust_core() is None:
        pytest.skip("Rust core not built")
    now = [100.0]
    s = tp.ProcSampler(root=str(tmp_path), ncpu=1, clock=lambda: now[0])
    fake_proc(tmp_path, 10, 100, 50, 400)
    fake_proc(tmp_path, 11, 100, 50, None)  # not readable: anonymous + shared
    procs = s.sample()
    assert procs[10].mem == 400 * 1024
    assert procs[11].mem == 150 * 1024
    assert (procs[10].swap, procs[11].swap) == (60 * 1024, 80 * 1024)
    # grows between two PSS readings
    now[0] += 1
    fake_proc(tmp_path, 10, 300, 50, 999, rss=150)
    assert s.sample()[10].mem == 600 * 1024
    now[0] += tp.PSS_MAX_AGE
    assert s.sample()[10].mem == 999 * 1024


def test_pss_reading_is_limited_and_reaches_every_process(tmp_path, monkeypatch):
    monkeypatch.setattr(tp, "PSS_BUDGET", 0)  # one process per sample
    now = [100.0]
    s = tp.ProcSampler(root=str(tmp_path), ncpu=1, clock=lambda: now[0])
    for pid in range(10, 15):
        fake_proc(tmp_path, pid, 100, 0, 200, rss=pid)
    s.sample()
    assert [p.pid for p in s.procs.values() if p.mem == 200 * 1024] == [14]  # largest first
    for _ in range(4):
        now[0] += 2
        s.sample()
    assert all(p.mem == 200 * 1024 for p in s.procs.values())


def test_swap_adds_up_per_app_and_header():
    from types import SimpleNamespace
    from harbor.taskmgr import swap_percent
    ps = procs(3)
    for p in ps.values():
        p.set_status(0, 10 << 20)
    models = tm.ProcModels(tm.AppLookup(APPS))
    models.update(ps)
    assert [c.swap for (g, _k), c in models.containers.items() if g == "apps"] == [30 << 20]
    assert swap_percent(SimpleNamespace(mem={"SwapTotal": 200, "SwapFree": 50})) == "75%"
    assert swap_percent(SimpleNamespace(mem={"SwapTotal": 0})) is None

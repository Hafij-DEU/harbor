import threading
import time

from harbor import files_core as fc
from harbor.files_transfer import (
    format_eta,
    format_folder_name,
    job_summary,
    render_speed_graph_rgba,
)


def test_format_eta_ranges():
    assert format_eta(None) == "Calculating…"
    assert format_eta(0.4) == "Less than a second"
    assert format_eta(12) == "About 12 seconds"
    assert format_eta(65) == "About 1 minute"
    assert format_eta(135) == "About 2 min 15 sec"
    assert format_eta(3600) == "About 1 hour"
    assert format_eta(3900) == "About 1 hr 5 min"


def test_format_folder_name():
    assert format_folder_name("/home/user/Downloads") == "Downloads"
    assert format_folder_name("/home/user/Downloads/") == "Downloads"
    assert format_folder_name("/") == "/"
    assert format_folder_name("") == ""


def test_transfer_tracks_items_dirs_and_summary(tmp_path):
    src_dir = tmp_path / "Source"
    dst_dir = tmp_path / "Target"
    src_dir.mkdir()
    dst_dir.mkdir()
    (src_dir / "a.txt").write_bytes(b"hello" * 100)
    (src_dir / "b.txt").write_bytes(b"world" * 200)

    job = fc.Job()
    fc.transfer(job, [str(src_dir / "a.txt"), str(src_dir / "b.txt")], str(dst_dir), move=False)

    assert not job.errors
    assert job.items_total == 2
    assert job.items_done == 2
    assert job.total == 1500
    assert job.done == 1500
    assert job.src_dir == str(src_dir)
    assert job.dest_dir == str(dst_dir)
    assert job.current_name == "b.txt"

    summary = job_summary(job, speed=500.0)
    assert summary["heading"] == "Copying from Source to Target"
    assert summary["pct"] == 100
    assert summary["name"] == "b.txt"
    assert "500 B/s" in summary["speed"]


def test_job_pause_resume_and_cancel_wakes_worker():
    job = fc.Job()
    job.pause()
    assert job.paused

    resumed = threading.Event()

    def worker():
        job.wait_if_paused()
        resumed.set()

    t = threading.Thread(target=worker)
    t.start()
    time.sleep(0.05)
    assert not resumed.is_set()

    job.resume()
    t.join(timeout=2.0)
    assert resumed.is_set()
    assert not job.paused

    # Cancel must also unblock a paused worker
    job2 = fc.Job()
    job2.pause()
    cancelled = threading.Event()

    def worker2():
        try:
            job2.wait_if_paused()
        except fc.Cancelled:
            cancelled.set()

    t2 = threading.Thread(target=worker2)
    t2.start()
    time.sleep(0.05)
    job2.cancel()
    t2.join(timeout=2.0)
    assert cancelled.is_set()


def test_job_speed_and_eta():
    job = fc.Job()
    job.total = 10_000
    job.started_at = 100.0
    job.done = 2_000
    assert job.sample_speed(now=101.0) == 2000.0
    job.done = 6_000
    spd = job.sample_speed(now=102.0)
    assert spd == 4000.0
    assert job.eta_seconds(speed=spd) == 1.0

    job.pause()
    assert job.sample_speed(now=103.0) == 0.0
    assert job.eta_seconds() is None


def test_render_speed_graph_rgba():
    rgba, scale = render_speed_graph_rgba([10_000_000, 50_000_000, 100_000_000], width=100, height=40)
    assert len(rgba) == 100 * 40 * 4
    assert scale > 100_000_000
    # Empty samples still return valid RGBA buffer
    empty, scale0 = render_speed_graph_rgba([], width=60, height=20)
    assert len(empty) == 60 * 20 * 4
    assert scale0 == 0.0

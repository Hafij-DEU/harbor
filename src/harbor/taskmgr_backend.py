"""Adapt the Rust sampler's private pipe to the original GTK process model."""

import json
import os
from pathlib import Path
import subprocess
import time

from . import taskmgr_proc as tp

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[1] / "taskmgr"
if (SOURCE / "Cargo.toml").exists():
    BIN = Path(os.environ.get("CARGO_TARGET_DIR", SOURCE / "target")) / "release"
else:
    BIN = HERE.parent


class Sampler:
    def __init__(self):
        self.my_uid = os.getuid()
        if not (BIN / "harbor-sampler").is_file():
            raise FileNotFoundError("Missing harbor-sampler. Run ./build-deb.sh taskmgr first.")
        self.procs = {}
        self.last = None
        self._child = None

    @property
    def pid(self):
        return self._child.pid if self._child else None

    def close(self):
        if self._child:
            self._child.stdin.close()
            self._child.stdout.close()
            try:
                self._child.wait(timeout=1)
            except subprocess.TimeoutExpired:
                self._child.kill()
                self._child.wait()
            self._child = None

    def sample(self):
        if self._child is None or self._child.poll() is not None:
            self.close()
            self._child = subprocess.Popen([BIN / "harbor-sampler"],
                                           stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        try:
            self._child.stdin.write(b"sample\n")
            self._child.stdin.flush()
            rows = json.loads(self._child.stdout.readline())
        except (BrokenPipeError, ValueError):
            # Leave the last complete snapshot visible and restart on the next tick.
            self.close()
            return self.procs
        now = time.monotonic()
        live = {}
        for fields, uid, private, io, argv, exe, cgroup, usage in rows:
            st = tp.Stat(*fields)
            p = self.procs.get(st.pid)
            if p is None or p.start != st.start:
                p = tp.Proc(st, now)
            p.comm, p.state, p.ppid = st.comm, st.state, st.ppid
            p.threads, p.nice, p.ticks, p.rss = st.threads, st.nice, st.ticks, st.rss
            p.uid, p.mem, p.io_total = uid, private, io
            p.argv, p.exe = argv, exe
            p.name = tp.display_name(st.comm, argv, exe)
            p.cgroup = tp.parse_cgroup(cgroup)
            p.app, p.unit = tp.app_of_cgroup(p.cgroup) or (None, tp.unit_of(p.cgroup))
            p.ticks_delta, p.cpu_seconds, p.cpu, p.disk_delta, p.disk = usage
            live[p.pid] = p
        self.last = now
        self.procs = live
        return live

"""Harbor Files: Windows-style transfer progress window for copy/move jobs."""

import os

from gi.repository import Adw, Gtk, Pango

from .common import human_rate, human_size


def format_eta(seconds):
    """Format an estimated time remaining in seconds as a human-friendly string."""
    if seconds is None or seconds < 0:
        return "Calculating…"
    s = int(round(seconds))
    if s <= 1:
        return "Less than a second"
    if s < 60:
        return "About %d seconds" % s
    m, sec = divmod(s, 60)
    if m < 60:
        if sec >= 10:
            return "About %d min %d sec" % (m, sec)
        return "About %d minute%s" % (m, "" if m == 1 else "s")
    h, m = divmod(m, 60)
    if m:
        return "About %d hr %d min" % (h, m)
    return "About %d hour%s" % (h, "" if h == 1 else "s")


def format_folder_name(path):
    """Short display name for a folder path."""
    if not path:
        return ""
    clean = path.rstrip("/")
    if not clean:
        return "/"
    return os.path.basename(clean) or clean


def job_summary(job, speed=None):
    """Compute display strings for a transfer Job (pure logic, testable headless)."""
    verb = "Moving" if getattr(job, "move", False) else "Copying"
    src_name = format_folder_name(getattr(job, "src_dir", ""))
    dst_name = format_folder_name(getattr(job, "dest_dir", ""))
    items_total = max(0, int(getattr(job, "items_total", 0) or 0))
    items_done = max(0, int(getattr(job, "items_done", 0) or 0))
    items_rem = max(0, items_total - items_done)

    if src_name and dst_name:
        heading = "%s from %s to %s" % (verb, src_name, dst_name)
    else:
        heading = getattr(job, "label", verb)

    total = getattr(job, "total", 0) or 0
    done = min(getattr(job, "done", 0) or 0, total) if total else (getattr(job, "done", 0) or 0)
    frac = (done / total) if total else 0.0
    pct = int(round(min(1.0, frac) * 100))

    if getattr(job, "paused", False):
        speed_text = "Paused"
        eta_text = "Paused"
    else:
        spd = job.sample_speed() if speed is None else speed
        speed_text = human_rate(spd) if spd > 0 else "Calculating…"
        eta = job.eta_seconds(spd) if hasattr(job, "eta_seconds") else None
        eta_text = format_eta(eta)

    if total:
        size_text = "%s of %s" % (human_size(done), human_size(total))
        rem_bytes = max(0, total - done)
        items_text = "%d (%s remaining)" % (items_rem, human_size(rem_bytes))
    else:
        size_text = human_size(done) if done else "Calculating…"
        items_text = "%d" % items_rem if items_total else "Calculating…"

    return {
        "heading": heading,
        "pct": pct,
        "frac": min(1.0, frac) if total else None,
        "name": getattr(job, "current_name", "") or "Preparing…",
        "speed": speed_text,
        "eta": eta_text,
        "items": items_text,
        "size": size_text,
        "paused": bool(getattr(job, "paused", False)),
    }


class _TransferCard(Gtk.Box):
    """One copy/move job's progress card inside TransferWindow."""

    def __init__(self, job):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        self.job = job
        self.add_css_class("card")
        self.set_margin_top(6)
        self.set_margin_bottom(6)
        self.set_margin_start(12)
        self.set_margin_end(12)

        inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        inner.set_margin_top(12)
        inner.set_margin_bottom(12)
        inner.set_margin_start(14)
        inner.set_margin_end(14)
        self.append(inner)

        # Header: "Copying from A to B"   42%  [Pause] [Cancel]
        top = Gtk.Box(spacing=8)
        self.heading = Gtk.Label(xalign=0, hexpand=True, ellipsize=Pango.EllipsizeMode.END)
        self.heading.add_css_class("heading")
        self.pct_label = Gtk.Label(label="0%")
        self.pct_label.add_css_class("numeric")
        self.pct_label.add_css_class("title-4")

        self.pause_btn = Gtk.Button(icon_name="media-playback-pause-symbolic",
                                    tooltip_text="Pause transfer")
        self.pause_btn.add_css_class("flat")
        self.pause_btn.connect("clicked", self._on_pause_clicked)

        cancel_btn = Gtk.Button(icon_name="window-close-symbolic",
                                tooltip_text="Cancel transfer")
        cancel_btn.add_css_class("flat")
        cancel_btn.connect("clicked", lambda *_: self.job.cancel())

        for w in (self.heading, self.pct_label, self.pause_btn, cancel_btn):
            top.append(w)
        inner.append(top)

        # Progress bar
        self.bar = Gtk.ProgressBar(hexpand=True)
        inner.append(self.bar)

        # Details grid (Name, Speed, Time remaining, Items remaining, Transferred)
        grid = Gtk.Grid(column_spacing=12, row_spacing=4)
        inner.append(grid)

        self._fields = {}
        rows = (
            ("name", "Name:"),
            ("speed", "Speed:"),
            ("eta", "Time remaining:"),
            ("items", "Items remaining:"),
            ("size", "Transferred:"),
        )
        for row_idx, (key, caption) in enumerate(rows):
            cap = Gtk.Label(label=caption, xalign=0)
            cap.add_css_class("dim-label")
            cap.add_css_class("caption")
            val = Gtk.Label(xalign=0, hexpand=True, ellipsize=Pango.EllipsizeMode.MIDDLE)
            val.add_css_class("caption")
            if key in ("speed", "eta", "items", "size"):
                val.add_css_class("numeric")
            grid.attach(cap, 0, row_idx, 1, 1)
            grid.attach(val, 1, row_idx, 1, 1)
            self._fields[key] = val

        self.refresh()

    def _on_pause_clicked(self, *_):
        if self.job.paused:
            self.job.resume()
        else:
            self.job.pause()
        self.refresh()

    def refresh(self):
        info = job_summary(self.job)
        self.heading.set_label(info["heading"])
        self.pct_label.set_label("%d%%" % info["pct"])
        if info["frac"] is not None:
            self.bar.set_fraction(info["frac"])
        else:
            self.bar.pulse()
        for key in ("name", "speed", "eta", "items", "size"):
            self._fields[key].set_label(info[key])
        if info["paused"]:
            self.pause_btn.set_icon_name("media-playback-start-symbolic")
            self.pause_btn.set_tooltip_text("Resume transfer")
        else:
            self.pause_btn.set_icon_name("media-playback-pause-symbolic")
            self.pause_btn.set_tooltip_text("Pause transfer")
        return info


class TransferWindow(Adw.Window):
    """Non-modal window showing active copy/move transfers with speed and ETA."""

    def __init__(self, parent):
        super().__init__(
            transient_for=parent,
            modal=False,
            default_width=460,
            default_height=220,
            title="File Transfers",
            hide_on_close=True,
        )
        self._cards = {}

        toolbar = Adw.ToolbarView()
        header = Adw.HeaderBar()
        self._title_widget = Adw.WindowTitle(title="File Transfers", subtitle="")
        header.set_title_widget(self._title_widget)
        toolbar.add_top_bar(header)

        self._list_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        self._list_box.set_margin_top(6)
        self._list_box.set_margin_bottom(10)

        scroller = Gtk.ScrolledWindow(
            hscrollbar_policy=Gtk.PolicyType.NEVER,
            vscrollbar_policy=Gtk.PolicyType.AUTOMATIC,
            propagate_natural_height=True,
            max_content_height=520,
            child=self._list_box,
        )
        toolbar.set_content(scroller)
        self.set_content(toolbar)

    def sync_jobs(self, jobs):
        """Synchronize displayed cards with the active transfer jobs."""
        active_set = set(jobs)
        for job in list(self._cards):
            if job not in active_set:
                card = self._cards.pop(job)
                self._list_box.remove(card)
        for job in jobs:
            if job not in self._cards:
                card = _TransferCard(job)
                self._cards[job] = card
                self._list_box.append(card)
        if not jobs:
            self.set_visible(False)
            return
        summaries = [self._cards[j].refresh() for j in jobs]
        if len(jobs) == 1:
            s = summaries[0]
            self._title_widget.set_title("%d%% complete" % s["pct"])
            self._title_widget.set_subtitle(s["heading"])
        else:
            avg_pct = int(round(sum(s["pct"] for s in summaries) / len(summaries)))
            self._title_widget.set_title("%d%% complete (%d transfers)" % (avg_pct, len(jobs)))
            self._title_widget.set_subtitle("")

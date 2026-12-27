"""Reefora Files: modern Windows 11-style transfer progress window with live speed graph."""

import os

from gi.repository import Adw, Gdk, GLib, Gtk, Pango

from .common import human_rate, human_size

_CSS_LOADED = False
_XFER_CSS = """
.hbf-xfer-card {
    background: @card_bg_color;
    border-radius: 14px;
    border: 1px solid alpha(@window_fg_color, 0.08);
    padding: 16px 18px;
}
.hbf-xfer-badge {
    background: alpha(@accent_bg_color, 0.14);
    color: @accent_bg_color;
    border-radius: 10px;
    min-width: 38px;
    min-height: 38px;
}
.hbf-xfer-pct {
    font-size: 22px;
    font-weight: 700;
    font-feature-settings: "tnum";
}
.hbf-xfer-route {
    font-size: 12px;
    opacity: 0.72;
}
.hbf-xfer-bar trough {
    min-height: 7px;
    border-radius: 99px;
    background: alpha(@window_fg_color, 0.10);
}
.hbf-xfer-bar progress {
    min-height: 7px;
    border-radius: 99px;
}
.hbf-xfer-graph-wrap {
    background: alpha(@window_fg_color, 0.035);
    border: 1px solid alpha(@window_fg_color, 0.07);
    border-radius: 10px;
    padding: 8px 10px 6px 10px;
}
.hbf-xfer-speed-big {
    font-size: 15px;
    font-weight: 700;
    font-feature-settings: "tnum";
}
.hbf-xfer-stat {
    background: alpha(@window_fg_color, 0.035);
    border: 1px solid alpha(@window_fg_color, 0.06);
    border-radius: 10px;
    padding: 8px 10px;
}
.hbf-xfer-stat-label {
    font-size: 11px;
    opacity: 0.65;
}
.hbf-xfer-stat-val {
    font-size: 13px;
    font-weight: 600;
    font-feature-settings: "tnum";
}
.hbf-xfer-file-pill {
    background: alpha(@window_fg_color, 0.04);
    border-radius: 8px;
    padding: 6px 10px;
}
.hbf-xfer-btn {
    border-radius: 99px;
    min-width: 32px;
    min-height: 32px;
    padding: 0;
}
"""


def _ensure_css():
    global _CSS_LOADED
    if _CSS_LOADED:
        return
    display = Gdk.Display.get_default()
    if display is None:
        return
    prov = Gtk.CssProvider()
    prov.load_from_string(_XFER_CSS)
    Gtk.StyleContext.add_provider_for_display(
        display, prov, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
    )
    _CSS_LOADED = True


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


def render_speed_graph_rgba(samples, width=420, height=76, rgb=(224, 27, 36)):
    """Render a smooth area sparkline of transfer speed samples to an RGBA bytearray.

    Pure Python (no Cairo dependency) so it works reliably on GTK4 via Gdk.MemoryTexture.
    Returns (bytes_rgba, peak_bps).
    """
    buf = bytearray(width * height * 4)
    r, g, b = rgb

    # Subtle horizontal gridlines at 25%, 50%, 75%
    for frac in (0.25, 0.5, 0.75):
        gy = int(round((height - 1) * frac))
        row_off = gy * width * 4
        for x in range(0, width, 4):
            off = row_off + x * 4
            buf[off] = 128
            buf[off + 1] = 128
            buf[off + 2] = 128
            buf[off + 3] = 28

    if not samples:
        return bytes(buf), 0.0

    peak = max(samples) if samples else 0.0
    scale = max(peak * 1.15, 1024.0)  # minimum 1 KB/s scale

    n = len(samples)
    max_pts = 60
    pad_left = max(0, max_pts - n)

    # Compute y for each x column by linear interpolation across the 60-slot timeline
    ys = [height - 1] * width
    for x in range(width):
        slot = (x / max(1, width - 1)) * (max_pts - 1)
        idx_f = slot - pad_left
        if idx_f < 0:
            val = 0.0
        elif n == 1:
            val = samples[0]
        else:
            i0 = int(idx_f)
            if i0 >= n - 1:
                val = samples[-1]
            else:
                t = idx_f - i0
                val = samples[i0] * (1.0 - t) + samples[i0 + 1] * t
        norm = min(1.0, max(0.0, val / scale))
        ys[x] = int(round((height - 3) * (1.0 - norm))) + 1

    # Fill vertical gradient under the curve + 2px crisp line on top
    for x in range(width):
        top_y = ys[x]
        if top_y >= height - 1:
            continue
        span = max(1, (height - 1) - top_y)
        for y in range(top_y, height):
            t = (y - top_y) / span
            alpha = int(round(78 * (1.0 - t) + 10 * t))
            off = (y * width + x) * 4
            buf[off] = r
            buf[off + 1] = g
            buf[off + 2] = b
            buf[off + 3] = alpha
        for dy in (0, 1):
            ly = top_y + dy
            if 0 <= ly < height:
                off = (ly * width + x) * 4
                buf[off] = r
                buf[off + 1] = g
                buf[off + 2] = b
                buf[off + 3] = 235 if dy == 0 else 150

    return bytes(buf), scale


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
        route = "%s  →  %s" % (src_name, dst_name)
    else:
        heading = getattr(job, "label", verb)
        route = ""

    total = getattr(job, "total", 0) or 0
    done = min(getattr(job, "done", 0) or 0, total) if total else (getattr(job, "done", 0) or 0)
    frac = (done / total) if total else 0.0
    pct = int(round(min(1.0, frac) * 100))

    if getattr(job, "paused", False):
        spd_val = 0.0
        speed_text = "Paused"
        eta_text = "Paused"
    else:
        spd_val = job.sample_speed() if speed is None else speed
        speed_text = human_rate(spd_val) if spd_val > 0 else "Calculating…"
        eta = job.eta_seconds(spd_val) if hasattr(job, "eta_seconds") else None
        eta_text = format_eta(eta)

    if total:
        size_text = "%s / %s" % (human_size(done), human_size(total))
        rem_bytes = max(0, total - done)
        items_text = "%s (%s)" % (f"{items_rem:,}", human_size(rem_bytes))
    else:
        size_text = human_size(done) if done else "Calculating…"
        items_text = f"{items_rem:,}" if items_total else "Calculating…"

    return {
        "verb": verb,
        "heading": heading,
        "route": route,
        "pct": pct,
        "frac": min(1.0, frac) if total else None,
        "name": getattr(job, "current_name", "") or "Preparing…",
        "speed": speed_text,
        "speed_bps": float(spd_val or 0.0),
        "eta": eta_text,
        "items": items_text,
        "items_total": items_total,
        "size": size_text,
        "paused": bool(getattr(job, "paused", False)),
    }


def _stat_tile(title):
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
    box.add_css_class("hbf-xfer-stat")
    lbl = Gtk.Label(label=title, xalign=0)
    lbl.add_css_class("hbf-xfer-stat-label")
    val = Gtk.Label(label="—", xalign=0, ellipsize=Pango.EllipsizeMode.END)
    val.add_css_class("hbf-xfer-stat-val")
    box.append(lbl)
    box.append(val)
    return box, val


class _TransferCard(Gtk.Box):
    """Modern Windows 11-style transfer card with live speed graph."""

    def __init__(self, job):
        super().__init__(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        self.job = job
        self._history = []
        self.add_css_class("hbf-xfer-card")
        self.set_margin_top(6)
        self.set_margin_bottom(6)
        self.set_margin_start(14)
        self.set_margin_end(14)

        # 1. Hero header: [Icon] [Title + Route]   [37%] [Pause] [Cancel]
        top = Gtk.Box(spacing=12)
        badge = Gtk.Box(halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
        badge.add_css_class("hbf-xfer-badge")
        icon_name = "edit-cut-symbolic" if getattr(job, "move", False) else "edit-copy-symbolic"
        badge_icon = Gtk.Image.new_from_icon_name(icon_name)
        badge_icon.set_pixel_size(18)
        badge_icon.set_hexpand(True)
        badge_icon.set_halign(Gtk.Align.CENTER)
        badge.append(badge_icon)

        title_col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True,
                            valign=Gtk.Align.CENTER)
        self.title_lbl = Gtk.Label(xalign=0, ellipsize=Pango.EllipsizeMode.END)
        self.title_lbl.add_css_class("heading")
        self.route_lbl = Gtk.Label(xalign=0, ellipsize=Pango.EllipsizeMode.MIDDLE)
        self.route_lbl.add_css_class("hbf-xfer-route")
        title_col.append(self.title_lbl)
        title_col.append(self.route_lbl)

        self.pct_label = Gtk.Label(label="0%", valign=Gtk.Align.CENTER)
        self.pct_label.add_css_class("hbf-xfer-pct")

        self.pause_btn = Gtk.Button(icon_name="media-playback-pause-symbolic",
                                    tooltip_text="Pause transfer",
                                    valign=Gtk.Align.CENTER)
        self.pause_btn.add_css_class("hbf-xfer-btn")
        self.pause_btn.connect("clicked", self._on_pause_clicked)

        cancel_btn = Gtk.Button(icon_name="window-close-symbolic",
                                tooltip_text="Cancel transfer",
                                valign=Gtk.Align.CENTER)
        cancel_btn.add_css_class("hbf-xfer-btn")
        cancel_btn.connect("clicked", lambda *_: self.job.cancel())

        for w in (badge, title_col, self.pct_label, self.pause_btn, cancel_btn):
            top.append(w)
        self.append(top)

        # 2. Sleek progress bar
        self.bar = Gtk.ProgressBar(hexpand=True)
        self.bar.add_css_class("hbf-xfer-bar")
        self.append(self.bar)

        # 3. Live speed graph card
        graph_wrap = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        graph_wrap.add_css_class("hbf-xfer-graph-wrap")
        graph_hdr = Gtk.Box(spacing=8)
        self.speed_lbl = Gtk.Label(label="Calculating…", xalign=0, hexpand=True)
        self.speed_lbl.add_css_class("hbf-xfer-speed-big")
        self.peak_lbl = Gtk.Label(label="", xalign=1)
        self.peak_lbl.add_css_class("dim-label")
        self.peak_lbl.add_css_class("caption")
        self.peak_lbl.add_css_class("numeric")
        graph_hdr.append(self.speed_lbl)
        graph_hdr.append(self.peak_lbl)
        graph_wrap.append(graph_hdr)

        self._graph_pic = Gtk.Picture(hexpand=True)
        self._graph_pic.set_size_request(-1, 76)
        self._graph_pic.set_content_fit(Gtk.ContentFit.FILL)
        graph_wrap.append(self._graph_pic)
        self.append(graph_wrap)

        # 4. 3-column stat strip
        stats = Gtk.Box(spacing=8, homogeneous=True)
        eta_box, self.eta_val = _stat_tile("Time remaining")
        items_box, self.items_val = _stat_tile("Items remaining")
        size_box, self.size_val = _stat_tile("Transferred")
        for b in (eta_box, items_box, size_box):
            stats.append(b)
        self.append(stats)

        # 5. Current file pill
        file_pill = Gtk.Box(spacing=8)
        file_pill.add_css_class("hbf-xfer-file-pill")
        ficon = Gtk.Image.new_from_icon_name("text-x-generic-symbolic")
        ficon.set_pixel_size(14)
        ficon.add_css_class("dim-label")
        self.name_lbl = Gtk.Label(xalign=0, hexpand=True, ellipsize=Pango.EllipsizeMode.MIDDLE)
        self.name_lbl.add_css_class("caption")
        file_pill.append(ficon)
        file_pill.append(self.name_lbl)
        self.append(file_pill)

        self.refresh()

    def _accent_rgb(self):
        try:
            rgba = Adw.StyleManager.get_default().get_accent_color_rgba()
            return (
                int(round(rgba.red * 255)),
                int(round(rgba.green * 255)),
                int(round(rgba.blue * 255)),
            )
        except Exception:
            return (53, 132, 228)

    def _on_pause_clicked(self, *_):
        if self.job.paused:
            self.job.resume()
        else:
            self.job.pause()
        self.refresh()

    def refresh(self):
        info = job_summary(self.job)
        verb = info["verb"]
        if info["items_total"]:
            self.title_lbl.set_label("%s %s item%s" % (
                verb, f"{info['items_total']:,}", "" if info["items_total"] == 1 else "s"))
        else:
            self.title_lbl.set_label(verb + "…")
        self.route_lbl.set_label(info["route"])
        self.route_lbl.set_visible(bool(info["route"]))
        self.pct_label.set_label("%d%%" % info["pct"])

        if info["frac"] is not None:
            self.bar.set_fraction(info["frac"])
        else:
            self.bar.pulse()

        self.speed_lbl.set_label(info["speed"])
        self.eta_val.set_label(info["eta"])
        self.items_val.set_label(info["items"])
        self.size_val.set_label(info["size"])
        self.name_lbl.set_label(info["name"])

        if info["paused"]:
            self.pause_btn.set_icon_name("media-playback-start-symbolic")
            self.pause_btn.set_tooltip_text("Resume transfer")
        else:
            self.pause_btn.set_icon_name("media-playback-pause-symbolic")
            self.pause_btn.set_tooltip_text("Pause transfer")
            self._history.append(info["speed_bps"])
            if len(self._history) > 60:
                self._history.pop(0)

        w, h = 420, 76
        rgba_bytes, scale = render_speed_graph_rgba(self._history, w, h, self._accent_rgb())
        tex = Gdk.MemoryTexture.new(
            w, h, Gdk.MemoryFormat.R8G8B8A8, GLib.Bytes.new(rgba_bytes), w * 4
        )
        self._graph_pic.set_paintable(tex)
        self.peak_lbl.set_label(("Peak %s" % human_rate(scale / 1.15)) if scale > 1024.0 else "")
        return info


class TransferWindow(Adw.Window):
    """Non-modal modern window showing active copy/move transfers with speed graph and ETA."""

    def __init__(self, parent):
        _ensure_css()
        super().__init__(
            transient_for=parent,
            modal=False,
            default_width=520,
            default_height=340,
            resizable=True,
            title="File Transfers",
            hide_on_close=True,
        )
        self._cards = {}

        toolbar = Adw.ToolbarView()
        header = Adw.HeaderBar()
        self._title_widget = Adw.WindowTitle(title="File Transfers", subtitle="")
        header.set_title_widget(self._title_widget)
        toolbar.add_top_bar(header)

        self._list_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self._list_box.set_margin_top(4)
        self._list_box.set_margin_bottom(14)

        scroller = Gtk.ScrolledWindow(
            hscrollbar_policy=Gtk.PolicyType.NEVER,
            vscrollbar_policy=Gtk.PolicyType.AUTOMATIC,
            propagate_natural_height=True,
            max_content_height=640,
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
            self._title_widget.set_title("File Transfer")
            self._title_widget.set_subtitle("")
        else:
            avg_pct = int(round(sum(s["pct"] for s in summaries) / len(summaries)))
            self._title_widget.set_title("File Transfers (%d)" % len(jobs))
            self._title_widget.set_subtitle("%d%% overall" % avg_pct)

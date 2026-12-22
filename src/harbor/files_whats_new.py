"""What's new dialog of Harbor Files (the installed release and 3 before it).

The entries come from data/files_releases.json: [version, date, [[kind, text], ...]],
newest first. Add an entry there and in CHANGELOG.md with every version bump."""

import json
import os
import time

from gi.repository import Adw, Gdk, Gtk

from . import FILES_VERSION as VERSION

MAX_UPDATES = 4
NEW_SECONDS = 3 * 24 * 60 * 60
_DATA = os.path.join(os.path.dirname(os.path.realpath(__file__)), "data", "files_releases.json")

_WN_CSS = """
.hbf-wn-card { padding: 14px 16px; }
.hbf-wn-kind { font-size: 11px; font-weight: 700; opacity: 0.7; }
.hbf-wn-new { background: #e01b24; color: white; border-radius: 99px;
              padding: 1px 8px; font-size: 10px; font-weight: 700; }
"""
_css_loaded = False
_first_launch = None      # when this version was first opened (epoch seconds)


def _load():
    try:
        with open(_DATA, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return []


RELEASES = _load()        # read once: an update may replace the file while we run


def recent_releases(limit=MAX_UPDATES):
    """Return at most `limit` most recent release entries."""
    return RELEASES[:limit]


def note_launch(settings, now=None):
    """Remember when this version was first opened; the NEW tags count from there."""
    global _first_launch
    saved = settings.get("first_launch")
    if not (isinstance(saved, dict) and saved.get("version") == VERSION
            and isinstance(saved.get("time"), (int, float))):
        saved = {"version": VERSION, "time": time.time() if now is None else now}
        settings.set("first_launch", saved)
    _first_launch = saved["time"]


def badge_seconds_remaining(now=None):
    """Seconds the NEW tags still show for (0 = no tags)."""
    if _first_launch is None:
        return 0
    age = (time.time() if now is None else now) - _first_launch
    return int(NEW_SECONDS - age + 0.999) if 0 <= age < NEW_SECONDS else 0


def _ensure_css():
    global _css_loaded
    display = Gdk.Display.get_default()
    if _css_loaded or display is None:
        return
    prov = Gtk.CssProvider()
    prov.load_from_string(_WN_CSS)
    Gtk.StyleContext.add_provider_for_display(
        display, prov, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    _css_loaded = True


def _card(version, date, changes, latest, tagged):
    rows = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, margin_top=12)
    for kind, text in changes:
        head = Gtk.Box(spacing=8)
        head.append(Gtk.Label(label=kind, xalign=0, css_classes=["hbf-wn-kind"]))
        if tagged:
            head.append(Gtk.Label(label="NEW", css_classes=["hbf-wn-new"],
                                  valign=Gtk.Align.CENTER))
        row = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3)
        row.append(head)
        row.append(Gtk.Label(label=text, xalign=0, wrap=True))
        rows.append(row)
    title = Gtk.Box(spacing=8, margin_start=4)
    title.append(Gtk.Label(label="Version " + version, css_classes=["heading"]))
    title.append(Gtk.Label(label=date, css_classes=["dim-label", "caption"]))
    card = Gtk.Box(css_classes=["card", "hbf-wn-card"])
    card.append(Gtk.Expander(label_widget=title, child=rows, expanded=latest, hexpand=True))
    return card


def show(parent, settings):
    _ensure_css()
    tagged = badge_seconds_remaining() > 0
    body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, margin_top=8,
                   margin_bottom=20, margin_start=18, margin_end=18)
    for i, (version, date, changes) in enumerate(recent_releases()):
        body.append(_card(version, date, changes, i == 0, tagged and i == 0))
    view = Adw.ToolbarView()
    view.add_top_bar(Adw.HeaderBar())
    view.set_content(Gtk.ScrolledWindow(child=body, vexpand=True,
                                        hscrollbar_policy=Gtk.PolicyType.NEVER))
    dlg = Adw.Dialog(title="What’s new", content_width=520, content_height=560, child=view)
    dlg.connect("closed", lambda *_: settings.set("whats_new_seen", VERSION))
    dlg.present(parent)
    return dlg

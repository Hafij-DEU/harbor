"""What's new dialog of Harbor Task Manager (the installed release and 3 before it)."""

import json
import os
import time

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gtk  # noqa: E402

MAX_RELEASES = 4
NEW_SECONDS = 3 * 24 * 60 * 60

_HERE = os.path.dirname(os.path.realpath(__file__))
_PATHS = (os.path.join(_HERE, "data", "taskmgr_releases.json"),  # installed package
          os.path.join(_HERE, "..", "..", "taskmgr", "releases.json"))  # source tree

CSS = """
.hb-wn-card { padding: 14px 16px; }
.hb-wn-kind { font-size: 11px; font-weight: 700; opacity: 0.7; }
.hb-wn-new { background: #e01b24; color: white; border-radius: 99px;
             padding: 1px 8px; font-size: 10px; font-weight: 700; }
"""
_css_loaded = False


_releases = None


def load_releases():
    """The releases that belong to the running code: read once, because an
    update replaces the file while an old version may still be running."""
    global _releases
    if _releases is None:
        _releases = _read_releases()
    return _releases


def _read_releases():
    """[(version, date, [(kind, text), ...]), ...], newest first."""
    for path in _PATHS:
        try:
            with open(path, encoding="utf-8") as f:
                return json.load(f)[:MAX_RELEASES]
        except (OSError, ValueError):
            continue
    return []


def pending(settings, releases=None):
    """True until What's new was opened once for the current version."""
    releases = load_releases() if releases is None else releases
    return bool(releases) and settings["last_seen_version"] != releases[0][0]


def mark_seen(settings, version, now=None):
    """Store the version and when it was first launched (kept if known)."""
    first = dict(settings["first_launch"] or {})
    if version not in first:
        first[version] = time.time() if now is None else now
        settings["first_launch"] = first
    if settings["last_seen_version"] != version:
        settings["last_seen_version"] = version


def is_new(settings, version, now=None):
    """The NEW tags show for 3 days after the version's first launch."""
    first = (settings["first_launch"] or {}).get(version)
    now = time.time() if now is None else now
    return first is not None and 0 <= now - first < NEW_SECONDS


def _load_css():
    global _css_loaded
    if not _css_loaded:
        prov = Gtk.CssProvider()
        prov.load_from_string(CSS)
        Gtk.StyleContext.add_provider_for_display(
            Gdk.Display.get_default(), prov, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        _css_loaded = True


def _card(version, date, changes, latest, tagged):
    rows = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, margin_top=12)
    for kind, text in changes:
        head = Gtk.Box(spacing=8)
        head.append(Gtk.Label(label=kind, xalign=0, css_classes=["hb-wn-kind"]))
        if tagged:
            head.append(Gtk.Label(label="NEW", css_classes=["hb-wn-new"],
                                  valign=Gtk.Align.CENTER))
        row = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3)
        row.append(head)
        row.append(Gtk.Label(label=text, xalign=0, wrap=True))
        rows.append(row)
    title = Gtk.Box(spacing=8, margin_start=4)
    title.append(Gtk.Label(label="Version " + version, css_classes=["heading"]))
    title.append(Gtk.Label(label=date, css_classes=["dim-label", "caption"]))
    exp = Gtk.Expander(label_widget=title, child=rows, expanded=latest)
    card = Gtk.Box(css_classes=["card", "hb-wn-card"])
    exp.set_hexpand(True)
    card.append(exp)
    return card


def show(parent, settings):
    releases = load_releases()
    if not releases:
        return None
    _load_css()
    current = releases[0][0]
    mark_seen(settings, current)
    tagged = is_new(settings, current)
    body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, margin_top=8,
                   margin_bottom=20, margin_start=18, margin_end=18)
    for i, (version, date, changes) in enumerate(releases):
        body.append(_card(version, date, changes, i == 0, tagged and i == 0))
    view = Adw.ToolbarView()
    view.add_top_bar(Adw.HeaderBar())
    view.set_content(Gtk.ScrolledWindow(child=body, vexpand=True,
                                        hscrollbar_policy=Gtk.PolicyType.NEVER))
    dlg = Adw.Dialog(title="What’s new", content_width=520, content_height=540, child=view)
    dlg.present(parent)
    return dlg

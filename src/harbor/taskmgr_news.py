"""The same offline release data and timestamp keys used by 0.4.0."""

import json
from pathlib import Path
import time

HERE = Path(__file__).resolve().parent
DATA = HERE / "releases.json"
if not DATA.exists():
    DATA = HERE.parents[1] / "taskmgr" / "releases.json"
RELEASES = json.loads(DATA.read_text(encoding="utf-8"))[:4]
VERSION = RELEASES[0][0]
LIFETIME = 3 * 86400


def first_launch(settings, now=None):
    show = settings["last_seen_version"] != VERSION
    stamps = settings["first_launch"]
    stamps = dict(stamps) if isinstance(stamps, dict) else {}
    if not isinstance(stamps.get(VERSION), (int, float)):
        stamps[VERSION] = time.time() if now is None else now
        settings["first_launch"] = stamps
    if show:
        settings["last_seen_version"] = VERSION
    return show


def fresh(settings, now=None):
    age = (time.time() if now is None else now) - settings["first_launch"][VERSION]
    return 0 <= age < LIFETIME


def show(win):
    from gi.repository import Adw, GLib, Gtk

    dialog = Adw.Dialog(title="What’s new", content_width=540, content_height=530)
    toolbar = Adw.ToolbarView()
    toolbar.add_top_bar(Adw.HeaderBar())
    body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12,
                   margin_start=20, margin_end=20, margin_top=12, margin_bottom=20)
    badges = []
    for index, (version, date, changes) in enumerate(RELEASES):
        card = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE, css_classes=["boxed-list"])
        header = Adw.ExpanderRow(title=f"Version {version}", subtitle=date)
        card.append(header)
        for kind, text in changes:
            row = Adw.ActionRow(title=text, subtitle=kind, use_markup=False)
            if index == 0:
                badge = Gtk.Label(label="NEW", valign=Gtk.Align.CENTER,
                                  css_classes=["hb-tm-new"])
                row.add_suffix(badge)
                badges.append(badge)
            header.add_row(row)
        header.set_expanded(index == 0)
        body.append(card)
    toolbar.set_content(Gtk.ScrolledWindow(child=body, hscrollbar_policy=Gtk.PolicyType.NEVER))
    dialog.set_child(toolbar)

    def update():
        visible = fresh(win.app.settings)
        for badge in badges:
            badge.set_visible(visible)
        return visible

    if update():
        timer = GLib.timeout_add_seconds(1, update)
        def cleanup(*_):
            if GLib.MainContext.default().find_source_by_id(timer):
                GLib.source_remove(timer)
        dialog.connect("closed", cleanup)
    dialog.present(win)
    return dialog

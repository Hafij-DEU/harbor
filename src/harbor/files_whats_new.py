"""Modern What's New dialog inside Harbor Files (shows the latest 4 updates)."""

import time
from pathlib import Path

from gi.repository import Adw, Gdk, Gtk

from . import FILES_VERSION as VERSION

MAX_UPDATES = 4

# (version, title, (bullet, ...)) — newest first; only the latest MAX_UPDATES are displayed.
RELEASES = (
    (
        VERSION,
        "Faster Google Drive & Network Browsing",
        (
            "Switched remote folders (Google Drive, WebDAV, FTP, SMB, SFTP) to lean fast-content-type queries, skipping slow network content sniffing and metadata lookups.",
        ),
    ),
    (
        "0.6.2",
        "Network & Google Drive Sidebar Fix",
        (
            "Google Drive, MeshDrop, and network mounts now stay under Network in the sidebar instead of jumping to This PC after mounting.",
            "Eliminates the two-click jump when opening Google Drive or remote locations.",
        ),
    ),
    (
        "0.6.1",
        "Crash Fix & Lock-Free Rust Bridge",
        (
            "Fixed a crash when opening drives caused by libffi ctypes callbacks during concurrent folder size scans.",
            "Switched the Rust core bridge to lock-free atomic flags for rock-solid stability under Python 3.14 + GTK4.",
        ),
    ),
    (
        "0.6.0",
        "Native Rust Engine & Zero-Copy Transfers",
        (
            "Multi-threaded Rust folder sizes and “What’s using space” scanner across CPU cores.",
            "Zero-copy Linux copy_file_range transfers with instant pause, resume, and cancel.",
            "Faster app startup via lazy-loaded streaming and transfer modules.",
            "Redesigned modern What’s New experience showing the latest 4 updates.",
        ),
    ),
)

_CSS_LOADED = False
_WN_CSS = """
.hbf-wn-hero {
    background: linear-gradient(135deg, alpha(@accent_bg_color, 0.14), alpha(@accent_bg_color, 0.04));
    border: 1px solid alpha(@accent_bg_color, 0.22);
    border-radius: 16px;
    padding: 16px 18px;
}
.hbf-wn-ver-pill {
    background: @accent_bg_color;
    color: @accent_fg_color;
    border-radius: 99px;
    padding: 2px 10px;
    font-size: 11px;
    font-weight: 700;
}
.hbf-wn-card {
    background: @card_bg_color;
    border: 1px solid alpha(@window_fg_color, 0.08);
    border-radius: 14px;
    padding: 14px 16px;
}
.hbf-wn-card-latest {
    border: 1px solid alpha(@accent_bg_color, 0.35);
}
.hbf-wn-badge-new {
    background: alpha(@accent_bg_color, 0.16);
    color: @accent_bg_color;
    border-radius: 99px;
    padding: 2px 8px;
    font-size: 10px;
    font-weight: 700;
}
.hbf-wn-badge-ver {
    background: alpha(@window_fg_color, 0.08);
    border-radius: 99px;
    padding: 2px 9px;
    font-size: 11px;
    font-weight: 600;
    font-feature-settings: "tnum";
}
.hbf-wn-dot {
    color: @accent_bg_color;
    font-weight: 700;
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
    prov.load_from_string(_WN_CSS)
    Gtk.StyleContext.add_provider_for_display(
        display, prov, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
    )
    _CSS_LOADED = True


def recent_releases(limit=MAX_UPDATES):
    """Return at most `limit` most recent release entries."""
    return RELEASES[:limit]


def badge_seconds_remaining():
    return max(0, int(Path(__file__).stat().st_ctime + 3 * 24 * 60 * 60 - time.time() + 0.999))


def show(parent, settings):
    _ensure_css()
    dlg = Adw.Dialog(
        title="What’s New",
        content_width=520,
        content_height=560,
    )

    toolbar = Adw.ToolbarView()
    header = Adw.HeaderBar()
    header.set_title_widget(Adw.WindowTitle(title="What’s New", subtitle="Harbor Files"))
    toolbar.add_top_bar(header)

    body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
    body.set_margin_top(12)
    body.set_margin_bottom(14)
    body.set_margin_start(16)
    body.set_margin_end(16)

    # Hero card
    hero = Gtk.Box(spacing=14)
    hero.add_css_class("hbf-wn-hero")
    icon = Gtk.Image.new_from_icon_name("io.github.hafij_deu.Harbor.Files")
    icon.set_pixel_size(48)
    hero_col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4, hexpand=True,
                       valign=Gtk.Align.CENTER)
    title_row = Gtk.Box(spacing=8)
    htitle = Gtk.Label(label="Harbor Files", xalign=0)
    htitle.add_css_class("title-3")
    vpill = Gtk.Label(label=f"v{VERSION}")
    vpill.add_css_class("hbf-wn-ver-pill")
    vpill.set_valign(Gtk.Align.CENTER)
    title_row.append(htitle)
    title_row.append(vpill)
    hsub = Gtk.Label(
        label="Recent highlights from the last 4 updates",
        xalign=0,
    )
    hsub.add_css_class("dim-label")
    hsub.add_css_class("caption")
    hero_col.append(title_row)
    hero_col.append(hsub)
    hero.append(icon)
    hero.append(hero_col)
    body.append(hero)

    # Last 4 release cards
    for idx, (ver, title, bullets) in enumerate(recent_releases(MAX_UPDATES)):
        card = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        card.add_css_class("hbf-wn-card")
        if idx == 0:
            card.add_css_class("hbf-wn-card-latest")

        top = Gtk.Box(spacing=8)
        vbadge = Gtk.Label(label=f"v{ver}")
        vbadge.add_css_class("hbf-wn-badge-ver")
        ctitle = Gtk.Label(label=title, xalign=0, hexpand=True, wrap=True)
        ctitle.add_css_class("heading")
        top.append(vbadge)
        top.append(ctitle)
        if idx == 0:
            nbadge = Gtk.Label(label="NEW")
            nbadge.add_css_class("hbf-wn-badge-new")
            nbadge.set_valign(Gtk.Align.CENTER)
            top.append(nbadge)
        card.append(top)

        for item in bullets:
            row = Gtk.Box(spacing=8)
            dot = Gtk.Label(label="•", valign=Gtk.Align.START)
            dot.add_css_class("hbf-wn-dot")
            lbl = Gtk.Label(label=item, xalign=0, hexpand=True, wrap=True)
            lbl.add_css_class("caption")
            row.append(dot)
            row.append(lbl)
            card.append(row)

        body.append(card)

    scroller = Gtk.ScrolledWindow(
        hscrollbar_policy=Gtk.PolicyType.NEVER,
        vscrollbar_policy=Gtk.PolicyType.AUTOMATIC,
        vexpand=True,
        child=body,
    )
    toolbar.set_content(scroller)

    # Bottom bar with Done pill button
    footer = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
    footer.set_halign(Gtk.Align.END)
    footer.set_margin_top(8)
    footer.set_margin_bottom(12)
    footer.set_margin_end(16)
    done_btn = Gtk.Button(label="Done")
    done_btn.add_css_class("suggested-action")
    done_btn.add_css_class("pill")
    done_btn.connect("clicked", lambda *_: dlg.close())
    footer.append(done_btn)
    toolbar.add_bottom_bar(footer)

    dlg.set_child(toolbar)
    dlg.connect("closed", lambda *_: settings.set("whats_new_seen", VERSION))
    dlg.present(parent)

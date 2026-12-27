"""Reefora Files: a Windows 11 File Explorer style file manager for GNOME."""

import os
import threading
import sys
import time

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gio, GLib, Graphene, Gsk, Gtk, Pango  # noqa: E402

from . import common  # noqa: E402
from . import files_actions as fa_  # noqa: E402
from . import files_core as fc  # noqa: E402
from . import files_icons  # noqa: E402
from . import files_tint  # noqa: E402
from . import files_view  # noqa: E402
from . import files_menus as fm  # noqa: E402
from . import files_sidebar as fsb  # noqa: E402
from .common import HarborWindow, apply_theme  # noqa: E402


def _fstream():
    from . import files_stream as _fs
    return _fs
from .files_ops import Operations  # noqa: E402
from .files_tab import AddressBar, Tab  # noqa: E402


def mounted_drive_destination(path):
    if not path or "/gvfs/" not in path:
        return None
    from .files_meshdrop import mounted_drive_destination as _mdd
    return _mdd(path)


def drive_action(*args, **kwargs):
    from .files_meshdrop import drive_action as _da
    return _da(*args, **kwargs)

APP_ID = "io.github.hafij_deu.Harbor.Files"
APP_NAME = "Harbor Files"
ICON = APP_ID

# Content types we never run on double-click (Explorer would; we refuse).
EXEC_TYPES = {
    "application/x-executable", "application/x-sharedlib", "application/x-pie-executable",
    "application/x-desktop", "application/vnd.appimage", "application/x-ms-dos-executable",
    "application/x-msdownload", "application/x-ms-ne-executable", "application/x-msi",
}
OPEN_CONFIRM_OVER = 10


# ---------------------------------------------------------------------- pure helpers

def is_executable_type(content_type):
    return bool(content_type) and content_type in EXEC_TYPES


def open_terminal(path, have=None):
    """Open a terminal in path (via common.spawn, so dry runs only log it)."""
    argv = fc.terminal_argv(path, have or common.have)
    if not argv:
        return False
    return common.spawn(argv)


def arg_to_location(arg, cwd=None):
    """Command-line argument -> (tab location, path to select or None)."""
    loc = fc.parse_location(arg, cwd)
    if loc is None:
        return None
    if loc.startswith("/"):
        if os.path.exists(loc) and not os.path.isdir(loc):
            return fc.location_for(os.path.dirname(loc) or "/"), loc
        return fc.location_for(loc), None
    return fc.location_for(loc), None


def parse_page_key(key):
    """show_page() key -> (kind, arg, extra)."""
    if key in ("home", "thispc", "trash", "details", "menu", "network", "newtab"):
        return key, None, None
    for prefix in ("folder:", "properties:", "menu:"):
        if key.startswith(prefix):
            return prefix[:-1], key[len(prefix):], None
    if key.startswith("search:"):
        rest = key[len("search:"):]
        path, sep, query = rest.rpartition(":")
        if not sep:
            return "search", None, rest
        return "search", path or None, query
    return None, None, None


def selection_size(items):
    """Size shown in the status bar: only files count; None when folders are in it."""
    if not items or any(i.is_dir for i in items):
        return None
    return sum(i.size for i in items)


def sel_dicts(items):
    return [dict(is_dir=i.is_dir, local=bool(i.path), can_rename=i.can("rename"),
                 can_trash=i.can("delete") or i.can("trash"),
                 archive=bool(fc.archive_kind(i.name)) and not i.is_dir,
                 content_type=i.content_type, name=i.name,
                 parent=os.path.basename(os.path.dirname(i.path)) if i.path else "")
            for i in items]


def folder_location_of(item):
    """Where opening a folder item goes (mountables use their target)."""
    target = item.info.get_attribute_string("standard::target-uri") \
        if item.info.has_attribute("standard::target-uri") else None
    return target or item.uri


# Which window actions follow which fc.command_states() key.
ACTION_RULES = {
    "new-folder": "new", "new-text": "new", "new-empty": "new",
    "cut": "cut", "copy": "copy", "paste": "paste", "rename": "rename",
    "delete": "delete", "delete-permanent": "delete-permanent", "restore": "restore",
    "open": "open", "open-tab": "open-new-tab", "open-with-other": "open-with",
    "open-with-app": "open-with", "compress": "compress", "extract": "extract",
    "pin-toggle": "pin", "select-all": "select-all", "select-none": "select-none",
    "invert-selection": "invert-selection", "copy-path": "copy-path",
    "open-window": "open-new-tab", "create-shortcut": "copy", "send-to": "copy",
    "move-to": "cut", "copy-to": "copy", "move-to-choose": "cut", "copy-to-choose": "copy",
    "paste-shortcut": "paste", "new-doc": "new", "7z": "copy", "duplicate": "copy",
    "make-executable": "copy", "set-wallpaper": "copy", "customize-folder": "copy",
    "share-folder": "copy",
}

# Window actions that are always available (no selection rule): the ribbon
# and the menus may only use actions listed here or in ACTION_RULES.
UNGATED_ACTIONS = {
    "new-window", "terminal", "options", "close-window", "properties", "open-with",
    "nav-pane", "preview-pane", "details-pane", "split-view", "view", "sort", "sort-order", "show-ext",
    "show-hidden", "more-options", "ribbon-toggle", "refresh", "paste-into", "terminal-sel",
    "open-location-of", "properties-at", "terminal-at", "copy-path-at", "pin-at", "unpin",
    "open-location", "open-location-tab", "open-uri", "open-uri-location", "forget-recent",
    "empty-trash", "about", "whats-new", "new-tab", "undo", "sb-mount", "sb-eject", "sb-unmount", "drive-rename",
    "copy-name", "add-network", "net-edit", "net-remove", "share-wifi", "share-usb", "scan-phone",
}


# ---------------------------------------------------------------------- CSS

CSS = """
.hbf-titlebar { background: $window; padding: 0 0 0 10px; min-height: 46px; }
.hbf-titlebar tabbar, .hbf-titlebar tabbar > revealer > box {
    background: transparent; box-shadow: none; border: none; padding: 0; }
.hbf-titlebar tabbar tabbox { padding: 4px 0 0 0; min-height: 0; }
.hbf-titlebar tabbar tab { border-radius: 8px 8px 0 0; min-height: 42px; padding: 0 6px; margin: 0;
    background: transparent; box-shadow: none; }
.hbf-titlebar tabbar tab:hover { background: $nav_hover; }
.hbf-titlebar tabbar tab:selected, .hbf-titlebar tabbar tab:selected:hover {
    background: $surface; box-shadow: none; }
.hbf-titlebar tabbar tab .tab-title { font-size: 13px; }
.hbf-titlebar tabbar tab button.image-button { min-width: 20px; min-height: 20px; }
.hbf-titlebar tabbar tabbox > separator { opacity: 0.6; margin-top: 13px; margin-bottom: 9px; }
/* Windows-style caption buttons: flat, wide, square, red close on hover */
.hbf-titlebar windowcontrols { margin: 0; }
.hbf-titlebar windowcontrols > button { min-height: 34px; min-width: 52px; padding: 0; margin: 0;
    background: none; box-shadow: none; border-radius: 0; }
.hbf-titlebar windowcontrols > button > image { background: none; box-shadow: none; padding: 0;
    -gtk-icon-size: 24px; }
.hbf-titlebar windowcontrols > button:hover { background: alpha(currentColor, 0.09); }
.hbf-titlebar windowcontrols > button:active { background: alpha(currentColor, 0.15); }
.hbf-titlebar windowcontrols > button.close:hover { background: #c42b1c; color: white; }
.hbf-titlebar windowcontrols > button.close:active { background: #b22a1d; color: white; }
button.hbf-newtab { min-height: 34px; min-width: 26px; padding: 0; margin: 0 4px; border-radius: 5px; }
.hbf-titlebar tabbar .end-action, .hbf-titlebar tabbar .start-action { padding: 8px 0 0 0; }

.hbf-navbar { background: $surface; padding: 6px 10px; }
.hbf-cmdbar { background: $surface; padding: 4px 10px 6px 10px; border-bottom: 1px solid $divider; }
.hbf-cmdbar button.hb-tool, .hbf-cmdbar menubutton > button { min-height: 32px; }
.hbf-cmdbar .hbf-vsep { background: $divider; min-width: 1px; margin: 6px 6px; }
button.hbf-nav { background: none; border-radius: 5px; min-width: 32px; min-height: 32px; padding: 0; }
button.hbf-nav:hover { background: $nav_hover; }
button.hbf-nav:disabled { opacity: 0.35; }
menubutton.hbf-new > button { background: var(--accent-bg-color); color: var(--accent-fg-color);
    border-radius: 5px; padding: 4px 12px; }
menubutton.hbf-new > button:hover { filter: brightness(1.08); }
togglebutton.hb-tool:checked, button.hb-tool:checked { background: $nav_sel; }

.hbf-address { background: $entry; border: 1px solid $entry_border; border-radius: 5px;
    min-height: 32px; }
.hbf-address entry { background: transparent; border: none; box-shadow: none; outline: none;
    min-height: 30px; }
button.hbf-crumb, menubutton.hbf-crumb > button { background: none; border-radius: 4px;
    padding: 2px 6px; font-weight: normal; min-height: 26px; font-size: 13px; color: $text; }
button.hbf-crumb:hover, menubutton.hbf-crumb > button:hover { background: $nav_hover; }
.hbf-chevron { color: $faint; margin: 0 1px; }
searchentry.hbf-search { min-height: 32px; }

.hbf-body { background: $surface; }
.hbf-sidebar { background: $surface; border-right: 1px solid $divider; }
.hbf-sidebar list.hb-nav > row { min-height: 32px; }
.hbf-sidebar list.hb-nav > row.hbf-side-sep-row { min-height: 13px; padding: 0; background: none; }
.hbf-sidebar list.hb-nav > row.hbf-side-sep-row:hover { background: none; }
.hbf-pane { background: $surface; border-left: 1px solid $divider; }
.hbf-pane-title { font-size: 15px; font-weight: 600; }
.hbf-pane-value { font-size: 13px; }
.hbf-pin-mark { opacity: 0.55; }
.hbf-pane { border-top: 2px solid transparent; }
.hbf-pane-active { border-top-color: var(--accent-color); }
.hbf-pane-right { border-left: 1px solid alpha(currentColor, 0.12); }
.hbf-pane-head { padding: 2px 6px 2px 10px; font-size: 0.92em; opacity: 0.85; }
.hbf-side-end { min-width: 24px; min-height: 24px; padding: 0; opacity: 0.7; }
.hbf-side-end:hover { opacity: 1; }
.hbf-viewtoggle button { min-height: 22px; min-width: 26px; padding: 0 4px; border-radius: 4px; }
.hbf-viewtoggle button:checked { background: $nav_sel; }
.hbf-pkg { margin: 14px 12px; }
.hbf-pkg-state { font-size: 13px; font-weight: 600; color: var(--accent-color); }
.hbf-pkg-head { font-size: 13px; font-weight: 600; }
separator.hbf-sep, .hbf-sep { background: $divider; min-height: 1px; }
.hbf-status { background: $surface; padding: 3px 14px; min-height: 24px;
    border-top: 1px solid $divider; font-size: 12px; color: $dim; }
.hbf-status progressbar trough, .hbf-status progressbar progress { min-height: 4px; }

.hbf-view { background: $surface; }
columnview.hbf-table > listview > row { min-height: 30px; }
columnview.hbf-table > listview > row > cell { padding: 0 8px; }
columnview.hbf-table > listview > row:hover { background: $nav_hover; }
columnview.hbf-table > listview > row:selected { background: alpha(var(--accent-bg-color), 0.24); color: $text; }
columnview.hbf-table > header > button { font-size: 12px; color: $dim; padding: 4px 8px;
    border-right: 1px solid $divider; }
gridview.hbf-grid { background: transparent; padding: 8px; }
gridview.hbf-grid > child { border-radius: 6px; padding: 6px 2px; margin: 2px; }
gridview.hbf-grid > child:hover { background: $nav_hover; }
gridview.hbf-grid > child:selected { background: alpha(var(--accent-bg-color), 0.28); color: $text; }
.hbf-tile-label { font-size: 13px; }
.hbf-cell { font-size: 13px; }
.hbf-name label { font-size: 13px; }

.hbf-page { background: $surface; }
.hbf-hello { font-size: 26px; font-weight: 600; }
.hbf-section { font-size: 14px; font-weight: 600; margin-top: 18px; margin-bottom: 6px; }
flowbox.hbf-tiles > flowboxchild { border-radius: 8px; padding: 0; }
flowbox.hbf-tiles > flowboxchild:hover { background: $nav_hover; }
flowbox.hbf-tiles > flowboxchild:selected { background: $nav_sel; }
.hbf-qtile { padding: 10px 12px; }
.hbf-qtile-title { font-size: 14px; }
list.hbf-recent { background: transparent; }
list.hbf-recent > row { border-radius: 5px; min-height: 36px; }
list.hbf-recent > row:hover { background: $nav_hover; }
list.hbf-recent > row:selected { background: $nav_sel; color: $text; }
.hbf-recent-head { font-size: 12px; color: $dim; }
progressbar.hbf-bar trough { min-height: 8px; border-radius: 4px; background: $divider; }
progressbar.hbf-bar progress { min-height: 8px; border-radius: 4px; background: var(--accent-bg-color); }
progressbar.hbf-bar-mid progress { background: #e8a10c; }
progressbar.hbf-bar-warn progress { background: #e74856; }
.hbf-section-head { margin-top: 20px; margin-bottom: 8px; }
.hbf-section-text { font-size: 14px; font-weight: 600; }
.hbf-section-icon { color: $dim; }
separator.hbf-rule { background: $divider; min-height: 1px; margin-left: 6px; }
flowbox.hbf-cards > flowboxchild { background: $entry; border: 1px solid $border; border-radius: 10px;
    box-shadow: 0 1px 3px $shadow; }
flowbox.hbf-cards > flowboxchild:hover { background: $card_hover; }
/* 3D: light top edge, dark bottom edge, layered drop shadow, lift on hover */
flowbox.hbf-cards-folders > flowboxchild, flowbox.hbf-cards-drives > flowboxchild {
    box-shadow: inset 0 1px shade($entry, 1.3), inset 0 -2px alpha(black, 0.07),
                0 1px 1px alpha(black, 0.10), 0 4px 10px alpha(black, 0.10);
    transition: transform 160ms ease-out, box-shadow 160ms ease-out; }
flowbox.hbf-cards-folders > flowboxchild:hover, flowbox.hbf-cards-drives > flowboxchild:hover {
    transform: translateY(-2px);
    box-shadow: inset 0 1px shade($entry, 1.3), inset 0 -2px alpha(black, 0.07),
                0 2px 3px alpha(black, 0.10), 0 10px 22px alpha(black, 0.16); }
flowbox.hbf-cards-folders > flowboxchild:active, flowbox.hbf-cards-drives > flowboxchild:active {
    transform: translateY(0);
    box-shadow: inset 0 2px 4px alpha(black, 0.12), 0 1px 1px alpha(black, 0.08); }
flowbox.hbf-cards image { -gtk-icon-shadow: 0 2px 3px alpha(black, 0.28); }
/* accent-tinted cards: a light shade for Quick access, a deeper one for drives */
flowbox.hbf-cards-folders > flowboxchild { border-color: alpha(var(--accent-bg-color), 0.25);
    background-image: linear-gradient(180deg, alpha(white, 0.35), alpha(white, 0) 55%),
                      linear-gradient(135deg, alpha(shade(var(--accent-bg-color), 1.25), 0.22),
                                              alpha(shade(var(--accent-bg-color), 1.25), 0.06)); }
flowbox.hbf-cards-drives > flowboxchild { border-color: alpha(shade(var(--accent-bg-color), 0.7), 0.30);
    background-image: linear-gradient(180deg, alpha(white, 0.35), alpha(white, 0) 55%),
                      linear-gradient(135deg, alpha(shade(var(--accent-bg-color), 0.7), 0.06),
                                              alpha(shade(var(--accent-bg-color), 0.7), 0.24)); }
flowbox.hbf-cards-folders > flowboxchild:hover, flowbox.hbf-cards-drives > flowboxchild:hover {
    border-color: alpha(var(--accent-bg-color), 0.55); }
flowbox.hbf-cards > flowboxchild:selected { background: alpha(var(--accent-bg-color), 0.14);
    border-color: alpha(var(--accent-bg-color), 0.55); }
flowbox.hbf-cards .hbf-qtile { padding: 12px 14px; }
flowbox.hbf-cards .hbf-qtile-title { font-weight: 600; }
flowbox.hbf-cards progressbar.hbf-bar trough, flowbox.hbf-cards progressbar.hbf-bar progress {
    min-height: 10px; border-radius: 5px; }
flowbox.hbf-cards progressbar.hbf-bar progress { background: #2f7de1; }
flowbox.hbf-cards progressbar.hbf-bar-mid progress { background: #e8a10c; }
flowbox.hbf-cards progressbar.hbf-bar-warn progress { background: #e74856; }
.hbf-pct { font-size: 12px; font-weight: 600; color: $dim; }
.hbf-pct-mid { color: #c27c00; }
.hbf-pct-warn { color: #d13438; }
popover.hbf-rename > contents { padding: 4px; }
list.hbf-apps { background: transparent; }
list.hbf-apps > row { border-radius: 5px; }
.hbf-prop-name { font-size: 16px; font-weight: 600; }

.hbf-ribbon { background: $surface; border-bottom: 1px solid $divider; }
.hbf-ribbon-tabs { padding: 0 6px; border-bottom: 1px solid $divider; }
button.hbf-ribbon-tab { background: none; border-radius: 0; min-height: 26px; padding: 2px 16px;
    font-size: 12px; box-shadow: none; border-bottom: 2px solid transparent; }
button.hbf-ribbon-tab:hover { background: $nav_hover; }
button.hbf-ribbon-tab:checked { background: none; color: var(--accent-color);
    border-bottom-color: var(--accent-bg-color); }
button.hbf-ribbon-file, button.hbf-ribbon-file:checked { background: var(--accent-bg-color);
    color: var(--accent-fg-color); border-bottom-color: transparent; }
button.hbf-ribbon-file:hover { background: mix(var(--accent-bg-color), white, 0.15); }
.hbf-ribbon-page { padding: 6px 8px 0 8px; min-height: 96px; }
.hbf-ribbon-group { padding: 0 6px; }
.hbf-ribbon-caption { font-size: 11px; color: $dim; margin: 3px 0 4px 0; }
.hbf-ribbon-sep { background: $divider; min-width: 1px; margin: 4px 2px 6px 2px; }
button.hbf-ribbon-btn, menubutton.hbf-ribbon-btn > button {
    background: none; border: 1px solid transparent; border-radius: 4px; box-shadow: none;
    padding: 2px 6px; font-weight: normal; }
button.hbf-ribbon-btn:hover, menubutton.hbf-ribbon-btn > button:hover {
    background: alpha(var(--accent-bg-color), 0.10); border-color: alpha(var(--accent-bg-color), 0.35); }
button.hbf-ribbon-btn:active, menubutton.hbf-ribbon-btn > button:active,
menubutton.hbf-ribbon-btn > button:checked {
    background: alpha(var(--accent-bg-color), 0.20); }
button.hbf-ribbon-btn:checked { background: alpha(var(--accent-bg-color), 0.16);
    border-color: alpha(var(--accent-bg-color), 0.45); }
.hbf-ribbon-big { min-width: 58px; padding-top: 4px; }
.hbf-ribbon-big label { font-size: 12px; }
.hbf-ribbon-small { min-height: 24px; }
.hbf-ribbon-small label, checkbutton.hbf-ribbon-check label { font-size: 12px; }
.hbf-ribbon-arrow { opacity: 0.7; }
button.hbf-ribbon-btn:disabled, menubutton.hbf-ribbon-btn > button:disabled { opacity: 0.5; }
button.hbf-ribbon-btn:disabled image.hbf-ribbon-icon,
menubutton.hbf-ribbon-btn > button:disabled image.hbf-ribbon-icon { filter: grayscale(1); }
.hbf-cut { opacity: 0.45; }
.hbf-cut, .hbf-copied { outline: 1px dashed alpha(var(--accent-bg-color), 0.9);
    outline-offset: -1px; border-radius: 4px; }
.hbf-preview-table { background: @view_bg_color; }
.hbf-cell { padding: 2px 6px; border-right: 1px solid alpha(currentColor, 0.1); border-bottom: 1px solid alpha(currentColor, 0.1); font-size: 11px; }
.hbf-cell-head { font-weight: bold; }
.hbf-preview-handle:hover { background: alpha(@accent_color, 0.35); }
.hbf-preview-text { font-size: 12px; background: transparent; }
.hbf-preview-text text { background: transparent; }
/* ---- Windows 10 design: flat, square, compact ---- */
window.hbf-win10, window.hbf-win10 > * { border-radius: 0; }
.hbf-win10 .hbf-titlebar { border-bottom: 1px solid $divider; }
.hbf-w10-title { background: var(--accent-bg-color); color: var(--accent-fg-color); min-height: 30px; }
.hbf-w10-title windowcontrols button { border-radius: 0; min-width: 44px; min-height: 30px; padding: 0;
  margin: 0; background: none; box-shadow: none; color: var(--accent-fg-color); }
.hbf-w10-title windowcontrols button > image { background: none; box-shadow: none;
  color: var(--accent-fg-color); }
.hbf-w10-title windowcontrols button:hover { background: alpha(white, 0.18); }
.hbf-w10-title windowcontrols button.close:hover { background: #e81123; }
.hbf-w10-tsep { background: alpha(currentColor, 0.5); min-width: 1px; min-height: 14px; }
.hbf-w10-tlabel { font-size: 12px; }
.hbf-win10 .hbf-navbar { padding: 4px 6px; border-bottom: 1px solid $divider; }
.hbf-win10 .hbf-navbar button.hbf-nav { border-radius: 0; min-width: 26px; min-height: 24px; }
.hbf-win10 .hbf-navbar entry, .hbf-win10 .hbf-navbar .hbf-search,
.hbf-win10 .hbf-navbar box.linked, .hbf-win10 .hbf-navbar button { border-radius: 0; }
.hbf-win10 .hbf-navbar entry { min-height: 24px; }
.hbf-win10 .hbf-ribbon { background: $surface; }
.hbf-win10 button.hbf-ribbon-tab { border-radius: 0; }
.hbf-win10 button.hbf-ribbon-file, .hbf-win10 button.hbf-ribbon-file:checked {
  background: var(--accent-bg-color); color: var(--accent-fg-color); }
.hbf-win10 .hbf-sidebar list.hb-nav > row { min-height: 24px; border-radius: 0; margin: 0;
  padding-top: 0; padding-bottom: 0; }
.hbf-win10 .hbf-sidebar list.hb-nav > row:selected,
.hbf-win10 .hbf-sidebar list.hb-nav > row:selected:hover {
  background: alpha(var(--accent-bg-color), 0.22); }
.hbf-win10 .hbf-sidebar .hb-nav-pill { opacity: 0; }
.hbf-win10 columnview.hbf-table > listview > row { border-radius: 0; }
.hbf-win10 columnview.hbf-table > listview > row:selected,
.hbf-win10 gridview.hbf-grid > child:selected {
  background: alpha(var(--accent-bg-color), 0.20); box-shadow: inset 0 0 0 1px alpha(var(--accent-bg-color), 0.45); }
.hbf-win10 gridview.hbf-grid > child { border-radius: 0; }
.hbf-win10 .hbf-page flowboxchild { border-radius: 0; }
.hbf-win10 .hbf-statusbar { min-height: 22px; }
/* ---- settings: interface style cards ---- */
button.hbo-design { padding: 4px; border-radius: 12px; }
button.hbo-design:checked { box-shadow: inset 0 0 0 2px var(--accent-bg-color);
  background: alpha(var(--accent-bg-color), 0.10); }
.hbo-thumb { background: $window; border: 1px solid $divider; }
.hbo-thumb-round { border-radius: 8px; }
.hbo-t-blue { background: var(--accent-bg-color); min-height: 9px; }
.hbo-t-ribbon { background: $surface; min-height: 22px; border-bottom: 1px solid $divider; }
.hbo-t-row { background: $entry; min-height: 7px; margin: 3px 6px; border: 1px solid $entry_border; }
.hbo-t-round { border-radius: 4px; }
.hbo-t-tabs { padding: 4px 8px 0 8px; min-height: 10px; }
.hbo-t-tab { background: $surface; min-width: 46px; border-radius: 4px 4px 0 0; }
.hbo-t-cmd { background: $surface; min-height: 10px; border-bottom: 1px solid $divider; }
.hbo-t-side { background: $surface; min-width: 34px; border-right: 1px solid $divider; }
.hbo-thumb-w12 { border-radius: 12px; }
.hbo-t-pill { border-radius: 99px; }
.hbo-t-ribcard { border-radius: 6px; margin-top: 2px; min-height: 18px; border-bottom: none; }
.hbo-t-cmdcard { border-radius: 4px; margin: 0 6px 3px 6px; border-bottom: none; }
.hbo-t-float { padding: 0 6px 6px 6px; }
.hbo-t-card { background: $surface; border-radius: 6px; border: none; }
button.hbo-swatch { min-width: 24px; min-height: 24px; padding: 2px; border-radius: 99px; }
button.hbo-swatch:checked { box-shadow: inset 0 0 0 2px currentColor; background: none; }
/* ---- storage overview (This PC) ---- */
.hbf-storage { padding: 4px 0; }
.hbf-donut-pct { font-size: 20px; font-weight: 700; }
.hbf-legend-dot { min-width: 10px; min-height: 10px; border-radius: 3px; }
.hbf-dot-accent { background: var(--accent-bg-color); }

/* Custom design: Windows 10 ribbon redrawn with floating rounded panels, pill controls */
window.hbf-custom .hbf-body { background: $window; padding: 0 10px 10px 10px; }
window.hbf-custom .hbf-top, window.hbf-custom .hbf-navbar,
window.hbf-custom .hbf-cmdbar { background: $window; border-bottom: none; }
window.hbf-custom .hbf-cmdbar { margin: 0 10px 8px 10px; padding: 4px 8px; border-radius: 14px;
    background: alpha(currentColor, 0.045); }
window.hbf-custom .hbf-sidebar { background: alpha(currentColor, 0.035); border: none;
    border-radius: 16px; margin-right: 8px; padding: 6px 0; }
window.hbf-custom .hbf-sidebar list.hb-nav > row { border-radius: 10px; }
window.hbf-custom .hbf-pane { background: $surface; border: none; border-radius: 16px;
    box-shadow: 0 1px 3px alpha(black, 0.14), 0 0 0 1px alpha(currentColor, 0.05); }
window.hbf-custom .hbf-address, window.hbf-custom .hbf-address-box,
window.hbf-custom entry, window.hbf-custom button.hbf-nav { border-radius: 999px; }
window.hbf-custom .hbf-status { background: $window; border-top: none; }
window.hbf-custom .hbf-ribbon { margin: 2px 10px 8px 10px; border: none; border-radius: 16px;
    background: $surface;
    box-shadow: 0 1px 3px alpha(black, 0.12), 0 0 0 1px alpha(currentColor, 0.05); }
window.hbf-custom .hbf-ribbon-tabs { padding: 6px 8px 2px 8px; border-bottom: 1px solid alpha(currentColor, 0.06); }
window.hbf-custom button.hbf-ribbon-tab { border-radius: 999px; min-height: 38px; padding: 0 18px; font-size: 14px;
    margin: 0 2px; }
window.hbf-custom button.hbf-ribbon-tab:checked { background: alpha(var(--accent-bg-color), 0.14); }
window.hbf-custom button.hbf-ribbon-file, window.hbf-custom button.hbf-ribbon-file:checked {
    background: var(--accent-bg-color); color: var(--accent-fg-color); }
/* Custom: simplified one-row ribbon */
/* Custom shading: accent-tinted glass top fading into the window, raised cards */
window.hbf-custom .hbf-top {
    background: linear-gradient(180deg, alpha(var(--accent-bg-color), 0.13),
                                alpha(var(--accent-bg-color), 0.04) 75%, transparent); }
window.hbf-custom .hbf-top .hbf-titlebar, window.hbf-custom .hbf-top .hbf-navbar,
window.hbf-custom .hbf-top .hbf-cmdbar { background: transparent; }
window.hbf-custom .hbf-titlebar tabbar tab:selected, window.hbf-custom .hbf-titlebar tabbar tab:selected:hover {
    background: $surface; box-shadow: 0 -1px 6px alpha(black, 0.10); }
window.hbf-custom .hbf-ribbon {
    box-shadow: 0 3px 10px alpha(black, 0.10), 0 1px 2px alpha(black, 0.08),
                0 0 0 1px alpha(currentColor, 0.05); }
window.hbf-custom .hbf-pane {
    box-shadow: 0 3px 12px alpha(black, 0.08), 0 0 0 1px alpha(currentColor, 0.05); }
window.hbf-custom .hbf-sidebar {
    background: linear-gradient(180deg, alpha(var(--accent-bg-color), 0.07), alpha(currentColor, 0.03)); }
window.hbf-custom .hbf-address-box, window.hbf-custom entry {
    box-shadow: 0 1px 3px alpha(black, 0.08), 0 0 0 1px alpha(currentColor, 0.06); }
window.hbf-custom button.hbf-ribbon-simple-btn:hover,
window.hbf-custom menubutton.hbf-ribbon-simple-btn > button:hover {
    background: linear-gradient(180deg, alpha(var(--accent-bg-color), 0.14), alpha(var(--accent-bg-color), 0.07)); }
window.hbf-custom .hbf-ribbon-row { padding: 4px 8px 6px 8px; }
/* Custom: bigger click targets in the ribbon and the quick line */
window.hbf-custom .hbf-ribbon button.hbf-ribbon-small,
window.hbf-custom .hbf-ribbon menubutton.hbf-ribbon-small > button {
  min-height: 32px; padding: 2px 10px; border-radius: 8px; }
window.hbf-custom .hbf-ribbon .hbf-ribbon-small label { font-size: 13px; }
window.hbf-custom .hbf-ribbon button.hbf-ribbon-big,
window.hbf-custom .hbf-ribbon menubutton.hbf-ribbon-big > button {
  min-width: 72px; padding: 4px 8px; border-radius: 10px; }
window.hbf-custom .hbf-quick-line button.hbf-ribbon-simple-btn,
window.hbf-custom .hbf-quick-line menubutton.hbf-ribbon-simple-btn > button {
  min-height: 40px; min-width: 40px; padding: 2px 6px; }
window.hbf-custom .hbf-quick-line { border-top: 1px solid alpha(currentColor, 0.07); padding-top: 6px; }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-tabs.hbf-ribbon-tabline { margin: 6px 8px 0 8px; }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-tabs { padding: 0; border: none; }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-page { padding: 0 4px; min-height: 0; }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-sep { margin: 6px 6px; }
/* hybrid bar: segmented tab pill + soft command clusters */
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-tabs {
  background: alpha(currentColor, 0.06); border-radius: 999px; padding: 3px; }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-tab {
  border-radius: 999px; min-height: 30px; padding: 0 16px; margin: 0; border: none;
  box-shadow: none; background: transparent; font-weight: 600; }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-tab:checked {
  background: $surface; color: var(--accent-color);
  box-shadow: 0 1px 4px alpha(black, 0.14), 0 0 0 1px alpha(currentColor, 0.04); }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-tab.hbf-ribbon-file {
  background: var(--accent-bg-color); color: var(--accent-fg-color); margin-right: 3px; }
window.hbf-custom .hbf-ribbon-simple .hbf-ribbon-sep { opacity: 0; margin: 0 2px; }
window.hbf-custom .hbf-cluster {
  background: alpha(currentColor, 0.04); border-radius: 12px; padding: 2px;
  box-shadow: inset 0 0 0 1px alpha(currentColor, 0.05); }
window.hbf-custom .hbf-cluster-end { margin-left: 8px;
  background: alpha(var(--accent-bg-color), 0.07); }
window.hbf-custom .hbf-cluster button.hbf-ribbon-simple-btn,
window.hbf-custom .hbf-cluster menubutton.hbf-ribbon-simple-btn > button { border-radius: 10px; }
window.hbf-custom .hbf-cluster-end togglebutton:checked, window.hbf-custom .hbf-cluster-end button:checked {
  background: alpha(var(--accent-bg-color), 0.22); }
window.hbf-custom button.hbf-ribbon-simple-btn:disabled,
window.hbf-custom menubutton.hbf-ribbon-simple-btn > button:disabled { filter: none; }
window.hbf-custom .hbf-ribbon-simple-btn:disabled image { opacity: 0.5; -gtk-icon-filter: none; }
window.hbf-custom .hbf-ribbon-simple-btn:disabled label { opacity: 0.55; }
window.hbf-custom button.hbf-ribbon-simple-btn, window.hbf-custom menubutton.hbf-ribbon-simple-btn > button {
  min-height: 34px; min-width: 34px; padding: 2px 6px; }
window.hbf-custom .hbf-ribbon-simple-btn label { font-size: 13px; }
/* merged right-click menu: bigger, bolder icon row */
popover.hbf-merged-menu .horizontal-buttons button,
popover.hbf-merged-menu .horizontal-buttons modelbutton { min-height: 38px; min-width: 44px; }
popover.hbf-merged-menu .horizontal-buttons image { -gtk-icon-size: 24px; }
window.hbf-custom button.hbf-ribbon-btn, window.hbf-custom menubutton.hbf-ribbon-btn > button {
    border-radius: 10px; }

/* Compact layout density */
window.hbf-compact .hbf-sidebar list.hb-nav > row { min-height: 26px; }
window.hbf-compact columnview > listview > row { min-height: 0; }
window.hbf-compact columnview > listview > row > cell { padding-top: 1px; padding-bottom: 1px; }
window.hbf-compact gridview > child { padding: 3px; }
window.hbf-compact .hbf-cmdbar button.hb-tool, window.hbf-compact .hbf-cmdbar menubutton > button {
    min-height: 26px; }
window.hbf-compact .hbf-navbar { padding: 3px 10px; }
.hbf-dot-free { background: alpha(currentColor, 0.15); }
.hbf-dot-total { background: alpha(currentColor, 0.45); }

/* The open tab, in every design: raised, an accent line on top, bold title;
   the other tabs step back */
window.hb-window .hbf-titlebar tabbar tab:selected,
window.hb-window .hbf-titlebar tabbar tab:selected:hover {
    box-shadow: inset 0 3px var(--accent-bg-color), 0 0 0 1px alpha(currentColor, 0.09); }
window.hb-window .hbf-titlebar tabbar tab:selected .tab-title { font-weight: 700; }
window.hb-window .hbf-titlebar tabbar tab:not(:selected) { opacity: 0.68; }
window.hb-window .hbf-titlebar tabbar tab:not(:selected):hover { opacity: 1; }
"""


# ---------------------------------------------------------------------- window


class TabStrip(Gtk.Box):
    """Title-bar row whose tab bar is as wide as its tabs (up to the free space),
    so the + new-tab button (the bar's end widget) sits right after the last tab.
    AdwTabBar's own natural width is too small for that, hence the manual layout."""
    TAB_W = 220
    END_W = 44

    def __init__(self, bar, view, **kw):
        super().__init__(**kw)
        self.bar, self.view = bar, view
        # GTK calls a layout manager instead of size_allocate, so drop it
        self.set_layout_manager(None)

    def do_measure(self, orientation, for_size):
        kids = [c for c in self if c.get_visible()]
        sizes = [c.measure(orientation, -1)[:2] for c in kids]
        if orientation == Gtk.Orientation.HORIZONTAL:
            gap = self.get_spacing() * max(0, len(kids) - 1)
            return (sum(s[0] for s in sizes) + gap, sum(s[1] for s in sizes) + gap, -1, -1)
        return (max((s[0] for s in sizes), default=0), max((s[1] for s in sizes), default=0), -1, -1)

    def do_size_allocate(self, width, height, baseline):
        kids = [c for c in self if c.get_visible()]
        sp = self.get_spacing()
        fixed = [c for c in kids if c is not self.bar and not c.get_hexpand()]
        used = sum(c.measure(Gtk.Orientation.HORIZONTAL, -1)[1] for c in fixed) + sp * (len(kids) - 1)
        bar_min = self.bar.measure(Gtk.Orientation.HORIZONTAL, -1)[0]
        want = self.view.get_n_pages() * self.TAB_W + self.END_W
        bar_w = max(bar_min, min(want, width - used))
        rest = max(0, width - used - bar_w)
        x = 0
        for c in kids:
            if c is self.bar:
                w = bar_w
            elif c.get_hexpand():
                w = rest
            else:
                w = c.measure(Gtk.Orientation.HORIZONTAL, -1)[1]
            pt = Graphene.Point()
            pt.init(x, 0)
            c.allocate(w, height, -1, Gsk.Transform().translate(pt))
            x += w + sp

class FilesWindow(HarborWindow):
    def __init__(self, app, locations=None):
        s = app.settings
        super().__init__(app, APP_NAME, width=int(s.get("width") or 1200),
                         height=int(s.get("height") or 760), icon=ICON)
        self.app = app
        self.settings = s
        self.toolbar.remove(self.header)
        if s.get("maximized"):
            self.maximize()
        self._popover = None
        self._search_guard = False
        self._typeahead = ("", 0.0)
        self._details_id = 0
        self._undo = []
        self._menu_ctx = None
        self._options = None
        self.split_tab = None
        self._split_active = False
        self._build()
        self.ops = Operations(self)
        self._install_actions()
        self._install_keys()
        if not locations and s.get("restore_tabs") and s.get("last_tabs") \
                and not app.files_windows_except(self):
            locations = [(loc, None) for loc in s.get("last_tabs")[:20] if isinstance(loc, str)]
        for loc, sel in (locations or [(fc.start_location(s), None)]):
            self.open_arg(loc, sel, new_tab=True)
        # Start with focus in the file list, like Explorer. Otherwise GTK focuses
        # the sidebar on first show, and a sidebar with no row lit (any folder
        # without its own row, e.g. one opened from a desktop icon) selects its
        # first row, Home, and navigates away from the folder.
        first = self.tab()
        if first is not None and first.stack.get_visible_child_name() == "view":
            v = first.view
            self.set_focus(v.cv if v.view == "details" else v.grid)
        self.connect("close-request", self._on_close_request)
        self.update_actions()

    # ------------------------------------------------------------ layout
    def _build(self):
        # 1. tab strip (also the title bar)
        self.tab_view = Adw.TabView(hexpand=True, vexpand=True)
        sc = Adw.TabViewShortcuts
        self.tab_view.set_shortcuts(sc.CONTROL_TAB | sc.CONTROL_SHIFT_TAB | sc.CONTROL_PAGE_UP
                                    | sc.CONTROL_PAGE_DOWN | sc.ALT_DIGITS | sc.ALT_ZERO)
        self.tab_view.connect("notify::selected-page", lambda *_: self._on_switch())
        self.tab_view.connect("close-page", self._on_close_page)
        # not hexpand: the bar is only as wide as its tabs, so the + (its end
        # widget) sits right after the last tab like a browser; a spacer fills the rest
        self.tab_bar = Adw.TabBar(view=self.tab_view, autohide=False, expand_tabs=False,
                                  hexpand=False)
        newtab = Gtk.Button(icon_name="list-add-symbolic", css_classes=["flat", "hbf-newtab"],
                            tooltip_text="New tab (Ctrl+T)", valign=Gtk.Align.CENTER)
        newtab.connect("clicked", lambda *_: self.new_tab())
        self.tab_bar.set_end_action_widget(newtab)
        tbox = TabStrip(self.tab_bar, self.tab_view, css_classes=["hbf-titlebar"], spacing=6)
        icon = Gtk.Image(icon_name=ICON, pixel_size=16, valign=Gtk.Align.CENTER,
                         margin_top=4, margin_end=4)
        tbox.append(icon)
        tbox.append(self.tab_bar)
        tbox.append(Gtk.Box(hexpand=True))
        self.tab_view.connect("notify::n-pages", lambda *_: tbox.queue_allocate())
        ctl = Gtk.WindowControls(side=Gtk.PackType.END, decoration_layout=":minimize,maximize,close",
                                 valign=Gtk.Align.START)
        tbox.append(ctl)
        self.tab_icon, self.tab_ctl = icon, ctl
        self.tab_row = Gtk.WindowHandle(child=tbox)
        self.tab_view.connect("notify::n-pages", lambda *_: self._sync_tab_row())
        # every top bar lives in one box so the two designs can reorder them
        self.top = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, css_classes=["hbf-top"])
        self.toolbar.add_top_bar(self.top)
        # Windows 10 title bar: icon | folder name | window buttons
        w10 = Gtk.Box(css_classes=["hbf-w10-title"], spacing=8)
        w10.append(Gtk.Image(icon_name=ICON, pixel_size=16, valign=Gtk.Align.CENTER,
                             margin_start=8))
        w10.append(Gtk.Box(css_classes=["hbf-w10-tsep"], valign=Gtk.Align.CENTER))
        self.w10_label = Gtk.Label(xalign=0, hexpand=True, ellipsize=Pango.EllipsizeMode.END,
                                   css_classes=["hbf-w10-tlabel"])
        w10.append(self.w10_label)
        w10.append(Gtk.WindowControls(side=Gtk.PackType.END,
                                      decoration_layout=":minimize,maximize,close"))
        self.w10_title = Gtk.WindowHandle(child=w10)
        self.connect("notify::title", lambda *_: self.w10_label.set_label(
            (self.get_title() or "").rsplit(" - %s" % APP_NAME, 1)[0]))
        self.top.append(self.w10_title)
        self.top.append(self.tab_row)

        # 2. navigation row
        nav = Gtk.Box(spacing=4, css_classes=["hbf-navbar"])

        def navbtn(icon, action, tip):
            b = Gtk.Button(icon_name=icon, action_name=action, tooltip_text=tip,
                           css_classes=["hbf-nav"])
            nav.append(b)
            return b
        navbtn("go-previous-symbolic", "win.back", "Back (Alt+Left)")
        navbtn("go-next-symbolic", "win.forward", "Forward (Alt+Right)")
        self.up_btn = navbtn("go-up-symbolic", "win.up", "Up (Alt+Up)")
        self.refresh_btn = navbtn("view-refresh-symbolic", "win.refresh", "Refresh (F5)")
        self.address = AddressBar(self)
        self.address.set_margin_start(6)
        nav.append(self.address)
        self.nav = nav
        self.search = Gtk.SearchEntry(placeholder_text="Search", width_request=260,
                                      css_classes=["hb-search", "hbf-search"], search_delay=400)
        self.search.connect("search-changed", self._on_search_changed)
        self.search.connect("activate", self._on_search_changed)
        self.search.connect("stop-search", lambda *_: self._cancel_search())
        nav.append(self.search)
        self.top.append(nav)

        # 3. command bar
        from .taskmgr_ui import menu_tool_button, tool_button
        cmd = Gtk.Box(spacing=2, css_classes=["hbf-cmdbar"])
        newb = menu_tool_button("list-add-symbolic", "New", fm.new_menu())
        newb.add_css_class("hbf-new")
        newb.set_tooltip_text("Create a new item")
        cmd.append(newb)
        cmd.append(Gtk.Box(css_classes=["hbf-vsep"]))
        for icon, action, tip in (("edit-cut-symbolic", "win.cut", "Cut (Ctrl+X)"),
                                  ("edit-copy-symbolic", "win.copy", "Copy (Ctrl+C)"),
                                  ("edit-paste-symbolic", "win.paste", "Paste (Ctrl+V)"),
                                  ("document-edit-symbolic", "win.rename", "Rename (F2)"),
                                  ("user-trash-symbolic", "win.delete", "Delete (Delete)")):
            cmd.append(Gtk.Button(icon_name=icon, action_name=action, tooltip_text=tip,
                                  css_classes=["hb-tool"]))
        self.share_btn = menu_tool_button("send-to-symbolic", "Share", fm.share_menu())
        self.share_btn.set_tooltip_text("Share over Wi-Fi with your phone")
        cmd.append(self.share_btn)
        self.restore_btn = tool_button("edit-undo-symbolic", "Restore")
        self.restore_btn.set_action_name("win.restore")
        cmd.append(self.restore_btn)
        self.empty_btn = tool_button("user-trash-full-symbolic", "Empty trash")
        self.empty_btn.set_action_name("win.empty-trash")
        cmd.append(self.empty_btn)
        cmd.append(Gtk.Box(css_classes=["hbf-vsep"]))
        self.sort_btn = menu_tool_button("view-sort-descending-symbolic", "Sort", fm.sort_menu())
        cmd.append(self.sort_btn)
        self.view_btn = menu_tool_button("view-grid-symbolic", "View", fm.view_menu())
        cmd.append(self.view_btn)
        cmd.append(Gtk.Box(css_classes=["hbf-vsep"]))
        self.more_btn = Gtk.MenuButton(icon_name="view-more-symbolic", css_classes=["hb-tool"],
                                       menu_model=fm.more_menu(), tooltip_text="See more")
        self.more_btn.set_has_frame(False)
        cmd.append(self.more_btn)
        cmd.append(Gtk.Box(hexpand=True))
        self.split_btn = Gtk.ToggleButton(icon_name="view-dual-symbolic", css_classes=["hb-tool"],
                                          action_name="win.split-view",
                                          tooltip_text="Two folders side by side (F3)")
        cmd.append(self.split_btn)
        det_box = Gtk.Box(spacing=8)
        det_box.append(Gtk.Image(icon_name="dialog-information-symbolic", pixel_size=16))
        det_box.append(Gtk.Label(label="Details"))
        self.details_btn = Gtk.ToggleButton(child=det_box, css_classes=["hb-tool"],
                                            action_name="win.details-pane",
                                            tooltip_text="Show the details pane")
        cmd.append(self.details_btn)
        prev_box = Gtk.Box(spacing=8)
        prev_box.append(Gtk.Image(icon_name="view-paged-symbolic", pixel_size=16))
        prev_box.append(Gtk.Label(label="Preview"))
        self.preview_btn = Gtk.ToggleButton(child=prev_box, css_classes=["hb-tool"],
                                            action_name="win.preview-pane",
                                            tooltip_text="Show the preview pane (Alt+P)")
        cmd.append(self.preview_btn)
        cmd.append(Gtk.Box(css_classes=["hbf-vsep"]))
        gear = Gtk.Button(icon_name="emblem-system-symbolic", action_name="win.options",
                          tooltip_text="Settings (Ctrl+,)", css_classes=["hb-tool"])
        gear.set_has_frame(False)
        cmd.append(gear)
        self.cmdbar = cmd
        self.top.append(cmd)
        self.ribbon = None
        self.ribbon_slot = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        self.top.append(self.ribbon_slot)
        self._apply_command_bar()

        # body: sidebar | tabs | details pane | preview pane
        from .files_pages import DetailsPane
        from .files_preview import PreviewPane
        self.sidebar = fsb.Sidebar(self)
        self.sidebar.connect("open", lambda _s, loc, nt: self.open_location(loc, nt))
        self.sidebar.set_visible(bool(self.settings.get("nav_pane")))
        self.details = DetailsPane(self)
        self.preview = PreviewPane(self)
        self.details.set_visible(bool(self.settings.get("details_pane")))
        self.preview.set_visible(bool(self.settings.get("preview_pane")))
        body = Gtk.Box(css_classes=["hbf-body"])
        body.append(self.sidebar)
        # two panes side by side: the tabs on the left, one extra folder on the right
        self.split_tab = None
        self._split_active = False
        self.split_paned = Gtk.Paned(hexpand=True, vexpand=True, shrink_start_child=False,
                                     shrink_end_child=False, resize_end_child=True)
        left = Gtk.Box(hexpand=True, vexpand=True, css_classes=["hbf-pane"])
        left.append(self.tab_view)
        self._watch_pane(left, False)
        self.split_left = left
        self.split_paned.set_start_child(left)
        body.append(self.split_paned)
        body.append(self.details)
        body.append(self.preview)
        self.set_body(body)

        # status bar with the operations area
        status = Gtk.Box(spacing=12, css_classes=["hbf-status"])
        vbox = Gtk.Box(css_classes=["linked", "hbf-viewtoggle"], valign=Gtk.Align.CENTER)
        self._vt_list = Gtk.ToggleButton(icon_name="view-list-symbolic", css_classes=["flat"],
                                         tooltip_text="Details (list)")
        self._vt_grid = Gtk.ToggleButton(icon_name="view-grid-symbolic", css_classes=["flat"],
                                         tooltip_text="Icons (grid)", group=self._vt_list)
        self._vt_list.connect("toggled", self._on_view_toggle, "details")
        self._vt_grid.connect("toggled", self._on_view_toggle, "grid")
        vbox.append(self._vt_list)
        vbox.append(self._vt_grid)
        self._sync_view_toggle(self.settings.get("view"))
        status.append(vbox)
        from .files_storage import storage_button
        self.storage_btn = storage_button(self._storage_mounts)
        self.storage_btn.set_visible(bool(self.settings.get("show_storage")))
        status.append(self.storage_btn)
        self.status_label = Gtk.Label(xalign=0, hexpand=True)
        status.append(self.status_label)
        self.ops_box = Gtk.Box(spacing=8, visible=False)
        self.ops_label = Gtk.Label(ellipsize=3, max_width_chars=40)
        self.ops_bar = Gtk.ProgressBar(width_request=160, valign=Gtk.Align.CENTER)
        show_win = Gtk.Button(icon_name="window-new-symbolic", css_classes=["flat"],
                              tooltip_text="Show transfer window", valign=Gtk.Align.CENTER)
        show_win.connect("clicked", lambda *_: self.ops.show_transfer_window())
        cancel = Gtk.Button(icon_name="process-stop-symbolic", css_classes=["flat"],
                            tooltip_text="Cancel all operations", valign=Gtk.Align.CENTER)
        cancel.connect("clicked", lambda *_: self.ops.cancel_all())
        for w in (self.ops_label, self.ops_bar, show_win, cancel):
            self.ops_box.append(w)
        status.append(self.ops_box)
        self.status_bar = status
        status.set_visible(bool(self.settings.get("show_status_bar")))
        self.toolbar.add_bottom_bar(status)

    # ------------------------------------------------------------ tabs
    def tab(self):
        if self.split_tab is not None and self._split_active:
            return self.split_tab
        page = self.tab_view.get_selected_page()
        return page.get_child() if page is not None else None

    def tabs(self):
        out = [self.tab_view.get_nth_page(i).get_child()
               for i in range(self.tab_view.get_n_pages())]
        if self.split_tab is not None:
            out.append(self.split_tab)
        return out

    def _wire_tab(self, tab):
        tab.connect("changed", self._on_tab_changed)
        tab.view.set_single_click(self.settings.get("click_to_open") == "single")
        tab.view.cv.get_sorter().connect("changed", lambda *_: self._on_header_sort(tab))

    # ------------------------------------------------------------ two panes
    def _watch_pane(self, widget, right):
        """Clicking or focusing a pane makes it the one the toolbar acts on."""
        focus = Gtk.EventControllerFocus()
        focus.connect("enter", lambda *_: self._set_active_pane(right))
        widget.add_controller(focus)
        click = Gtk.GestureClick(button=0, propagation_phase=Gtk.PropagationPhase.CAPTURE)
        click.connect("pressed", lambda *_: self._set_active_pane(right))
        widget.add_controller(click)

    def _set_active_pane(self, right):
        right = bool(right and self.split_tab is not None)
        if right == self._split_active:
            return
        self._split_active = right
        self._mark_panes()
        self._sync_window()

    def _mark_panes(self):
        on = self.split_tab is not None
        for w, active in ((self.split_left, not self._split_active),
                          (getattr(self, "split_right", None), self._split_active)):
            if w is None:
                continue
            if on and active:
                w.add_css_class("hbf-pane-active")
            else:
                w.remove_css_class("hbf-pane-active")

    def toggle_split(self, on=None):
        on = self.split_tab is None if on is None else on
        if on and self.split_tab is None:
            cur = self.tab()
            tab = Tab(self, (cur.location if cur is not None and cur.location else None)
                      or fc.start_location(self.settings))
            self._wire_tab(tab)
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, hexpand=True, vexpand=True,
                          css_classes=["hbf-pane", "hbf-pane-right"])
            head = Gtk.Box(spacing=6, css_classes=["hbf-pane-head"])
            self.split_title = Gtk.Label(xalign=0, hexpand=True, ellipsize=3)
            head.append(Gtk.Image(icon_name="view-dual-symbolic"))
            head.append(self.split_title)
            close = Gtk.Button(icon_name="window-close-symbolic", tooltip_text="Close this pane (F3)",
                               css_classes=["flat", "circular"])
            close.connect("clicked", lambda *_: self.toggle_split(False))
            head.append(close)
            box.append(head)
            box.append(tab)
            self._watch_pane(box, True)
            self.split_right = box
            self.split_tab = tab
            self.split_paned.set_end_child(box)
            w = self.split_paned.get_width() or self.get_width() or 1000
            self.split_paned.set_position(max(240, w // 2))
            self._sync_page(tab)
            self._split_active = True
            GLib.idle_add(lambda: (tab.view.focus_view(), False)[1])
        elif not on and self.split_tab is not None:
            self.split_tab.view.stop_search()
            self.split_paned.set_end_child(None)
            self.split_tab = self.split_right = None
            self._split_active = False
        self._set_state("split-view", GLib.Variant("b", self.split_tab is not None))
        self._mark_panes()
        self._sync_window()

    def new_tab(self, location=None, select=True):
        tab = Tab(self, location or fc.start_location(self.settings))
        page = self.tab_view.append(tab)
        tab.page = page
        self._wire_tab(tab)
        self._sync_page(tab)
        if select:
            self.tab_view.set_selected_page(page)
            GLib.idle_add(lambda: (tab.view.focus_view() if self.tab() is tab
                                   and tab.stack.get_visible_child_name() == "view" else None,
                                   False)[1])
        return tab

    def close_tab(self, tab=None):
        tab = tab or self.tab()
        if tab is not None and tab is self.split_tab:
            self.toggle_split(False)
        elif tab is not None:
            self.tab_view.close_page(tab.page)

    def _on_close_page(self, view, page):
        tab = page.get_child()
        tab.view.stop_search()
        view.close_page_finish(page, True)
        if view.get_n_pages() == 0:
            GLib.idle_add(lambda: (self.close(), False)[1])
        return True

    def _sync_page(self, tab):
        if tab is self.split_tab and tab is not None:
            self.split_title.set_label(tab.title())
            self.split_title.set_tooltip_text(tab.folder_path() or tab.title())
            return
        if tab.page is None:
            return
        tab.page.set_title(tab.title())
        tab.page.set_icon(Gio.ThemedIcon.new(files_icons.themed(tab.icon())))
        tab.page.set_tooltip(tab.folder_path() or tab.title())

    def _on_tab_changed(self, tab):
        self._sync_page(tab)
        if tab is self.tab():
            self._sync_window()

    def _on_switch(self):
        if self._split_active:
            self._split_active = False
            self._mark_panes()
        self._sync_window()

    def _sync_window(self):
        tab = self.tab()
        if tab is None:
            return
        self.set_title("%s - %s" % (tab.title(), APP_NAME))
        self.address.set_tab(tab)
        self._search_guard = True
        if self.search.get_text() != (tab.search_query or ""):
            self.search.set_text(tab.search_query or "")
        self._search_guard = False
        place = tab.title() if not tab.search_query else fc.location_title(tab.location)
        if tab.location == fc.THIS_PC or tab.location == fc.HOME_PAGE:
            place = "My files"
        self.search.set_placeholder_text("Search %s" % place)
        self.sidebar.sync(tab.location)
        self.update_actions()
        self._update_status()
        self._queue_details()

    # ------------------------------------------------------------ opening
    def open_location(self, location, new_tab=False):
        if not location:
            return
        if isinstance(location, str) and location.startswith("/"):
            location = fc.location_for(location)
        elif location == "trash":
            location = fc.TRASH_URI
        tab = self.tab()
        if new_tab or tab is None:
            self.new_tab(location, select=tab is None or not new_tab or True)
        else:
            tab.navigate(location)
            if tab.stack.get_visible_child_name() == "view":
                tab.view.focus_view()

    def open_arg(self, location, select_path=None, new_tab=False):
        if new_tab or self.tab() is None:
            tab = self.new_tab(location)
        else:
            tab = self.tab()
            tab.navigate(location)
        if select_path:
            tab.view.select_paths([select_path])

    def open_typed(self, text, cwd=None):
        """Address bar input; returns True when we went somewhere."""
        loc = fc.parse_location(text, cwd)
        if loc is None:
            return False
        if loc.startswith("/"):
            if not os.path.lexists(loc):
                self.notify_toast("Reefora Files can't find “%s”. Check the spelling and try "
                                  "again." % text.strip(), timeout=5)
                return False
            if not os.path.isdir(loc):
                self.open_arg(fc.location_for(os.path.dirname(loc)), loc)
                return True
        self.open_location(fc.location_for(loc))
        return True

    def open_uri(self, uri):
        """Open something from Recent (folder -> navigate, file -> app)."""
        g = Gio.File.new_for_uri(uri)

        def done(f, res):
            try:
                info = f.query_info_finish(res)
            except GLib.Error as e:
                self.notify_toast("Can't open this item: " + e.message, timeout=5)
                return
            if info.get_file_type() == Gio.FileType.DIRECTORY:
                self.open_location(uri)
            else:
                self.open_file(f, info.get_content_type() or "")
        g.query_info_async("standard::type,standard::content-type", Gio.FileQueryInfoFlags.NONE,
                           GLib.PRIORITY_DEFAULT, None, done)

    def open_file(self, gfile, content_type, app=None):
        name = gfile.get_basename() or gfile.get_uri()
        if is_executable_type(content_type):
            self.notify_toast("“%s” is a program. Reefora Files doesn't run programs; "
                              "start it from a terminal if you trust it." % name, timeout=6)
            return False
        if app is None and content_type and \
                Gio.AppInfo.get_default_for_type(content_type, False) is None:
            self.choose_app(gfile, content_type)
            return False
        if not gfile.is_native():
            # GIO's default for ftp://, sftp://... files is the scheme's
            # handler (often a web browser), not the file type's app. Copy the
            # file to a local cache first (sandboxed apps can't read gvfs
            # paths, and FTP reads through FUSE are slow), then open the copy
            # in the file type's app.
            if app is None and content_type:
                app = Gio.AppInfo.get_default_for_type(content_type, False)
            if _fstream().is_media(content_type) and fsb.phone_share_addr(gfile.get_uri()):
                return self._open_phone_media(gfile, content_type, app)
            return self._open_remote_copy(gfile, app)
        return self.launch(gfile.get_uri(), app)

    # ------------------------------------------------ big phone videos / music
    def _open_phone_media(self, gfile, content_type, app):
        """Big video or music on the phone: stream it or download it first
        (Settings > Behaviour > "Big phone videos and music")."""
        def got(f, res):
            try:
                size = f.query_info_finish(res).get_size()
            except GLib.Error:
                size = 0
            if not _fstream().wants_choice(content_type, size):
                self._open_remote_copy(gfile, app, temp=True)
                return
            choice = self.settings.get("remote_media")
            if choice == "stream":
                self._stream_phone(gfile, content_type, size, app)
            elif choice == "download":
                self._open_remote_copy(gfile, app, temp=True)
            else:
                self._ask_stream(gfile, content_type, size, app)
        gfile.query_info_async("standard::size", Gio.FileQueryInfoFlags.NONE,
                               GLib.PRIORITY_DEFAULT, None, got)
        return True

    def _ask_stream(self, gfile, content_type, size, app):
        name = gfile.get_basename() or "file"
        d = Adw.AlertDialog(
            heading="Play “%s”" % name,
            body="This file is %s and it's on the phone.\n\n"
                 "Stream: plays at once and you can skip around. The phone has to stay "
                 "on the same Wi-Fi while it plays.\n"
                 "Download and play: copies it to this PC first, then plays it. The copy is deleted when the player closes it."
                 % GLib.format_size(size))
        d.add_response("cancel", "Cancel")
        d.add_response("download", "Download and play")
        d.add_response("stream", "Stream")
        d.set_response_appearance("stream", Adw.ResponseAppearance.SUGGESTED)
        d.set_default_response("stream")
        d.set_close_response("cancel")
        remember = Gtk.CheckButton(label="Remember my choice (change it in Settings › Behaviour)")
        d.set_extra_child(remember)

        def answered(_d, resp):
            if resp == "cancel":
                return
            if remember.get_active():
                self.apply_setting("remote_media", resp)
            if resp == "stream":
                self._stream_phone(gfile, content_type, size, app)
            else:
                self._open_remote_copy(gfile, app, temp=True)
        d.connect("response", answered)
        d.present(self)

    def _stream_phone(self, gfile, content_type, size, app):
        name = gfile.get_basename() or "file"
        if app is None or not app.supports_uris():
            self.notify_toast("%s can't play from a link, so the file is downloaded first"
                              % (app.get_display_name() if app else "No player"), timeout=5)
            self._open_remote_copy(gfile, app, temp=True)
            return
        uri = gfile.get_uri()
        host, port = fsb.phone_share_addr(uri)
        path = _fstream().ftp_path(uri)
        if path is None:
            self._open_remote_copy(gfile, app, temp=True)
            return
        user = "harbor"

        def play(pin):
            url = _fstream().relay().add(host, port, user, pin, path, size, name, content_type)
            self.notify_toast("Streaming %s from the phone" % name, timeout=3)
            self.launch(url, app, recent=False)

        def verify(pin, again):
            def work():
                err = _fstream().check_login(host, port, user, pin)
                GLib.idle_add(after, err)

            def after(err):
                if err is None:
                    _fstream().remember_pin(host, port, pin)
                    play(pin)
                elif again:
                    _fstream().forget_pin(host, port)
                    self._ask_pin(name, err, lambda p: verify(p, False))
                else:
                    self.notify_toast("Can't stream from the phone: %s" % err, timeout=6)
                return False
            threading.Thread(target=work, daemon=True).start()
        pin = _fstream().pin_for(host, port)
        if pin:
            verify(pin, True)
        else:
            self._ask_pin(name, None, lambda p: verify(p, False))

    def _ask_pin(self, name, error, then):
        d = Adw.AlertDialog(
            heading="Phone PIN",
            body=("%s. " % error if error else "") +
                 "Type the PIN shown on the phone under Reefora Files › Connect to stream “%s”." % name)
        entry = Gtk.PasswordEntry(show_peek_icon=True, activates_default=True)
        d.set_extra_child(entry)
        d.add_response("cancel", "Cancel")
        d.add_response("play", "Stream")
        d.set_response_appearance("play", Adw.ResponseAppearance.SUGGESTED)
        d.set_default_response("play")
        d.set_close_response("cancel")

        def answered(_d, resp):
            pin = entry.get_text().strip()
            entry.set_text("")
            if resp == "play" and pin:
                then(pin)
        d.connect("response", answered)
        d.present(self)

    def _open_remote_copy(self, gfile, app, temp=False):
        """Copy a network file to the cache and open the copy.

        temp=True ("Download and play" for phone media): the copy goes to
        ~/.cache/harbor/play and is deleted as soon as no program has it open
        any more (checked every 3 s), so played videos don't pile up."""
        import hashlib
        name = gfile.get_basename() or "file"
        key = hashlib.sha1(gfile.get_uri().encode()).hexdigest()[:16]
        base = _fstream().play_dir() if temp else os.path.join(GLib.get_user_cache_dir(), "harbor", "remote")
        folder = os.path.join(base, key)
        os.makedirs(folder, exist_ok=True)
        dest = Gio.File.new_for_path(os.path.join(folder, name))
        self.notify_toast(("Downloading %s…" if temp else "Opening %s…") % name, timeout=2)

        def done(src, res):
            try:
                src.copy_finish(res)
            except GLib.Error as e:
                self.notify_toast("Can't open %s: %s" % (name, e.message), timeout=5)
                if temp:
                    _fstream().remove_copy(dest.get_path())
                return
            self.launch(dest.get_uri(), app)
            if temp and not common.DRY_RUN:
                self._watch_temp_copy(dest.get_path())
        gfile.copy_async(dest, Gio.FileCopyFlags.OVERWRITE, GLib.PRIORITY_DEFAULT,
                         None, None, done)
        return True

    def _watch_temp_copy(self, path):
        """Delete a played copy once the player closed it.

        Waits until a program has opened it (or 60 s pass), then deletes it
        the first time nobody has it open. Scans /proc in a thread."""
        started = time.monotonic()
        state = {"seen": False, "busy": False}

        def check():
            if state["busy"]:
                return True
            if not os.path.exists(path):
                return False
            state["busy"] = True

            def work():
                is_open = _fstream().open_by_anyone(path)
                GLib.idle_add(after, is_open)
            threading.Thread(target=work, daemon=True).start()
            return True

        def after(is_open):
            state["busy"] = False
            elapsed = time.monotonic() - started
            if is_open:
                state["seen"] = True
            elif state["seen"] or elapsed > 60:
                _fstream().remove_copy(path)
                GLib.source_remove(state["src"])
            return False
        state["src"] = GLib.timeout_add_seconds(3, check)

    def choose_app(self, gfile, content_type):
        from .files_pages import AppChooser
        AppChooser(self, gfile, content_type).present(self)

    def launch(self, uri, app=None, recent=True):
        """The one place that starts other apps (dry runs only log it).

        recent=False keeps the link out of Recent files (stream links hold a
        one-time token)."""
        if common.DRY_RUN:
            common.DRY_RUN_LOG.append(["open-with", app.get_id(), uri] if app else ["open", uri])
            print("[dry-run] open", uri, file=sys.stderr)
            return True
        ctx = self.get_display().get_app_launch_context()

        def done(src, res):
            try:
                if app is not None:
                    app.launch_uris_finish(res)
                else:
                    Gio.AppInfo.launch_default_for_uri_finish(res)
            except GLib.Error as e:
                self.notify_toast("Can't open this file: " + e.message, timeout=5)
                return
            if not recent:
                return
            try:
                Gtk.RecentManager.get_default().add_item(uri)
            except GLib.Error:
                pass
        if app is not None:
            app.launch_uris_async([uri], ctx, None, done)
        else:
            Gio.AppInfo.launch_default_for_uri_async(uri, ctx, None, done)
        return True

    def set_default_app(self, app, content_type):
        if common.DRY_RUN:
            common.DRY_RUN_LOG.append(["set-default", app.get_id(), content_type])
            return
        try:
            app.set_as_default_for_type(content_type)
        except GLib.Error as e:
            self.notify_toast("Can't change the default app: " + e.message)

    def open_items(self, tab, items, new_tab=False):
        if not items or tab.kind() == "trash":
            if items:
                self.notify_toast("Restore this item to open it")
            return
        dirs = [i for i in items if i.is_dir]
        files = [i for i in items if not i.is_dir]
        if len(dirs) == 1 and not files and not new_tab:
            tab.navigate(folder_location_of(dirs[0]))
            tab.view.focus_view()
            return
        for d in dirs:
            self.new_tab(folder_location_of(d), select=False)

        def go():
            for f in files:
                self.open_file(f.gfile, f.content_type)
        if len(files) > OPEN_CONFIRM_OVER:
            from .taskmgr_ui import confirm
            confirm(self, "Open %d files?" % len(files),
                    "Each file opens in its default app.", "Open all", go, destructive=False)
        else:
            go()

    def on_item_activated(self, tab, item):
        self.open_items(tab, [item])

    def on_middle_click(self, tab, item):
        if item is not None and item.is_dir and tab.kind() != "trash":
            self.new_tab(folder_location_of(item), select=False)

    # ------------------------------------------------------------ view callbacks
    def on_selection_changed(self, tab):
        if tab is self.tab():
            self.update_actions()
            self._update_status()
            self._queue_details()

    def on_contents_changed(self, tab):
        if tab is self.tab():
            self.update_actions()
            self._update_status()

    def on_drop(self, tab, files, dest, move):
        paths = [f.get_path() for f in files if f.get_path()]
        if not paths or dest is None or not dest.get_path():
            self.notify_toast("Can't drop these items here")
            return
        self.ops.transfer(paths, dest.get_path(), move=move,
                          on_done=lambda job: tab.view.select_paths(job.copied)
                          if dest.equal(tab.view.gfile or dest) else None)

    def on_context_menu(self, tab, x, y, item, classic=None):
        """Right-click menu. classic=None follows Settings > Right-click menu;
        True is "Show more options" / Shift+F10."""
        self.update_actions()
        kind = tab.kind()
        merged = False
        if classic is None:
            style = self.settings.get("menu_style")
            classic, merged = style == "classic", style == "merged"
        self._menu_ctx = (tab, x, y, item)
        can_paste = self.ops.can_paste()
        if item is None:
            path = tab.folder_path()
            pinned = bool(path) and fsb.is_pinned(self.settings, path)
            build = fm.classic_background_menu if classic or merged else fm.win11_background_menu
            m = build(kind, can_paste, tab.location, pinned)
        else:
            items = tab.view.selected_items() or [item]
            one = items[0]
            pinned = len(items) == 1 and one.is_dir and bool(one.path) \
                and fsb.is_pinned(self.settings, one.path)
            if merged:
                m = fm.merged_item_menu(kind, sel_dicts(items), can_paste, pinned,
                                        send_to=self.send_to_targets())
            elif classic:
                m = fm.classic_item_menu(kind, sel_dicts(items), can_paste, pinned,
                                         send_to=self.send_to_targets())
            else:
                m = fm.win11_item_menu(kind, sel_dicts(items), can_paste, pinned)
        return self.popup_menu(tab.view, x, y, m)

    def more_options(self):
        """Windows 11 menu > Show more options: the classic menu at the same spot."""
        ctx = self._menu_ctx
        if self._popover is not None:
            self._popover.popdown()
        if ctx is None:
            return
        tab, x, y, item = ctx
        if tab is not self.tab():
            return
        GLib.idle_add(lambda: (self.on_context_menu(tab, x, y, item, classic=True), False)[1])

    def menu_at_selection(self, classic=None):
        """Keyboard menu (Shift+F10 / Menu key) for the selection or the folder."""
        tab = self.tab()
        if tab is None or tab.kind() in ("home", "thispc"):
            return None
        sel = tab.view.selected_items()
        w = tab.view.get_width() or 600
        if sel:
            return self.on_context_menu(tab, min(w - 40, 160), 70, sel[0], classic=classic)
        return self.on_context_menu(tab, min(w - 40, 420), 220, None, classic=classic)

    def send_to_targets(self):
        removable = []
        try:
            for m in self.sidebar.vm.get_mounts():
                root = m.get_root()
                p = root.get_path() if root is not None else None
                if p and (m.can_eject() or m.can_unmount()) and not m.is_shadowed():
                    removable.append((fsb.mount_label(m), p))
        except (AttributeError, GLib.Error):
            pass
        return fc.send_to_targets(fc.home_dir(), fc.user_folder("Desktop"),
                                  fc.user_folder("Documents"), removable)

    def location_places(self):
        """Move to / Copy to: Quick access folders (label, path, icon)."""
        return [(q["label"], q["path"], q["icon"]) for q in fsb.quick_access(self.settings)]

    def _on_header_sort(self, tab):
        if tab is not self.tab():
            return
        field, desc = tab.view.current_sort()
        if (field, desc) != (self.settings.get("sort"), bool(self.settings.get("descending"))):
            self.settings.data["sort"] = field
            self.settings.set("descending", desc)
            self._set_state("sort", GLib.Variant("s", field))
            self._set_state("sort-order", GLib.Variant("s", "desc" if desc else "asc"))
            for t in self.tabs():
                if t is not tab:
                    t.view.set_sort(field, desc)

    def popup_menu(self, widget, x, y, menu):
        if self._popover is not None:
            self._popover.popdown()
        # NESTED: submenus (Send to, 7-Zip) cascade to the side like Windows,
        # instead of sliding over the main menu
        pop = Gtk.PopoverMenu.new_from_model_full(menu, Gtk.PopoverMenuFlags.NESTED)
        pop.set_has_arrow(False)
        if self.settings.get("menu_style") == "merged":
            pop.add_css_class("hbf-merged-menu")
        pop.set_halign(Gtk.Align.START)
        pop.set_parent(widget)
        rect = Gdk.Rectangle()
        rect.x, rect.y, rect.width, rect.height = int(x), int(y), 1, 1
        pop.set_pointing_to(rect)

        def closed(p):
            def drop():
                if p.get_parent() is not None:
                    p.unparent()
                if self._popover is p:
                    self._popover = None
                return False
            GLib.idle_add(drop)
        pop.connect("closed", closed)
        self._popover = pop
        pop.popup()
        return pop

    # ------------------------------------------------------------ status / details
    def _update_status(self):
        tab = self.tab()
        if tab is None:
            return
        kind = tab.kind()
        if kind in ("home", "thispc"):
            self.status_label.set_label("")
            return
        sel = tab.view.selected_items()
        n = len(tab.view.items())
        text = fc.status_text(n, len(sel), selection_size(sel))
        if tab.view.loading and tab.view.mode == "search":
            text += "  |  Searching…"
        self.status_label.set_label(text)

    def _queue_details(self):
        if self._details_id or not (self.details.get_visible() or self.preview.get_visible()):
            return

        def run():
            self._details_id = 0
            if self.details.get_visible():
                self.details.update(self.tab())
            if self.preview.get_visible():
                self.preview.update(self.tab())
            return False
        self._details_id = GLib.timeout_add(80, run)

    # ------------------------------------------------------------ actions
    def _act(self, name, cb, ptype=None):
        a = Gio.SimpleAction.new(name, GLib.VariantType.new(ptype) if ptype else None)
        if ptype:
            a.connect("activate", lambda _a, p: cb(p.unpack()))
        else:
            a.connect("activate", lambda *_: cb())
        self.add_action(a)
        return a

    def _stateful(self, name, state, cb):
        a = Gio.SimpleAction.new_stateful(
            name, None if state.get_type_string() == "b" else state.get_type(), state)
        if state.get_type_string() == "b":
            a.connect("activate", lambda act, _p: act.change_state(
                GLib.Variant("b", not act.get_state().unpack())))
        a.connect("change-state", lambda act, v: (act.set_state(v), cb(v.unpack())))
        self.add_action(a)
        return a

    def _set_state(self, name, value):
        a = self.lookup_action(name)
        if a is not None:
            a.set_state(value)

    def _install_actions(self):
        s = self.settings
        A = self._act
        A("back", lambda: self._with_tab(lambda t: t.back()))
        A("forward", lambda: self._with_tab(lambda t: t.forward()))
        A("up", lambda: self._with_tab(lambda t: t.up()))
        A("refresh", lambda: self._with_tab(lambda t: t.refresh()))
        A("new-tab", lambda: self.new_tab())
        A("close-tab", lambda: self.close_tab())
        A("new-window", lambda: self.app.new_window())
        A("edit-location", lambda: self.address.edit())
        A("focus-search", self._focus_search)
        A("new-folder", lambda: self.new_item("folder"))
        A("new-text", lambda: self.new_item("text"))
        A("new-empty", lambda: self.new_item("empty"))
        A("cut", lambda: self.clipboard_put(True))
        A("copy", lambda: self.clipboard_put(False))
        A("paste", self.paste)
        A("paste-into", self.paste_into)
        A("rename", self.rename)
        A("quick-look", lambda: __import__("harbor.files_quicklook",
                                          fromlist=["x"]).quick_look(self))
        A("space-usage", lambda: __import__("harbor.files_space",
                                           fromlist=["x"]).space_usage(self))
        A("delete", lambda: self.delete(False))
        A("delete-permanent", lambda: self.delete(True))
        A("restore", self.restore)
        A("empty-trash", self.empty_trash)
        A("open", lambda: self._with_tab(lambda t: self.open_items(t, t.view.selected_items())))
        A("open-tab", lambda: self._with_tab(
            lambda t: self.open_items(t, t.view.selected_items(), new_tab=True)))
        A("open-location-of", self.open_location_of)
        A("open-with-app", self.open_with_app, "s")
        A("open-with-other", self.open_with_other)
        A("open-location", lambda loc: self.open_location(loc), "s")
        A("open-location-tab", lambda loc: self.open_location(loc, True), "s")
        A("open-uri", self.open_uri, "s")
        A("open-uri-location", self.open_uri_location, "s")
        A("forget-recent", self.forget_recent, "s")
        A("select-all", lambda: self._with_tab(lambda t: t.view.select_all()))
        A("select-none", lambda: self._with_tab(lambda t: t.view.select_none()))
        A("invert-selection", lambda: self._with_tab(lambda t: t.view.invert_selection()))
        A("pin-toggle", self.pin_toggle)
        A("pin-at", lambda loc: self.set_pinned(_path(loc), True), "s")
        A("unpin", lambda loc: self.set_pinned(_path(loc), False), "s")
        A("terminal", lambda: self._with_tab(lambda t: self.terminal_at(t.folder_path())))
        A("terminal-sel", self.terminal_sel)
        A("terminal-at", lambda loc: self.terminal_at(_path(loc)), "s")
        A("copy-path", self.copy_path)
        A("copy-path-at", lambda loc: self._copy_text(fc.quote_path(_path(loc) or loc)), "s")
        A("properties", self.properties)
        A("properties-at", lambda loc: self.show_properties([_gfile(loc)]), "s")
        A("compress", self.compress)
        A("extract", self.extract)
        A("undo", self.undo)
        A("whats-new", self.show_whats_new)
        A("about", lambda: common.about_dialog(self, APP_NAME, ICON,
                                               "A Windows 11 style file manager for GNOME"))
        A("sb-mount", self._sb_mount, "s")
        A("add-network", lambda: self.add_network_location())
        A("net-edit", lambda url: self.add_network_location(url), "s")
        A("net-remove", self._net_remove, "s")
        A("sb-eject", lambda key: self.sidebar.unmount(key, eject=True), "s")
        A("sb-unmount", lambda key: self.sidebar.unmount(key, eject=False), "s")
        A("drive-rename", self.sidebar.rename_drive, "s")
        view_key = "details" if s.get("view") == "details" else s.get("icon_size")
        self._stateful("view", GLib.Variant("s", view_key), self._set_view)
        self._stateful("sort", GLib.Variant("s", s.get("sort")), self._set_sort_field)
        self._stateful("sort-order", GLib.Variant("s", "desc" if s.get("descending") else "asc"),
                       self._set_sort_order)
        self._stateful("show-hidden", GLib.Variant("b", bool(s.get("show_hidden"))),
                       self._set_hidden)
        self._stateful("show-ext", GLib.Variant("b", bool(s.get("show_extensions"))),
                       self._set_ext)
        self._stateful("details-pane", GLib.Variant("b", bool(s.get("details_pane"))),
                       self._set_details)
        self._stateful("preview-pane", GLib.Variant("b", bool(s.get("preview_pane"))),
                       self._set_preview)
        self._stateful("split-view", GLib.Variant("b", False), lambda on: self.toggle_split(on))
        self._stateful("nav-pane", GLib.Variant("b", bool(s.get("nav_pane"))), self._set_nav)
        A("open-window", self.open_window)
        A("more-options", self.more_options)
        A("create-shortcut", self.create_shortcut)
        A("paste-shortcut", self.paste_shortcut)
        A("send-to", self.send_to, "s")
        A("move-to", lambda p: self.transfer_to(p, move=True), "s")
        A("copy-to", lambda p: self.transfer_to(p, move=False), "s")
        A("move-to-choose", lambda: self.choose_and_transfer(move=True))
        A("copy-to-choose", lambda: self.choose_and_transfer(move=False))
        A("options", self.show_options)
        A("close-window", self.close)
        A("ribbon-toggle", self.toggle_ribbon)
        A("new-doc", lambda k: fa_.new_doc(self, k), "s")
        A("7z", lambda w: fa_.sevenzip(self, w), "s")
        A("duplicate", lambda: fa_.duplicate(self))
        A("copy-name", lambda: fa_.copy_name(self))
        A("make-executable", lambda: fa_.make_executable(self))
        A("set-wallpaper", lambda: fa_.set_wallpaper(self))
        A("customize-folder", lambda: self.customize_folder())
        A("share-folder", lambda: self.share_wifi(True))
        A("share-wifi", lambda: self.share_wifi())
        A("share-usb", lambda: self.share_usb())
        A("scan-phone", lambda: self.scan_phone())
        A("context-menu", lambda: self.menu_at_selection())
        A("context-menu-classic", lambda: self.menu_at_selection(classic=True))

    def _with_tab(self, fn):
        tab = self.tab()
        if tab is not None:
            return fn(tab)
        return None

    def _sel(self):
        tab = self.tab()
        if tab is None or tab.kind() in ("home", "thispc"):
            return tab, []
        return tab, tab.view.selected_items()

    def update_actions(self):
        if not hasattr(self, "ops"):
            return
        tab = self.tab()
        if tab is None:
            return
        kind = tab.kind()
        tab_, items = self._sel()
        listing = kind not in ("home", "thispc")
        st = fc.command_states(kind, sel_dicts(items), can_paste=self.ops.can_paste(),
                               writable=tab.writable,
                               n_items=len(tab.view.items()) if listing else 0)
        path = tab.folder_path() if kind == "folder" and not tab.writable else None
        mounted_drive = path and mounted_drive_destination(path) is not None
        for name, key in ACTION_RULES.items():
            self._enable(name, st[key])
        if mounted_drive:
            self._enable("paste", self.ops.can_paste())
            self._enable("new-folder", True)
            self._enable("cut", bool(items) and all(i.path for i in items))
            self._enable("delete-permanent", False)
        one = items[0] if len(items) == 1 else None
        self._enable("paste-into", bool(one and one.is_dir and one.path and self.ops.can_paste()))
        self._enable("terminal", kind == "folder" and bool(tab.folder_path()))
        self._enable("terminal-sel", bool(one and one.is_dir and one.path))
        self._enable("properties", bool(items) or (kind in ("folder", "trash")))
        self._enable("open-location-of", kind == "search" and len(items) == 1)
        self._enable("back", tab.can_back())
        self._enable("forward", tab.can_forward())
        self._enable("up", tab.can_up())
        self._enable("undo", bool(self._undo))
        self._enable("view", listing)
        self._enable("sort", listing)
        self._enable("sort-order", listing)
        self.restore_btn.set_visible(kind == "trash")
        self.empty_btn.set_visible(kind == "trash")
        target = self._pin_target()
        pinned = bool(target) and fsb.is_pinned(self.settings, target)
        label = "Unpin from Quick access" if pinned else "Pin to Quick access"
        if getattr(self, "_pin_label", None) != label:
            self._pin_label = label
            self.more_btn.set_menu_model(fm.more_menu(label))

    def _enable(self, name, value):
        a = self.lookup_action(name)
        if a is not None:
            a.set_enabled(bool(value))

    # ------------------------------------------------------------ view settings
    def _sync_options(self, key, value):
        for w in self.app.files_windows():
            if w._options is not None:
                w._options.sync(key, value)

    def _set_view(self, key):
        view = "details" if key == "details" else "icons"
        size = key if key in ("large", "medium") else self.settings.get("icon_size")
        self.settings.data["icon_size"] = size
        self.settings.set("view", view)
        for t in self.tabs():
            t.view.set_view(view, size)
        self._sync_options("icon_size", size)
        for w in self.app.files_windows():
            w._sync_view_toggle(view)

    def _storage_mounts(self):
        mounts = ["/"]
        for _k, _t, _i, _o, loc in self.sidebar.drives():
            path = Gio.File.new_for_uri(loc).get_path() if loc else None
            if path and path not in mounts:
                mounts.append(path)
        return mounts

    def _sync_view_toggle(self, view):
        self._vt_quiet = True
        (self._vt_list if view == "details" else self._vt_grid).set_active(True)
        self._vt_quiet = False

    def _on_view_toggle(self, btn, which):
        if not btn.get_active() or getattr(self, "_vt_quiet", False):
            return
        key = "details" if which == "details" else self.settings.get("icon_size")
        self.activate_action("win.view", GLib.Variant("s", key))

    def _set_sort_field(self, field):
        if field not in fc.SORT_FIELDS:
            return
        self.settings.set("sort", field)
        for t in self.tabs():
            t.view.set_sort(field, bool(self.settings.get("descending")))
        self._sync_options("sort", field)

    def _set_sort_order(self, order):
        desc = order == "desc"
        self.settings.set("descending", desc)
        for t in self.tabs():
            t.view.set_sort(self.settings.get("sort"), desc)
        self._sync_options("descending", desc)

    def _set_hidden(self, value):
        self.settings.set("show_hidden", bool(value))
        for t in self.tabs():
            t.view.set_show_hidden(bool(value))
        self._update_status()
        self._sync_options("show_hidden", bool(value))

    def _set_ext(self, value):
        self.settings.set("show_extensions", bool(value))
        for t in self.tabs():
            t.view.set_show_extensions(bool(value))
        self._sync_options("show_extensions", bool(value))

    def _set_details(self, value):
        value = bool(value)
        self.settings.data["details_pane"] = value
        if value and self.preview.get_visible():
            self._set_state("preview-pane", GLib.Variant("b", False))
            self.settings.data["preview_pane"] = False
            self.preview.set_visible(False)
            self.preview.reset()
        self.settings.save()
        self.details.set_visible(value)
        self._queue_details()
        self._sync_options("details_pane", value)

    def _set_preview(self, value):
        """The preview pane and the details pane share one slot (like Explorer)."""
        value = bool(value)
        self.settings.data["preview_pane"] = value
        if value and self.details.get_visible():
            self._set_state("details-pane", GLib.Variant("b", False))
            self.settings.data["details_pane"] = False
            self.details.set_visible(False)
        self.settings.save()
        self.preview.set_visible(value)
        if not value:
            self.preview.reset()
        self._queue_details()
        self._sync_options("preview_pane", value)

    def _set_nav(self, value):
        self.settings.set("nav_pane", bool(value))
        self.sidebar.set_visible(bool(value))

    # ------------------------------------------------------------ look / options
    def design(self):
        d = self.settings.get("ui_design")
        return d if d in ("win10", "custom") else "win11"

    def _sync_tab_row(self):
        self.tab_row.set_visible(True)     # every design keeps the tab strip

    def _apply_command_bar(self):
        """Lay out the top of the window for the chosen design.
        Windows 11: tabs in the title bar, navigation row, command bar.
        Windows 10: blue title bar, Windows 11 tab strip, ribbon, navigation row.
        Custom: Windows 11 tab strip, ribbon as a floating card, pill controls."""
        w10 = self.design() == "win10"
        custom = self.design() == "custom"
        ribbon = w10 or custom
        (self.add_css_class if w10 else self.remove_css_class)("hbf-win10")
        (self.add_css_class if custom else self.remove_css_class)("hbf-custom")
        compact = self.settings.get("density") == "compact"
        (self.add_css_class if compact else self.remove_css_class)("hbf-compact")
        self.w10_title.set_visible(w10)
        self.tab_icon.set_visible(not w10)
        self.tab_ctl.set_visible(not w10)
        order = ([self.w10_title, self.tab_row, self.ribbon_slot, self.nav, self.cmdbar] if ribbon
                 else [self.w10_title, self.tab_row, self.nav, self.cmdbar, self.ribbon_slot])
        prev = None
        for w in order:
            self.top.reorder_child_after(w, prev)
            prev = w
        # Windows 10 keeps Refresh at the end of the address bar
        self.nav.reorder_child_after(self.refresh_btn, self.address if w10 else self.up_btn)
        self._sync_tab_row()
        if self.ribbon is not None and self.ribbon.custom != custom:
            self.ribbon_slot.remove(self.ribbon)
            self.ribbon = None
        if ribbon and self.ribbon is None:
            from .files_ribbon import Ribbon
            self.ribbon = Ribbon(self.ribbon_menus(), bool(self.settings.get("ribbon_collapsed")),
                                 on_collapse=lambda c: self.settings.set("ribbon_collapsed", c),
                                 custom=custom)
            self.ribbon_slot.append(self.ribbon)
        self.cmdbar.set_visible(not ribbon)
        self.ribbon_slot.set_visible(ribbon)

    def ribbon_menus(self):
        def open_with():
            tab, items = self._sel()
            ct = items[0].content_type if len(items) == 1 and not items[0].is_dir else ""
            return fm.open_with_menu(ct) if ct else fm.menu(fm.section(
                fm.item("Choose another app…", "win.open-with-other")))
        return {"move-to": lambda: fm.location_menu("move-to", self.location_places()),
                "copy-to": lambda: fm.location_menu("copy-to", self.location_places()),
                "new": fm.new_menu, "open-with": open_with, "sort": fm.sort_menu,
                "view": fm.view_menu}

    def toggle_ribbon(self):
        if self.ribbon is not None and self.ribbon_slot.get_visible():
            self.ribbon.set_collapsed(not self.ribbon.collapsed, notify=True)

    def show_options(self, page=None):
        from .files_options import SettingsDialog
        if self._options is not None:
            if page:
                self._options.set_visible_page_name(page)
            self._options.present(self)
            return self._options
        dlg = SettingsDialog(self, page)
        self._options = dlg
        dlg.connect("closed", lambda *_: setattr(self, "_options", None))
        dlg.present(self)
        return dlg

    def customize_folder(self):
        _tab, items = self._sel()
        if len(items) == 1 and items[0].is_dir and items[0].path:
            from .files_customize import CustomizeDialog
            CustomizeDialog(self, items[0].gfile).present(self)

    def share_wifi(self, selected=False):
        """Open the Share over Wi-Fi dialog; with selected, share the selected
        files and folders right away."""
        paths = []
        if selected:
            _tab, items = self._sel()
            paths = [it.path for it in items if it.path]
        from .files_share_ui import ShareDialog
        self.wifi_power_first(lambda: ShareDialog(self, add_paths=paths).present(self))

    def share_usb(self):
        """Share over USB cable: with a share running, send it to the phone on
        the cable now; otherwise open the share window set up for USB."""
        from .files_share_ui import ShareDialog, running_share
        rs = running_share()
        if rs is None:
            ShareDialog(self, usb=True).present(self)
            return
        if rs.usb == "off":
            self.notify_toast("This share is Wi-Fi only. Stop it, choose Share over USB cable, "
                              "then start again", timeout=6)
            return
        err = rs.usb_connect()
        self.notify_toast(err or "Allow Reefora Files on the phone to open this PC", timeout=6)

    def wifi_power_first(self, then):
        """Before a phone share: while Wi-Fi power saving is on, warn and offer
        to turn it off, then run then()."""
        from . import files_wifi_ps
        files_wifi_ps.ask_if_on(self, then)

    def scan_phone(self):
        """Scan Harbor for Android's QR code with the webcam and open the phone."""
        from .files_scan import ScanDialog
        self.wifi_power_first(lambda: ScanDialog(self).present(self))

    def set_preview_width(self, width):
        self.preview.set_pane_width(width)

    def apply_setting(self, key, value):
        """Options dialog: store a setting and apply it live in every window."""
        if key in ("show_extensions", "show_hidden"):
            action = "show-ext" if key == "show_extensions" else "show-hidden"
            for w in self.app.files_windows():
                w.lookup_action(action).change_state(GLib.Variant("b", bool(value)))
            return
        if self.settings.get(key) == value:
            return
        self.settings.set(key, value)
        wins = self.app.files_windows()
        for w in wins:
            if w is not self and w._options is not None:
                w._options.sync(key, value)
        if key == "glass" and common.THEME is not None:
            common.THEME.set_glass(value)
        if key in ("style", "icons", "theme", "folder_color", "glass") or (
                key == "folder_color_custom" and self.settings.get("folder_color") == "custom"):
            self.app.apply_look()
        elif key == "show_status_bar":
            for w in wins:
                w.status_bar.set_visible(bool(value))
        elif key == "click_to_open":
            for w in wins:
                for t in w.tabs():
                    t.view.set_single_click(value == "single")
        elif key == "folder_sizes":
            files_view.OPTIONS[key] = bool(value)
            for w in wins:
                for t in w.tabs():
                    t.view.start_sizes()
        elif key in ("image_thumbnails", "doc_thumbnails", "remote_thumbnails"):
            files_view.OPTIONS[key] = bool(value)
            for w in wins:
                for t in w.tabs():
                    t.view.refresh_thumbs()
        elif key in ("share_in_sidebar", "usb_in_sidebar", "share_usb"):
            for w in wins:
                w.sidebar.rebuild()
        elif key == "show_quick_access":
            for w in wins:
                w.sidebar.rebuild()
                for t in w.tabs():
                    if t.home_page is not None:
                        t.home_page.refresh()
        elif key in ("office_preview", "preview_max_mb"):
            for w in wins:
                if w.preview.get_visible():
                    w.preview.reset()
                    w.preview.update(w.tab())
        elif key == "preview_width":
            for w in wins:
                w.set_preview_width(int(value))
        elif key in ("command_bar", "ui_design"):
            if key == "ui_design":
                self.settings.set("command_bar", "ribbon" if value in ("win10", "custom")
                                  else "win11")
                self.settings.set("menu_style", {"win10": "classic", "custom": "merged"}.get(
                    value, "win11"))
            for w in self.app.files_windows():
                w._apply_command_bar()
                w.update_actions()
        elif key == "density":
            for w in wins:
                w._apply_command_bar()
        elif key == "accent":
            self.app.apply_look()
        elif key == "show_storage":
            for w in wins:
                w.storage_btn.set_visible(bool(value))
        elif key == "show_recent":
            for w in self.app.files_windows():
                for t in w.tabs():
                    if t.home_page is not None:
                        t.home_page.queue_refresh()

    def refresh_look(self):
        """Icons or style changed: re-pick every icon this window shows."""
        self.sidebar.rebuild()
        if self.tab() is not None:
            self.sidebar.sync(self.tab().location)
        for t in self.tabs():
            t.view.refresh_icons()
            self._sync_page(t)
            if t.home_page is not None:
                t.home_page.refresh()
            if getattr(t, "thispc_page", None) is not None:
                t.thispc_page.refresh()
        if self.ribbon is not None:
            self.ribbon.refresh_icons()
        self.details.update(self.tab()) if self.details.get_visible() else None
        if self.preview.get_visible():
            self.preview.reset()
            self.preview.update(self.tab())

    # ------------------------------------------------------------ commands
    def _focus_search(self):
        self.search.grab_focus()
        self.search.select_region(0, -1)

    def _on_search_changed(self, *_):
        if self._search_guard:
            return
        tab = self.tab()
        if tab is None:
            return
        q = self.search.get_text().strip()
        if q:
            if q != tab.search_query:
                tab.start_search(q)
        else:
            tab.end_search()

    def _cancel_search(self):
        tab = self.tab()
        self._search_guard = True
        self.search.set_text("")
        self._search_guard = False
        if tab is not None:
            tab.end_search()
            if tab.stack.get_visible_child_name() == "view":
                tab.view.focus_view()

    def new_item(self, kind):
        tab = self.tab()
        folder = tab.folder_path() if tab else None
        if not folder or tab.kind() != "folder":
            return
        mounted = mounted_drive_destination(folder)
        if mounted is not None and kind == "folder":
            self.new_drive_folder(tab, *mounted)
            return
        try:
            path = fc.new_item(folder, kind)
        except OSError as e:
            self.notify_toast("Can't create the item: %s" % (e.strerror or e), timeout=5)
            return
        self.rename_when_visible(tab, path, kind == "folder")

    def new_drive_folder(self, tab, port, folders):
        dialog = Adw.AlertDialog(heading="New Google Drive folder")
        entry = Gtk.Entry(placeholder_text="Folder name", activates_default=True)
        dialog.set_extra_child(entry)
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("create", "Create")
        dialog.set_default_response("create")
        dialog.set_close_response("cancel")
        dialog.set_response_appearance("create", Adw.ResponseAppearance.SUGGESTED)
        dialog.set_response_enabled("create", False)
        entry.connect("changed", lambda field: dialog.set_response_enabled("create", bool(field.get_text().strip())))

        def answered(_dialog, response):
            if response == "create":
                name = entry.get_text().strip()
                self.run_drive_action(tab, lambda: drive_action(port, folders, operation="new-folder", name=name))

        dialog.connect("response", answered)
        dialog.present(self)

    def run_drive_action(self, tab, action):
        def done(result):
            self.notify_toast(str(result), timeout=6)
            if not isinstance(result, Exception) and tab is self.tab():
                tab.refresh()

        fc.run_in_thread(action, done)

    def rename_when_visible(self, tab, path, is_dir, tries=40):
        """Wait (up to ~4 s) for the new item to show up, then start renaming."""
        uri = Gio.File.new_for_path(path).get_uri()
        state = {"n": 0}

        def poll():
            state["n"] += 1
            item = tab.view.by_uri.get(uri)
            if item is None:
                return state["n"] < tries
            tab.view.select_paths([path])
            GLib.timeout_add(60, lambda: (self.start_rename(tab, item), False)[1])
            return False
        GLib.timeout_add(100, poll)

    def rename(self):
        tab, items = self._sel()
        if len(items) == 1:
            self.start_rename(tab, items[0])
        elif len(items) > 1:
            self.batch_rename(tab, items)

    def batch_rename(self, tab, items):
        from .files_rename import RenameDialog
        folders = {os.path.dirname(i.path) for i in items if i.path}
        if len(folders) != 1 or not all(i.path for i in items):
            self.notify_toast("Pick items from one folder to rename them together", timeout=4)
            return
        folder = folders.pop()

        def done(renamed, errors):
            if renamed:
                self._undo.append(("rename-batch", renamed, None))
                tab.view.select_paths([p for p, _o in renamed])
                self.update_actions()
                self.notify_toast("Renamed %d items" % len(renamed))
            if errors:
                self.notify_toast("Can't rename %d: %s" % (len(errors), errors[0]), timeout=6)
        RenameDialog(self, folder, [i.name for i in items], done).present(self)

    def start_rename(self, tab, item):
        if not item.path:
            return
        pos = tab.view.position_of(item)
        if pos >= 0:
            tab.view.scroll_to(pos)

        def done(name):
            old = item.name
            try:
                new = fc.rename_path(item.path, name)
            except ValueError as e:
                self.notify_toast(str(e), timeout=4)
                return False
            except GLib.Error as e:
                self.notify_toast("Can't rename: " + e.message, timeout=5)
                return False
            if new != item.path:
                self._undo.append(("rename", new, old))
                tab.view.select_paths([new])
                self.update_actions()
            return True

        def show():
            from .files_pages import RenamePopover
            widget = tab.view.item_widget(item)
            pop = RenamePopover(widget or tab.view, item.name, item.is_dir, done)
            if widget is None:
                rect = Gdk.Rectangle()
                rect.x, rect.y, rect.width, rect.height = 40, 40, 1, 1
                pop.set_pointing_to(rect)
            self._rename_popover = pop
            pop.popup()
            return False
        GLib.idle_add(show)

    def clipboard_put(self, cut):
        tab, items = self._sel()
        paths = [i.path for i in items if i.path]
        if paths and tab.kind() in ("folder", "search"):
            self.ops.set_clipboard(paths, cut)

    def paste(self):
        tab = self.tab()
        dest = tab.folder_path() if tab else None
        if dest and tab.kind() == "folder":
            self.ops.paste(dest, on_done=lambda job: tab.view.select_paths(job.copied))

    def paste_into(self):
        tab, items = self._sel()
        if len(items) == 1 and items[0].is_dir and items[0].path:
            self.ops.paste(items[0].path)

    def paste_shortcut(self):
        tab = self.tab()
        dest = tab.folder_path() if tab else None
        if dest and tab.kind() == "folder":
            self.ops.paste_shortcuts(dest, on_done=lambda made: tab.view.select_paths(made)
                                     if made and tab.folder_path() == dest else None)

    def open_window(self):
        tab, items = self._sel()
        locs = [(folder_location_of(i), None) for i in items if i.is_dir]
        if locs:
            self.app.new_window(locs)

    def _make_shortcuts(self, paths, folder):
        made, errors = [], []
        for p in paths:
            try:
                made.append(fc.create_shortcut(p, folder))
            except OSError as e:
                errors.append("%s: %s" % (os.path.basename(p), e.strerror or e))
        if errors:
            self.notify_toast("Can't create the shortcut: %s" % errors[0], timeout=5)
        return made

    def create_shortcut(self):
        """Classic menu > Create shortcut: "Name - Shortcut" next to the item."""
        tab, items = self._sel()
        paths = [i.path for i in items if i.path]
        if not paths or tab.kind() != "folder":
            return
        folder = tab.folder_path()
        if not folder:
            return
        made = self._make_shortcuts(paths, folder)
        if made:
            tab.view.select_paths(made)

    def send_to(self, target):
        """Send to ▸ — "zip", "meshdrop:APP", "link:DIR" (shortcut) or "copy:DIR"."""
        kind, _sep, dest = target.partition(":")
        if kind == "zip":
            self.compress()
            return
        tab, items = self._sel()
        paths = [i.path for i in items if i.path]
        if not paths or not dest:
            return
        if kind == "link":
            if self._make_shortcuts(paths, dest):
                self.notify_toast("Shortcut created on %s" % fc.location_title(
                    fc.location_for(dest), path=dest))
        elif kind == "copy":
            self.ops.transfer(paths, dest, move=False)
        elif kind == "meshdrop":
            # same as Reefora Drop's own "Send with Reefora Drop" script
            import subprocess
            try:
                subprocess.Popen([dest, "--send", *paths], start_new_session=True,
                                 stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                 stderr=subprocess.DEVNULL)
            except OSError as e:
                self.notify_toast("Couldn't start Reefora Drop: %s" % e.strerror)

    def transfer_to(self, dest, move):
        tab, items = self._sel()
        paths = [i.path for i in items if i.path]
        if paths and dest:
            self.ops.transfer(paths, dest, move=move)

    def choose_and_transfer(self, move):
        tab, items = self._sel()
        paths = [i.path for i in items if i.path]
        if not paths:
            return
        dlg = Gtk.FileDialog(title="Move to" if move else "Copy to",
                             accept_label="Move" if move else "Copy", modal=True)
        start = tab.folder_path()
        if start:
            dlg.set_initial_folder(Gio.File.new_for_path(start))

        def done(d, res):
            try:
                folder = d.select_folder_finish(res)
            except GLib.Error:
                return      # cancelled
            if folder is not None and folder.get_path():
                self.ops.transfer(paths, folder.get_path(), move=move)
        dlg.select_folder(self, None, done)

    def delete(self, permanent=False):
        from .taskmgr_ui import confirm
        tab, items = self._sel()
        if not items:
            return
        n = len(items)
        what = "“%s”" % items[0].name if n == 1 else fc.item_count_text(n)
        if tab.kind() == "trash":
            gfiles = [i.gfile for i in items]
            confirm(self, "Delete permanently?",
                    "%s will be deleted for good. You can't undo this." % what.capitalize()
                    if n > 1 else "%s will be deleted for good. You can't undo this." % what,
                    "Delete", lambda: self.ops.delete_gfiles(
                        gfiles, "Deleting %s" % fc.item_count_text(n)))
            return
        paths = [i.path for i in items if i.path]
        if not paths:
            return
        mounted = [mounted_drive_destination(path) for path in paths]
        if mounted and all(item is not None and item[0] == mounted[0][0] for item in mounted):
            if permanent:
                return
            port = mounted[0][0]
            sources = [item[1] for item in mounted]
            confirm(self, "Move to Google Drive Trash?", "%s will move to Google Drive Trash." % what.capitalize(),
                    "Move to Trash", lambda: self.run_drive_action(
                        tab, lambda: drive_action(port, [], operation="trash", sources=sources)), destructive=False)
            return
        no_trash = [i for i in items if not i.can("trash")]
        if permanent or no_trash:
            body = "%s will be deleted for good. You can't undo this." % what
            if no_trash and not permanent:
                body = ("%s can't be moved to the trash on this drive. Delete permanently? "
                        "You can't undo this." % what)
            confirm(self, "Delete permanently?", body[0].upper() + body[1:], "Delete",
                    lambda: self.ops.delete_permanently(paths))
            return

        if self.settings.get("confirm_trash") and not getattr(self, "_trash_ok", False):
            def go():
                self._trash_ok = True
                try:
                    self.delete(False)
                finally:
                    self._trash_ok = False
            confirm(self, "Move to the Trash?", "%s will be moved to the Trash." %
                    (what[0].upper() + what[1:]), "Move to Trash", go, destructive=False)
            return

        def done(job):
            gone = [p for p in paths if not os.path.lexists(p)]
            if gone:
                self._undo.append(("trash", gone, time.time()))
                self.update_actions()
            if not job.errors and not job.cancelled:
                toast = Adw.Toast(title="Moved %s to the trash" % fc.item_count_text(len(gone)),
                                  timeout=5, button_label="Undo", action_name="win.undo")
                self.toast.add_toast(toast)
        self.ops.trash(paths, on_done=done)

    def restore(self):
        tab, items = self._sel()
        if tab is None or tab.kind() != "trash" or not items:
            return
        self.ops.restore([(i.gfile, i.orig_path) for i in items])

    def empty_trash(self):
        from .taskmgr_ui import confirm

        def go():
            def work():
                out = []
                root = Gio.File.new_for_uri(fc.TRASH_URI)
                en = root.enumerate_children("standard::name", Gio.FileQueryInfoFlags.NONE, None)
                for info in en:
                    out.append(en.get_child(info))
                en.close(None)
                return out

            def done(res):
                if isinstance(res, Exception):
                    self.notify_toast("Can't read the trash: %s" % res, timeout=5)
                    return
                if not res:
                    self.notify_toast("The trash is already empty")
                    return
                self.ops.delete_gfiles(res, "Emptying the trash")
            fc.run_in_thread(work, done)
        confirm(self, "Empty the trash?",
                "All items in the trash will be deleted for good. You can't undo this.",
                "Empty trash", go)

    def undo(self):
        if not self._undo:
            return
        kind, a, b = self._undo.pop()
        self.update_actions()
        if kind == "rename":
            try:
                new = fc.rename_path(a, b)
                self.notify_toast("Renamed back to “%s”" % os.path.basename(new))
            except (ValueError, GLib.Error) as e:
                self.notify_toast("Can't undo: %s" % getattr(e, "message", e), timeout=5)
        elif kind == "rename-batch":
            from .files_rename import apply as rename_apply
            folder = os.path.dirname(a[0][0])
            _done, errors = rename_apply(folder, [(os.path.basename(p), o) for p, o in a])
            self.notify_toast("Can't undo: %s" % errors[0] if errors
                              else "Renamed %d items back" % len(a), timeout=5)
        elif kind == "trash":
            self._undo_trash(a, b)

    def _undo_trash(self, paths, since):
        want = set(paths)

        def work():
            found = []
            root = Gio.File.new_for_uri(fc.TRASH_URI)
            en = root.enumerate_children("standard::name,trash::orig-path,trash::deletion-date",
                                         Gio.FileQueryInfoFlags.NONE, None)
            best = {}
            for info in en:
                orig = info.get_attribute_byte_string("trash::orig-path")
                if orig not in want:
                    continue
                dd = info.get_deletion_date()
                ts = dd.to_unix() if dd else 0
                if ts + 120 < since:
                    continue
                if orig not in best or ts > best[orig][1]:
                    best[orig] = (en.get_child(info), ts)
            en.close(None)
            for orig, (g, _ts) in best.items():
                found.append((g, orig))
            return found

        def done(res):
            if isinstance(res, Exception) or not res:
                self.notify_toast("Can't find these items in the trash any more")
                return
            self.ops.restore(res)
        fc.run_in_thread(work, done)

    def open_location_of(self):
        tab, items = self._sel()
        if len(items) == 1 and items[0].path:
            p = items[0].path
            self.open_arg(fc.location_for(os.path.dirname(p)), p)

    def open_uri_location(self, uri):
        p = _path(uri)
        if p:
            self.open_arg(fc.location_for(os.path.dirname(p)), p)

    def forget_recent(self, uri):
        try:
            Gtk.RecentManager.get_default().remove_item(uri)
        except GLib.Error:
            pass
        for t in self.tabs():
            if t.home_page is not None:
                t.home_page.queue_refresh()

    def open_with_app(self, app_id):
        tab, items = self._sel()
        if len(items) != 1:
            return
        app = Gio.DesktopAppInfo.new(app_id)
        if app is None:
            self.notify_toast("That app is no longer installed")
            return
        self.open_file(items[0].gfile, items[0].content_type, app=app)

    def open_with_other(self):
        tab, items = self._sel()
        if len(items) == 1 and not items[0].is_dir:
            self.choose_app(items[0].gfile, items[0].content_type)

    def _pin_target(self):
        tab, items = self._sel()
        if tab is None:
            return None
        if len(items) == 1 and items[0].is_dir and items[0].path:
            return items[0].path
        if not items and tab.kind() == "folder":
            return tab.folder_path()
        return None

    def pin_toggle(self):
        path = self._pin_target()
        if path:
            self.set_pinned(path, not fsb.is_pinned(self.settings, path))

    def set_pinned(self, path, pinned):
        if not path:
            return
        if pinned:
            fsb.pin(self.settings, path)
        else:
            fsb.unpin(self.settings, path)
        for w in self.app.get_windows():
            if isinstance(w, FilesWindow):
                w.sidebar.rebuild()
                if w.tab():
                    w.sidebar.sync(w.tab().location)
                for t in w.tabs():
                    if t.home_page is not None:
                        t.home_page.queue_refresh()
                w.update_actions()

    def terminal_at(self, path):
        if not path:
            return
        if not open_terminal(path):
            self.notify_toast("No terminal app was found")

    def terminal_sel(self):
        tab, items = self._sel()
        if len(items) == 1 and items[0].is_dir and items[0].path:
            self.terminal_at(items[0].path)

    def _copy_text(self, text):
        if text:
            self.ops.set_text(text)
            self.notify_toast("Path copied")

    def copy_path(self):
        tab, items = self._sel()
        paths = [i.path for i in items if i.path]
        if not paths and tab is not None and not items:
            p = tab.folder_path()
            paths = [p] if p else []
        self._copy_text("\n".join(fc.quote_path(p) for p in paths))

    def properties(self):
        tab, items = self._sel()
        if items:
            self.show_properties([i.gfile for i in items])
        elif tab is not None and tab.kind() in ("folder", "trash"):
            self.show_properties([Gio.File.new_for_uri(tab.location)])

    def show_properties(self, gfiles):
        gfiles = [g for g in gfiles if g is not None]
        if not gfiles:
            return
        from .files_pages import PropertiesDialog
        return PropertiesDialog(self, gfiles)   # presents itself

    def compress(self):
        tab, items = self._sel()
        paths = [i.path for i in items if i.path]
        if not paths:
            return
        folder = os.path.dirname(os.path.normpath(paths[0]))
        dest = os.path.join(folder, fc.unique_name(fc.zip_name_for(paths), fc.exists_in(folder)))
        job = fc.Job()

        def done(j):
            if j.copied and not j.errors and tab.view.gfile is not None \
                    and tab.folder_path() == folder:
                tab.view.select_paths(j.copied)
        self.ops._start("Compressing %s" % fc.item_count_text(len(paths)),
                        lambda j: fc.compress_zip(j, paths, dest), job, done)

    def extract(self):
        tab, items = self._sel()
        if len(items) != 1 or not items[0].path:
            return
        archive = items[0].path
        folder = os.path.dirname(archive)
        job = fc.Job()

        def done(j):
            if j.copied and tab.folder_path() == folder:
                tab.view.select_paths(j.copied)
        self.ops._start("Extracting “%s”" % os.path.basename(archive),
                        lambda j: fc.extract_archive(j, archive, folder), job, done)

    def add_network_location(self, url=""):
        from .files_network import AddLocationDialog
        old = {n["url"]: n["name"] for n in self.settings.network_locations()}

        def save(new_url, name):
            if url and new_url != url:
                self.settings.remove_network_location(url)
            self.settings.add_network_location(new_url, name or old.get(url, ""))
            self.sidebar.rebuild()
            self.open_location(new_url)
        AddLocationDialog(save, url, old.get(url, "")).present(self)

    def _net_remove(self, url):
        if self.settings.remove_network_location(url):
            self.sidebar.rebuild()
            self.notify_toast("Removed from the sidebar")

    def _sb_mount(self, key):
        t = self.sidebar.targets.get(key)
        if isinstance(t, tuple) and t and t[0] == "volume":
            self.sidebar.mount_volume(t[1])

    def refresh_after_op(self):
        self.update_actions()
        self.sidebar.update_trash()

    # ------------------------------------------------------------ show_page (scripting / tests)
    def show_page(self, key):
        kind, arg, extra = parse_page_key(key)
        if kind in ("home", "thispc", "trash", "network"):
            self.open_location(fc.location_for(kind) if kind != "network" else fc.NETWORK_URI)
        elif kind == "newtab":
            self.new_tab()
        elif kind == "folder" and arg:
            self.open_location(fc.location_for(os.path.expanduser(arg)))
        elif kind == "search":
            if arg:
                self.open_location(fc.location_for(os.path.expanduser(arg)))
            tab = self.tab()
            self._search_guard = True
            self.search.set_text(extra or "")
            self._search_guard = False
            if extra:
                tab.start_search(extra)
        elif kind == "properties" and arg:
            return self.show_properties([_gfile(os.path.expanduser(arg))])
        elif kind == "details":
            self.lookup_action("details-pane").change_state(GLib.Variant("b", True))
        elif kind == "menu":
            return self.show_menu(arg)
        else:
            raise ValueError("unknown page: %s" % key)
        return None

    def show_menu(self, which=None):
        """Pop up a context menu (for screenshots): which = item | background."""
        tab = self.tab()
        if tab is None:
            return None
        items = tab.view.items()
        w = tab.view.get_width() or 600
        if which != "background" and items:
            if not tab.view.selected_items():
                tab.view.select_item(items[0])
            return self.on_context_menu(tab, 160, 70, tab.view.selected_items()[0]) or self._popover
        self.on_context_menu(tab, min(w - 40, 420), 220, None)
        return self._popover

    # ------------------------------------------------------------ keyboard
    def _install_keys(self):
        key = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
        key.connect("key-pressed", self._on_key)
        self.add_controller(key)
        mouse = Gtk.GestureClick(button=0, propagation_phase=Gtk.PropagationPhase.CAPTURE)
        mouse.connect("pressed", self._on_mouse)
        self.add_controller(mouse)

    def _on_mouse(self, gesture, _n, _x, _y):
        b = gesture.get_current_button()
        # the right-click menu is its own surface, so any press that reaches the
        # window is outside it: close the menu (some compositors drop the grab)
        pop = self._popover
        if pop is not None and pop.get_visible():
            pop.popdown()
        if b == 8:
            self.activate_action("win.back", None)
        elif b == 9:
            self.activate_action("win.forward", None)

    def _focus_in(self, ancestor_type=None, widget=None):
        f = self.get_focus()
        while f is not None:
            if widget is not None and f is widget:
                return True
            if ancestor_type is not None and isinstance(f, ancestor_type):
                return True
            f = f.get_parent()
        return False

    def _on_key(self, _c, keyval, _code, state):
        focus = self.get_focus()
        if isinstance(focus, Gtk.Editable) or self._focus_in(Adw.Dialog) \
                or self._focus_in(widget=self.sidebar):
            return False
        tab = self.tab()
        if tab is None:
            return False
        mods = state & (Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK
                        | Gdk.ModifierType.ALT_MASK)
        ctrl = mods == Gdk.ModifierType.CONTROL_MASK
        shift = mods == Gdk.ModifierType.SHIFT_MASK
        in_view = self._focus_in(widget=tab.view)
        k = keyval
        if k in (Gdk.KEY_Return, Gdk.KEY_KP_Enter, Gdk.KEY_ISO_Enter) and not mods and in_view:
            self.activate_action("win.open", None)
            return True
        if k == Gdk.KEY_BackSpace and not mods:
            tab.up()
            return True
        if k == Gdk.KEY_space and not mods and in_view:
            from .files_quicklook import quick_look
            return quick_look(self)
        if k == Gdk.KEY_F3 and not mods:
            self.toggle_split()
            return True
        if k == Gdk.KEY_F2 and not mods:
            self.rename()
            return True
        if k == Gdk.KEY_F10 and shift:
            self.menu_at_selection(classic=True)
            return True
        if k == Gdk.KEY_Menu and not mods:
            self.menu_at_selection()
            return True
        if k in (Gdk.KEY_Delete, Gdk.KEY_KP_Delete):
            if not mods:
                self.delete(False)
                return True
            if shift:
                self.delete(True)
                return True
        if k == Gdk.KEY_Escape and not mods and tab.search_query:
            self._cancel_search()
            return True
        if ctrl:
            low = Gdk.keyval_to_lower(k)
            if low == Gdk.KEY_c:
                self.clipboard_put(False)
                return True
            if low == Gdk.KEY_x:
                self.clipboard_put(True)
                return True
            if low == Gdk.KEY_v:
                self.paste()
                return True
            if low == Gdk.KEY_a:
                if tab.kind() not in ("home", "thispc"):
                    tab.view.select_all()
                return True
            if low == Gdk.KEY_z:
                self.undo()
                return True
        if not mods or shift:
            ch = Gdk.keyval_to_unicode(k)
            if ch and chr(ch).isprintable() and not chr(ch).isspace() and in_view:
                return self._typeahead_key(tab, chr(ch))
        return False

    def _typeahead_key(self, tab, ch):
        prefix, last = self._typeahead
        now = time.monotonic()
        prefix = (prefix if now - last < 1.0 else "") + ch.casefold()
        self._typeahead = (prefix, now)
        items = tab.view.items()
        cur = tab.view.selected_items()
        start = tab.view.position_of(cur[0]) if cur else -1
        order = items[start:] + items[:start] if start >= 0 and len(prefix) > 1 \
            else items[start + 1:] + items[:start + 1]
        for it in order:
            if tab.view.label_for(it).casefold().startswith(prefix):
                tab.view.select_item(it)
                tab.view.scroll_to(tab.view.position_of(it))
                return True
        return True

    def show_whats_new(self):
        from . import files_whats_new
        files_whats_new.show(self, self.settings)

    # ------------------------------------------------------------ closing
    def _on_close_request(self, *_):
        if self.ops.jobs and not getattr(self, "_exit_transfers_confirmed", False):
            if not getattr(self, "_exit_transfer_prompt", None):
                dialog = Adw.AlertDialog(
                    heading="File transfers in progress",
                    body="Closing Reefora Files will cancel the remaining work. Files that finished transferring will be kept.",
                )
                self._exit_transfer_prompt = dialog
                dialog.add_response("keep", "Keep Transferring")
                dialog.add_response("close", "Cancel Transfers and Close")
                dialog.set_default_response("keep")
                dialog.set_close_response("keep")
                dialog.set_response_appearance("close", Adw.ResponseAppearance.DESTRUCTIVE)

                def answered(_dialog, response):
                    self._exit_transfer_prompt = None
                    if response == "close":
                        self._exit_transfers_confirmed = True
                        self.close()

                dialog.connect("response", answered)
                dialog.present(self)
            return True

        s = self.settings
        if not self.is_maximized():
            w, h = self.get_default_size()
            if w > 300 and h > 200:
                s.data["width"], s.data["height"] = w, h
        s.data["maximized"] = bool(self.is_maximized())
        locs = [t.location for t in self.tabs()
                if t.page is not None and t.location and not t.search_query]
        s.data["last_tabs"] = [fc.strip_url_password(loc) for loc in locs][:20]
        cur = self.tab()
        if cur is not None and cur.location:
            s.data["last_folder"] = fc.strip_url_password(cur.location)
        s.save()
        if self.ops.jobs:
            self.ops.cancel_all()
        for t in self.tabs():
            t.view.stop_search()
        return False


def _path(loc):
    if not loc:
        return None
    if loc.startswith("/"):
        return loc
    if loc in (fc.HOME_PAGE,):
        return fc.home_dir()
    return Gio.File.new_for_uri(loc).get_path()


def _gfile(loc):
    if not loc:
        return None
    if loc == fc.HOME_PAGE:
        return Gio.File.new_for_path(fc.home_dir())
    if loc.startswith("/"):
        return Gio.File.new_for_path(loc)
    return Gio.File.new_for_uri(loc)


# ---------------------------------------------------------------------- app

class App(Adw.Application):
    def __init__(self):
        super().__init__(application_id=APP_ID,
                         flags=Gio.ApplicationFlags.HANDLES_COMMAND_LINE)
        self.add_main_option("new-window", 0, GLib.OptionFlags.NONE, GLib.OptionArg.NONE,
                             "Open a new window", None)
        self.settings = fc.Settings()

    def do_startup(self):
        Adw.Application.do_startup(self)
        from . import files_debug
        files_debug.start_if_enabled()
        # the first Gio.AppInfo lookup scans every .desktop file; do it off the
        # main loop so the first right-click ("Open with") does not stall
        threading.Thread(target=Gio.AppInfo.get_all, daemon=True, name="hb-apps").start()
        if not common.DRY_RUN:      # played phone videos left from last time
            threading.Thread(target=lambda: _fstream().clean_play_dir(), daemon=True, name="hb-play-clean").start()
        self.apply_look(initial=True)
        apply_theme(CSS)
        here = os.path.dirname(os.path.realpath(__file__))
        theme = Gtk.IconTheme.get_for_display(Gdk.Display.get_default())
        for d in (os.path.join(here, "..", "..", "data", "icons"), "/usr/share/harbor/icons"):
            if os.path.isdir(d):
                theme.add_search_path(d)
        Gtk.Window.set_default_icon_name(ICON)
        for action, keys in (
                ("win.new-tab", ["<Control>t"]), ("win.close-tab", ["<Control>w"]),
                ("win.new-window", ["<Control>n"]),
                ("win.edit-location", ["<Control>l", "<Alt>d"]),
                ("win.focus-search", ["<Control>f", "<Control>e"]),
                ("win.refresh", ["F5", "<Control>r"]),
                ("win.back", ["<Alt>Left"]), ("win.forward", ["<Alt>Right"]),
                ("win.up", ["<Alt>Up"]),
                ("win.view('large')", ["<Control><Shift>2", "<Control>1"]),
                ("win.view('medium')", ["<Control><Shift>3", "<Control>2"]),
                ("win.view('details')", ["<Control><Shift>6", "<Control>3"]),
                ("win.show-hidden", ["<Control>h"]),
                ("win.new-folder", ["<Control><Shift>n"]),
                ("win.properties", ["<Alt>Return"]),
                ("win.preview-pane", ["<Alt>p"]),
                ("win.details-pane", ["<Alt><Shift>p"]),
                ("win.ribbon-toggle", ["<Control>F1"]),
                ("win.options", ["<Control>comma"]),
                ("app.quit", ["<Control>q"])):
            self.set_accels_for_action(action, keys)
        quit_ = Gio.SimpleAction.new("quit", None)
        quit_.connect("activate", lambda *_: [w.close() for w in self.get_windows()])
        self.add_action(quit_)
        self.fm1 = None
        if os.environ.get("HARBOR_NO_FILEMANAGER1") != "1":
            from .files_dbus import FileManager1
            self.fm1 = FileManager1(self, self.fm1_show)
            self.fm1.start()

    def _apply_accent(self, value):
        """Harbor's own accent colour ("" = follow GNOME)."""
        value = value if files_tint.valid_hex(value) else None
        files_tint.ACCENT_OVERRIDE = value
        if getattr(self, "_accent_css", None) is None:
            self._accent_css = Gtk.CssProvider()
            Gtk.StyleContext.add_provider_for_display(
                Gdk.Display.get_default(), self._accent_css,
                Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION + 5)
        self._accent_css.load_from_string(
            ":root { --accent-bg-color: %s; --accent-color: %s; }" % (value, value)
            if value else "")
        from . import files_appicon
        GLib.idle_add(lambda: files_appicon.sync(files_tint.accent_hex()) and False)

    def files_windows(self):
        return [w for w in self.get_windows() if isinstance(w, FilesWindow)]

    def files_windows_except(self, win):
        return [w for w in self.files_windows() if w is not win]

    def apply_look(self, initial=False):
        """Settings > Style / Icons, at startup and live."""
        s = self.settings
        files_icons.MODE = "system" if s.get("icons") == "system" else "modern"
        for k in files_view.OPTIONS:
            files_view.OPTIONS[k] = bool(s.get(k))
        theme = common.THEME if common.THEME is not None else apply_theme()
        theme.set_style("system" if s.get("style") == "system" else "harbor")
        theme.set_app("files")
        self._set_glossy(theme)
        if not getattr(self, "_planner_hooked", False):
            self._planner_hooked = True
            theme.on_planner.append(lambda: self._set_glossy(theme) and self._refresh_windows())
        if initial and s.get("glass") != theme.glass_choice():
            s.set("glass", theme.glass_choice())
        sm = Adw.StyleManager.get_default()
        sm.set_color_scheme({"light": Adw.ColorScheme.FORCE_LIGHT,
                             "dark": Adw.ColorScheme.FORCE_DARK}.get(
                                 s.get("theme"), Adw.ColorScheme.DEFAULT))
        if not getattr(self, "_tint_hooked", False):
            self._tint_hooked = True
            files_tint.add_listener(self._refresh_windows)
            try:
                sm.connect("notify::accent-color", lambda *_: self._on_accent())
            except TypeError:
                pass
        self._apply_accent(s.get("accent"))
        files_icons.COLOR = files_tint.effective_color(
            s.get("folder_color"), s.get("folder_color_custom"), files_tint.accent_hex())
        if files_icons.COLOR and files_icons.MODE == "modern":
            files_tint.request(files_icons.COLOR)
        if not initial:
            self._refresh_windows()

    def _set_glossy(self, theme):
        """Glossy folder / file icons: Icons > Glossy, or Modern with Lumina Glass.
        Returns True when the choice changed."""
        icons = self.settings.get("icons")
        glossy = icons == "glossy" or (icons == "modern" and theme.planner)
        changed = glossy != files_icons.GLOSSY
        files_icons.GLOSSY = glossy
        return changed

    def _refresh_windows(self):
        for w in self.files_windows():
            w.refresh_look()

    def _on_accent(self):
        from . import files_appicon
        files_appicon.sync(files_tint.accent_hex())
        if self.settings.get("folder_color") == "accent":
            self.apply_look()

    def fm1_show(self, method, targets):
        """org.freedesktop.FileManager1 call (already parsed by fc.fm1_targets)."""
        win = self.get_active_window()
        if method == "ShowItemProperties":
            if win is None:
                win = self.new_window()
            for loc, _sel in targets:
                win.show_properties([_gfile(loc)])
            win.present()
            return
        locs = []
        for loc, paths in targets:
            locs.append((loc, paths[0] if paths else None))
        if not locs:
            return
        if win is None:
            win = self.new_window(locs)
        else:
            for loc, sel in locs:
                win.open_arg(loc, sel, new_tab=True)
        for (loc, paths), tab in zip(targets, win.tabs()[-len(targets):]):
            if paths and len(paths) > 1:
                tab.view.select_paths(paths)
        win.present()

    def do_shutdown(self):
        if getattr(self, "_new_badge_timer", None):
            GLib.source_remove(self._new_badge_timer)
        if getattr(self, "fm1", None) is not None:
            self.fm1.stop()
        from . import files_debug
        if files_debug.get() is not None:
            files_debug.get().stop()
        Adw.Application.do_shutdown(self)

    def new_window(self, locations=None):
        from .files_whats_new import note_launch
        note_launch(self.settings)      # before the menus: they show the NEW tag
        win = FilesWindow(self, locations)
        win.present()
        if not getattr(self, "_new_badge_timer", None):
            from .files_whats_new import badge_seconds_remaining
            remaining = badge_seconds_remaining()
            if remaining:
                self._new_badge_timer = GLib.timeout_add_seconds(remaining, self._expire_new_badge)
        if (not self.settings.get("onboarded") and not getattr(self, "_welcome_shown", False)
                and os.environ.get("HARBOR_NO_WELCOME") != "1"):
            self._welcome_shown = True
            from . import files_welcome
            GLib.timeout_add(350, lambda: files_welcome.show(win) and False)
        elif os.environ.get("HARBOR_NO_WELCOME") != "1" and not getattr(self, "_changes_shown", False):
            from . import files_whats_new
            if self.settings.get("whats_new_seen") != files_whats_new.VERSION:
                self._changes_shown = True
                GLib.idle_add(win.show_whats_new)
        return win

    def _expire_new_badge(self):
        from .files_whats_new import badge_seconds_remaining
        self._new_badge_timer = None
        remaining = badge_seconds_remaining()
        if remaining:
            self._new_badge_timer = GLib.timeout_add_seconds(remaining, self._expire_new_badge)
            return GLib.SOURCE_REMOVE
        for win in self.files_windows():
            win.more_btn.set_menu_model(fm.more_menu(getattr(win, "_pin_label", "Pin to Quick access")))
        return GLib.SOURCE_REMOVE

    def do_command_line(self, cmdline):
        opts = cmdline.get_options_dict()
        force_new = opts.contains("new-window")
        cwd = cmdline.get_cwd()
        locs = []
        for a in cmdline.get_arguments()[1:]:
            if a.startswith("--"):
                if a == "--new-window":
                    force_new = True
                continue
            r = arg_to_location(a, cwd)
            if r:
                locs.append(r)
        win = None if force_new else self.get_active_window()
        if win is None:
            self.new_window(locs or None)
        else:
            for loc, sel in locs:
                win.open_arg(loc, sel, new_tab=True)
            win.present()
        return 0

    def do_activate(self):
        win = self.get_active_window()
        if win is None:
            self.new_window()
        else:
            win.present()


def main(argv=None):
    argv = list(argv if argv is not None else sys.argv)
    return App().run(argv)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

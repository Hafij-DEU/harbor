"""Reefora Files: pure logic (no widgets).

Everything here is testable without a display: names, sorting, paths,
pins, search matching, clipboard formats and the copy/move/delete workers
(synchronous Gio calls meant to run in a worker thread).
"""

import fnmatch
import json
import os
import re
import threading
import time
import stat
import urllib.parse

from gi.repository import Gio, GLib

from . import files_native as _native

# ------------------------------------------------------------------ names

DOUBLE_EXTS = (".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tar.lz", ".tar.lzma")


def split_ext(name):
    """("photo", ".jpg"); dotfiles and folders-like names keep no extension."""
    low = name.lower()
    for ext in DOUBLE_EXTS:
        if low.endswith(ext) and len(name) > len(ext):
            return name[:-len(ext)], name[-len(ext):]
    dot = name.rfind(".")
    if dot <= 0 or dot == len(name) - 1:
        return name, ""
    return name[:dot], name[dot:]


_NUMBERED = re.compile(r"^(.*) \((\d+)\)$")


def unique_name(name, exists, is_dir=False):
    """Return name, or "name (2).ext", "name (3).ext" ... whichever is free.

    exists(candidate) -> bool. A name that already ends in " (N)" counts on
    from N instead of producing "name (2) (2)".
    """
    if not exists(name):
        return name
    stem, ext = (name, "") if is_dir else split_ext(name)
    m = _NUMBERED.match(stem)
    n = 2
    if m:
        stem, n = m.group(1), int(m.group(2)) + 1
    while True:
        cand = "%s (%d)%s" % (stem, n, ext)
        if not exists(cand):
            return cand
        n += 1


def exists_in(folder):
    """exists() callback for unique_name() on a real directory path."""
    return lambda name: os.path.lexists(os.path.join(folder, name))


def validate_name(name, exists=None, old=None):
    """Error text for a bad new file name, or None when it is fine."""
    if name is None or not name.strip():
        return "The name can't be empty."
    if "/" in name or "\0" in name:
        return "A name can't contain \"/\"."
    if name in (".", ".."):
        return "\"%s\" is not a valid name." % name
    if len(name.encode("utf-8", "surrogateescape")) > 255:
        return "The name is too long."
    if exists is not None and name != old and exists(name):
        return "There is already an item named \"%s\" here." % name
    return None


def rename_selection_range(name, is_dir=False):
    """(start, end) of the part to pre-select when renaming (the stem)."""
    if is_dir:
        return 0, len(name)
    stem, _ext = split_ext(name)
    return 0, len(stem)


# ------------------------------------------------------------------ sorting

_DIGITS = re.compile(r"(\d+)")


def natural_key(name):
    """Case-insensitive natural order: "file2" < "file10"."""
    parts = _DIGITS.split(name.casefold())
    return [(0, int(p), "") if p.isdigit() else (1, 0, p) for p in parts if p != ""]


SORT_FIELDS = ("name", "modified", "type", "size")


def sort_key(field, name, is_dir, mtime=0, type_desc="", size=0):
    """Key for one item; folders always sort before files."""
    nk = natural_key(name)
    if field == "modified":
        k = (mtime or 0, nk)
    elif field == "type":
        k = (type_desc.casefold(), nk)
    elif field == "size":
        k = ((0 if is_dir else size or 0), nk)
    else:
        k = (nk,)
    return k


def compare(field, a, b):
    """-1/0/1 for two dicts with name/is_dir/mtime/type/size (ascending)."""
    ka = sort_key(field, a["name"], a["is_dir"], a.get("mtime", 0), a.get("type", ""), a.get("size", 0))
    kb = sort_key(field, b["name"], b["is_dir"], b.get("mtime", 0), b.get("type", ""), b.get("size", 0))
    return (ka > kb) - (ka < kb)


def sort_entries(entries, field="name", descending=False):
    """Folders first (always), then by field. entries: dicts as in compare()."""
    import functools
    dirs = [e for e in entries if e["is_dir"]]
    files = [e for e in entries if not e["is_dir"]]
    cmp = functools.cmp_to_key(lambda a, b: compare(field, a, b))
    dirs.sort(key=cmp, reverse=descending)
    files.sort(key=cmp, reverse=descending)
    return dirs + files


# ------------------------------------------------------------------ paths and locations

def home_dir():
    return GLib.get_home_dir()


# (kind, GLib special dir, icon) in the order This PC / Home / the sidebar show them
USER_FOLDERS = (
    ("Desktop", GLib.UserDirectory.DIRECTORY_DESKTOP, "user-desktop"),
    ("Documents", GLib.UserDirectory.DIRECTORY_DOCUMENTS, "folder-documents"),
    ("Downloads", GLib.UserDirectory.DIRECTORY_DOWNLOAD, "folder-download"),
    ("Pictures", GLib.UserDirectory.DIRECTORY_PICTURES, "folder-pictures"),
    ("Music", GLib.UserDirectory.DIRECTORY_MUSIC, "folder-music"),
    ("Videos", GLib.UserDirectory.DIRECTORY_VIDEOS, "folder-videos"),
)
EXTRA_USER_FOLDERS = (
    ("Templates", GLib.UserDirectory.DIRECTORY_TEMPLATES, "folder-templates"),
    ("Public", GLib.UserDirectory.DIRECTORY_PUBLIC_SHARE, "folder-publicshare"),
)
_KIND_DIR = {k: d for k, d, _i in USER_FOLDERS + EXTRA_USER_FOLDERS}


def user_folder(kind, home=None, xdg=None):
    """Path of a user folder ("Documents", "Desktop", ...) or None.

    The XDG setting wins unless it is unset or points at the home folder
    itself (xdg-user-dirs writes XDG_DOCUMENTS_DIR="$HOME/" when the folder
    was missing once). Then ~/<Name> is used if it exists. xdg is an optional
    {kind: path or None} mapping for tests; by default GLib is asked.
    """
    if kind not in _KIND_DIR:
        raise ValueError("unknown user folder: %s" % kind)
    home = os.path.normpath(home or home_dir())
    if xdg is not None:
        p = xdg.get(kind)
    else:
        try:
            p = GLib.get_user_special_dir(_KIND_DIR[kind])
        except (TypeError, GLib.Error):
            p = None
    if p and os.path.normpath(p) != home:
        return os.path.normpath(p)
    fallback = os.path.join(home, kind)
    return fallback if os.path.isdir(fallback) else None


def user_folders(home=None, xdg=None, extra=False):
    """[(kind, path, icon)] for the folders that exist / are configured."""
    out = []
    for kind, _d, icon in USER_FOLDERS + (EXTRA_USER_FOLDERS if extra else ()):
        p = user_folder(kind, home, xdg)
        if p:
            out.append((kind, p, icon))
    return out


def display_name_for(path, home=None):
    home = home or home_dir()
    if path == home:
        return "Home"
    if path == "/":
        return "This computer"
    return os.path.basename(path.rstrip("/")) or path


def breadcrumbs(path, home=None):
    """[(label, path), ...] for the address bar.

    Paths under the home folder start at "Home"; everything else starts at
    "This computer" (/).
    """
    home = (home or home_dir()).rstrip("/") or "/"
    path = os.path.normpath(path) if path else "/"
    if path == home or path.startswith(home + "/"):
        crumbs = [("Home", home)]
        rest = path[len(home):].strip("/")
        base = home
    else:
        crumbs = [("This computer", "/")]
        rest = path.strip("/")
        base = ""
    for part in [p for p in rest.split("/") if p]:
        base = base + "/" + part if base != "/" else "/" + part
        crumbs.append((part, base))
    return crumbs


def parse_location(text, cwd=None, home=None):
    """Turn what the user typed into the address bar into a location key.

    Returns "home", "trash", a filesystem path, or a URI (for other GIO
    schemes) — or None when the text is empty.
    """
    if text is None:
        return None
    t = text.strip()
    if not t:
        return None
    home = home or home_dir()
    low = t.lower()
    if low in ("home", "quick access"):
        return "home"
    if low in ("trash", "trash:", "trash:/", "trash:///", "recycle bin"):
        return "trash"
    if low in ("this computer", "computer"):
        return "/"
    if re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*://", t) or t.startswith("file:"):
        if low.startswith("file:"):
            g = Gio.File.new_for_uri(t)
            p = g.get_path()
            return os.path.normpath(p) if p else t
        if low.startswith("trash:"):
            return "trash"
        return t
    if t == "~" or t.startswith("~/"):
        t = home + t[1:]
    elif not t.startswith("/"):
        t = os.path.join(cwd or home, t)
    return os.path.normpath(t)


def is_inside(child, parent):
    """True when child equals parent or lives below it (paths)."""
    child = os.path.normpath(child)
    parent = os.path.normpath(parent)
    return child == parent or child.startswith(parent.rstrip("/") + "/")


# ------------------------------------------------------------------ pins (Quick access)

def config_path():
    return os.path.join(GLib.get_user_config_dir(), "harbor", "files.json")


PREVIEW_WIDTHS = {"small": 320, "medium": 420, "large": 560}
PREVIEW_MIN_WIDTH = 260
PREVIEW_MAX_FRACTION = 0.6


def clamp_preview_width(width, window_width=None):
    """Preview pane width: at least 260 px, at most 60% of the window."""
    try:
        width = int(width)
    except (TypeError, ValueError):
        width = PREVIEW_WIDTHS["medium"]
    width = max(PREVIEW_MIN_WIDTH, width)
    if window_width:
        width = min(width, max(PREVIEW_MIN_WIDTH, int(window_width * PREVIEW_MAX_FRACTION)))
    return width


def preview_size_name(width):
    """Nearest of small / medium / large for the Settings row."""
    return min(PREVIEW_WIDTHS, key=lambda k: abs(PREVIEW_WIDTHS[k] - int(width)))


# Share over Wi-Fi auto-stop choices in minutes (0 = never)
SHARE_AUTOSTOP = (15, 30, 60, 120, 0)

FOLDER_PALETTE = {
    "blue": "#3584e4", "teal": "#2190a4", "green": "#3a944a", "yellow": "#c88800",
    "orange": "#ed5b00", "red": "#e62d42", "pink": "#d56199", "purple": "#9141ac",
    "slate": "#6f8396",
}


class Settings:
    """Small JSON store: pinned folders and view preferences.

    Version 2 (Harbor 0.5.0) added many keys; files written by older
    versions load with defaults for the new keys, and keys this version does
    not know are kept on save so a newer Harbor's settings survive.
    """

    VERSION = 2
    DEFAULTS = {"whats_new_seen": "", "first_launch": {}, "pins": [], "view": "details", "icon_size": "large", "show_hidden": False,
                "sort": "name", "descending": False, "details_pane": False,
                "show_extensions": True, "width": 1200, "height": 760, "maximized": False,
                "hidden_defaults": [], "open_to": "thispc", "style": "win11",
                "icons": "modern", "menu_style": "win11", "command_bar": "win11",
                "preview_pane": False, "ribbon_collapsed": False, "show_recent": True,
                "nav_pane": True, "drive_names": {},
                # 0.5.0
                "theme": "follow", "folder_color": "classic", "folder_color_custom": "#9141ac",
                "restore_tabs": False, "last_folder": "", "last_tabs": [],
                "show_status_bar": True, "click_to_open": "double", "confirm_trash": False,
                "show_quick_access": True, "image_thumbnails": True, "doc_thumbnails": False,
                "office_preview": True, "preview_max_mb": 50, "preview_width": 420,
                "open_archives_in_harbor": False, "group_by": "none",
                "network_locations": [], "remote_thumbnails": False,
                "remote_preview_max_mb": 10,
                # Share over Wi-Fi (never starts by itself)
                "share_folders": [], "share_port": 8765, "share_autostop": 30,
                "share_upload_max_mb": 4096, "share_usb": "ask", "share_iface": "", "share_tailscale": False,
                "share_in_sidebar": False, "usb_in_sidebar": False,
                "icon_scope": "global",   # Customize folder: "global" or "harbor"
                "remote_media": "ask",    # big phone video/music: "ask", "stream", "download"
                # 0.5.16
                "folder_sizes": True,
                # 0.5.18
                "ui_design": "win11", "show_storage": True, "onboarded": False, "accent": "",
                "density": "comfortable",
                # glass quick choice, kept in step with ~/.config/harbor/glass-files
                "glass": "harbor"}
    LISTS = ("pins", "hidden_defaults", "last_tabs")
    # settings with a fixed set of values (first one is the default)
    CHOICES = {"open_to": ("thispc", "home", "last"), "style": ("win11", "system"),
               "icons": ("modern", "glossy", "system"), "menu_style": ("win11", "classic", "merged"),
               "command_bar": ("win11", "ribbon"), "ui_design": ("win11", "win10", "custom"),
               "density": ("comfortable", "compact"),
               "glass": ("harbor", "off", "soft", "strong", "planner", "custom"),
               "theme": ("follow", "light", "dark"),
               "folder_color": ("classic", "accent") + tuple(FOLDER_PALETTE) + ("custom",),
               "click_to_open": ("double", "single"), "group_by": ("none", "type", "date")}
    # renamed keys: old name -> (new name, value map or None)
    RENAMED = {"single_click": ("click_to_open", {True: "single", False: "double"}),
               "folder_colour": ("folder_color", None),
               "preview_size": ("preview_width", PREVIEW_WIDTHS)}

    def __init__(self, path=None):
        self.path = path or config_path()
        self.data = dict(self.DEFAULTS)
        for k in self.LISTS + ("network_locations", "share_folders"):
            self.data[k] = []
        self.extra = {}
        self.migrated_from = None
        self.load()

    @classmethod
    def migrate(cls, raw):
        """Old settings dict -> (version 2 dict, unknown keys)."""
        raw = dict(raw)
        version = raw.pop("version", 1)
        for old, (new, vmap) in cls.RENAMED.items():
            if old in raw:
                v = raw.pop(old)
                if vmap is not None:
                    try:
                        v = vmap.get(v)
                    except TypeError:
                        v = None
                if v is not None and new not in raw:
                    raw[new] = v
        # 0.4.x stored a bool-ish int for preview_max_mb in some builds
        if isinstance(raw.get("preview_max_mb"), float):
            raw["preview_max_mb"] = int(raw["preview_max_mb"])
        # before 0.5.18 the ribbon was the only Windows 10 piece
        if "ui_design" not in raw and raw.get("command_bar") == "ribbon":
            raw["ui_design"] = "win10"
        # 0.5.18 test builds called the Custom design "win12"
        if raw.get("ui_design") == "win12":
            raw["ui_design"] = "custom"
        known = {k: v for k, v in raw.items() if k in cls.DEFAULTS}
        extra = {k: v for k, v in raw.items() if k not in cls.DEFAULTS}
        return known, extra, version

    def load(self):
        try:
            with open(self.path, encoding="utf-8") as f:
                raw = json.load(f)
        except (OSError, ValueError):
            return
        if not isinstance(raw, dict):
            return
        known, self.extra, version = self.migrate(raw)
        if version != self.VERSION:
            self.migrated_from = version
        for k, v in known.items():
            d = self.DEFAULTS[k]
            if isinstance(v, type(d)) and not (isinstance(v, bool) and not isinstance(d, bool)):
                self.data[k] = v
        for k in self.LISTS:
            self.data[k] = [p for p in self.data[k] if isinstance(p, str)]
        self.data["network_locations"] = [
            {"url": strip_url_password(n["url"]), "name": str(n.get("name") or "")}
            for n in self.data["network_locations"]
            if isinstance(n, dict) and isinstance(n.get("url"), str) and n["url"]]
        self.data["share_folders"] = [
            {"path": os.path.normpath(n["path"]), "upload": bool(n.get("upload"))}
            for n in self.data["share_folders"]
            if isinstance(n, dict) and isinstance(n.get("path"), str) and n["path"].startswith("/")]
        self.data["drive_names"] = {
            k: v.strip()[:80] for k, v in self.data["drive_names"].items()
            if isinstance(k, str) and isinstance(v, str) and v.strip()}
        if not 1024 <= self.data["share_port"] <= 65535:
            self.data["share_port"] = self.DEFAULTS["share_port"]
        if self.data["share_autostop"] not in SHARE_AUTOSTOP:
            self.data["share_autostop"] = self.DEFAULTS["share_autostop"]
        self.data["share_upload_max_mb"] = min(max(1, self.data["share_upload_max_mb"]), 65536)
        if self.data.get("share_usb") not in ("off", "ask", "auto", "only"):
            self.data["share_usb"] = "ask"
        if self.data["view"] not in ("details", "icons"):
            self.data["view"] = "details"
        if self.data["icon_size"] not in ("large", "medium"):
            self.data["icon_size"] = "large"
        if self.data["sort"] not in SORT_FIELDS:
            self.data["sort"] = "name"
        for k, allowed in self.CHOICES.items():
            if self.data[k] not in allowed:
                self.data[k] = allowed[0]
        if not re.match(r"^#[0-9a-fA-F]{6}$", self.data["folder_color_custom"]):
            self.data["folder_color_custom"] = self.DEFAULTS["folder_color_custom"]
        self.data["preview_width"] = clamp_preview_width(self.data["preview_width"])
        self.data["preview_max_mb"] = min(max(1, self.data["preview_max_mb"]), 2048)
        self.data["remote_preview_max_mb"] = min(max(0, self.data["remote_preview_max_mb"]), 2048)
        if self.data["preview_pane"] and self.data["details_pane"]:
            self.data["details_pane"] = False     # the two panes share one slot

    def save(self):
        os.makedirs(os.path.dirname(self.path), exist_ok=True)
        tmp = self.path + ".tmp"
        out = dict(self.extra)
        out.update(self.data)
        out["version"] = self.VERSION
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(out, f, indent=2)
        os.replace(tmp, self.path)

    def get(self, key, default=None):
        return self.data.get(key, self.DEFAULTS.get(key, default))

    def set(self, key, value):
        self.data[key] = value
        self.save()

    # drive names shown only inside Harbor (key: drive_id())
    def drive_name(self, did):
        return self.data["drive_names"].get(did) if did else None

    def set_drive_name(self, did, name):
        name = (name or "").strip()[:80]
        if name:
            self.data["drive_names"][did] = name
        else:
            self.data["drive_names"].pop(did, None)
        self.save()

    # network locations: never with a password
    def network_locations(self):
        return [dict(n) for n in self.data["network_locations"]]

    def add_network_location(self, url, name=""):
        url = strip_url_password(url)
        for n in self.data["network_locations"]:
            if n["url"] == url:
                if name:
                    n["name"] = name
                self.save()
                return False
        self.data["network_locations"].append({"url": url, "name": name or ""})
        self.save()
        return True

    def rename_network_location(self, url, name):
        for n in self.data["network_locations"]:
            if n["url"] == url:
                n["name"] = name
                self.save()
                return True
        return False

    def remove_network_location(self, url):
        before = len(self.data["network_locations"])
        self.data["network_locations"] = [n for n in self.data["network_locations"]
                                          if n["url"] != url]
        if len(self.data["network_locations"]) != before:
            self.save()
            return True
        return False

    @property
    def pins(self):
        return list(self.data["pins"])

    def is_pinned(self, path):
        return os.path.normpath(path) in self.data["pins"]

    def pin(self, path):
        path = os.path.normpath(path)
        if path not in self.data["pins"]:
            self.data["pins"].append(path)
            self.save()
            return True
        return False

    def unpin(self, path):
        path = os.path.normpath(path)
        if path in self.data["pins"]:
            self.data["pins"].remove(path)
            self.save()
            return True
        return False


# ------------------------------------------------------------------ search

def make_matcher(query):
    """Return match(name) for a search box query.

    Plain text is a case-insensitive substring match; text with * or ? is
    a shell wildcard (also case-insensitive). Several words must all match.
    """
    q = (query or "").strip().casefold()
    if not q:
        return lambda name: False
    if any(c in q for c in "*?["):
        pat = q
        return lambda name: fnmatch.fnmatchcase(name.casefold(), pat)
    words = q.split()
    return lambda name: all(w in name.casefold() for w in words)


def search_walk(root, query, cancel=None, show_hidden=False, limit=5000):
    """Yield matching paths below root (recursive, no symlink following).

    cancel: threading.Event (or anything with is_set()). Unreadable
    folders are skipped silently.
    """
    if _native.available():
        res = _native.search_walk(root, query, cancel=cancel, show_hidden=show_hidden, limit=limit)
        if res is not None:
            yield from res
            return
    match = make_matcher(query)
    stack = [root]
    found = 0
    while stack:
        if cancel is not None and cancel.is_set():
            return
        folder = stack.pop()
        try:
            it = os.scandir(folder)
        except OSError:
            continue
        with it:
            subdirs = []
            for entry in it:
                if cancel is not None and cancel.is_set():
                    return
                name = entry.name
                if not show_hidden and name.startswith("."):
                    continue
                if match(name):
                    yield entry.path
                    found += 1
                    if found >= limit:
                        return
                try:
                    if entry.is_dir(follow_symlinks=False):
                        subdirs.append(entry.path)
                except OSError:
                    pass
            stack.extend(sorted(subdirs, reverse=True))


# ------------------------------------------------------------------ clipboard formats

def strip_url_password(url):
    """Drop a password from scheme://user:pass@host/...; keep the user."""
    m = re.match(r"^([a-zA-Z][a-zA-Z0-9+.-]*://)([^/@]*)@(.*)$", url or "")
    if not m:
        return url
    userinfo = m.group(2).split(":", 1)[0]
    return m.group(1) + (userinfo + "@" if userinfo else "") + m.group(3)


def uris_for(paths):
    return [Gio.File.new_for_path(p).get_uri() for p in paths]


def gnome_copied_files(paths, cut):
    """Payload for x-special/gnome-copied-files (Nautilus format)."""
    return ("cut" if cut else "copy") + "\n" + "\n".join(uris_for(paths))


def uri_list(paths):
    return "".join(u + "\r\n" for u in uris_for(paths))


def parse_copied_files(text):
    """(is_cut, [paths]) from x-special/gnome-copied-files or text/uri-list."""
    if not text:
        return False, []
    lines = [ln.strip() for ln in text.replace("\r", "\n").split("\n")]
    lines = [ln for ln in lines if ln and not ln.startswith("#")]
    cut = False
    if lines and lines[0] in ("copy", "cut"):
        cut = lines.pop(0) == "cut"
    paths = []
    for ln in lines:
        if ln.startswith("file:"):
            p = Gio.File.new_for_uri(ln).get_path()
        elif ln.startswith("/"):
            p = ln
        else:
            continue
        if p:
            paths.append(p)
    return cut, paths


# ------------------------------------------------------------------ formatting

def format_time(ts, now=None):
    """Explorer-style date: "11/11/2026 14:05" in the local format."""
    if not ts:
        return ""
    dt = GLib.DateTime.new_from_unix_local(int(ts))
    if dt is None:
        return ""
    return dt.format("%x %H:%M") or ""


def permission_string(mode):
    """'drwxr-xr-x' from st_mode."""
    import stat
    return stat.filemode(mode)


def item_count_text(n):
    return "1 item" if n == 1 else "%d items" % n


# ------------------------------------------------------------------ file operations (worker side)

REPLACE, SKIP, KEEP_BOTH = "replace", "skip", "keep-both"


class Cancelled(Exception):
    pass


class Job:
    """State shared between a worker thread and the UI.

    ask(src_path, dst_path) -> (choice, apply_to_all) is called from the
    worker when a name is taken; the UI implements it (blocking the worker,
    never the main loop). progress(done, total, current_name) is called from
    the worker too; the UI must hop to the main loop itself.
    """

    def __init__(self, ask=None, progress=None):
        self.cancellable = Gio.Cancellable()
        self.ask_cb = ask
        self.progress_cb = progress
        self.sticky = None   # choice applied to all further conflicts
        self.total = 0
        self.done = 0
        self.items_total = 0
        self.items_done = 0
        self.current_name = ""
        self.src_dir = ""
        self.dest_dir = ""
        self.move = False
        self.started_at = None
        self.paused = False
        self._pause_cond = threading.Condition()
        self._pause_started = None
        self._paused_seconds = 0.0
        self._samples = []   # [(monotonic_ts, done_bytes)]
        self.errors = []
        self.copied = []      # resulting destination paths
        self.skipped = 0
        self.no_trash = []    # paths on a drive with no usable trash

    def cancel(self):
        self.cancellable.cancel()
        with self._pause_cond:
            self._pause_cond.notify_all()

    def pause(self):
        with self._pause_cond:
            if not self.paused:
                self.paused = True
                self._pause_started = time.monotonic()

    def resume(self):
        with self._pause_cond:
            if self.paused:
                self.paused = False
                if self._pause_started is not None:
                    self._paused_seconds += max(0.0, time.monotonic() - self._pause_started)
                    self._pause_started = None
                self._samples.clear()
                self._pause_cond.notify_all()

    def wait_if_paused(self):
        if self.paused:
            with self._pause_cond:
                while self.paused and not self.cancelled:
                    self._pause_cond.wait(0.2)
        self.check()

    @property
    def cancelled(self):
        return self.cancellable.is_cancelled()

    def check(self):
        if self.cancelled:
            raise Cancelled()

    def ask(self, src, dst):
        if self.sticky:
            return self.sticky
        if self.ask_cb is None:
            return KEEP_BOTH
        choice, all_ = self.ask_cb(src, dst)
        if choice is None:
            self.cancel()
            raise Cancelled()
        if all_:
            self.sticky = choice
        return choice

    def progress(self, current):
        self.current_name = current or ""
        if self.progress_cb:
            self.progress_cb(self.done, self.total, current)

    def elapsed(self, now=None):
        if self.started_at is None:
            return 0.0
        now = time.monotonic() if now is None else now
        paused = self._paused_seconds
        if self.paused and self._pause_started is not None:
            paused += max(0.0, now - self._pause_started)
        return max(0.0, now - self.started_at - paused)

    def sample_speed(self, now=None):
        """Record current progress and return smoothed transfer speed in bytes/sec."""
        if self.paused:
            return 0.0
        now = time.monotonic() if now is None else now
        done = self.done
        self._samples.append((now, done))
        cutoff = now - 3.0
        while len(self._samples) > 2 and self._samples[0][0] < cutoff:
            self._samples.pop(0)
        if len(self._samples) >= 2:
            dt = self._samples[-1][0] - self._samples[0][0]
            db = self._samples[-1][1] - self._samples[0][1]
            if dt >= 0.25 and db >= 0:
                return db / dt
        el = self.elapsed(now)
        return (done / el) if el > 0.1 else 0.0

    def eta_seconds(self, speed=None):
        if self.paused or not self.total or self.done >= self.total:
            return None
        spd = self.sample_speed() if speed is None else speed
        if spd <= 0:
            return None
        return max(0.0, (self.total - self.done) / spd)


def tree_size(path, cancel=None):
    """(bytes, files, folders) below path, no symlink following."""
    if _native.available():
        res = _native.tree_size(path, cancel=cancel)
        if res is not None:
            return res
    size = files = folders = 0
    try:
        st = os.lstat(path)
    except OSError:
        return 0, 0, 0
    if not os.path.isdir(path) or os.path.islink(path):
        return st.st_size, 1, 0
    stack = [path]
    while stack:
        if cancel is not None and cancel.is_set():
            break
        d = stack.pop()
        try:
            it = os.scandir(d)
        except OSError:
            continue
        with it:
            for e in it:
                try:
                    if e.is_dir(follow_symlinks=False):
                        folders += 1
                        stack.append(e.path)
                    else:
                        files += 1
                        size += e.stat(follow_symlinks=False).st_size
                except OSError:
                    pass
    return size, files, folders


def _base(path):
    """Basename that survives a trailing slash ("a/" -> "a")."""
    return os.path.basename(path.rstrip("/")) or path


def _isdir(path):
    return os.path.isdir(path) and not os.path.islink(path)


def _copy_file(job, src, dst, overwrite):
    job.wait_if_paused()
    base = job.done
    name = os.path.basename(src)
    job.progress(name)

    # Fast path: native Rust 2 MiB buffered I/O for regular non-symlink files
    if _native.available() and not os.path.islink(src):
        def on_prog(cur):
            job.done = base + cur
            job.progress(name)

        rc = _native.copy_file(
            src,
            dst,
            overwrite=overwrite,
            is_cancelled=lambda: job.cancelled,
            is_paused=lambda: job.paused,
            on_progress=on_prog,
        )
        if rc == 1:
            raise Cancelled()
        if rc == 0:
            try:
                st = os.lstat(src)
                os.utime(dst, ns=(st.st_atime_ns, st.st_mtime_ns))
                job.done = base + st.st_size
            except OSError:
                pass
            job.items_done += 1
            return

    flags = Gio.FileCopyFlags.NOFOLLOW_SYMLINKS | Gio.FileCopyFlags.ALL_METADATA
    if overwrite:
        flags |= Gio.FileCopyFlags.OVERWRITE

    def prog(cur, _tot, *_):
        job.wait_if_paused()
        job.done = base + cur
        job.progress(name)
    Gio.File.new_for_path(src).copy(Gio.File.new_for_path(dst), flags, job.cancellable, prog, None)
    try:
        job.done = base + os.lstat(src).st_size
    except OSError:
        pass
    job.items_done += 1


def _remove_tree(path, cancellable=None):
    if _isdir(path):
        for e in os.scandir(path):
            _remove_tree(e.path, cancellable)
    Gio.File.new_for_path(path).delete(cancellable)


def _transfer(job, src, dest_dir, move, name=None):
    """Copy or move one entry into dest_dir, handling conflicts."""
    job.wait_if_paused()
    name = name or os.path.basename(src.rstrip("/"))
    dst = os.path.join(dest_dir, name)
    merge = False
    overwrite = False
    if os.path.normpath(src) == os.path.normpath(dst):
        if move:
            job.skipped += 1
            return None
        # copy onto itself: always keep both ("name (2)")
        dst = os.path.join(dest_dir, unique_name(name, exists_in(dest_dir), _isdir(src)))
    elif os.path.lexists(dst):
        choice = job.ask(src, dst)
        if choice == SKIP:
            job.skipped += 1
            try:
                sz, fl, _ = tree_size(src)
                job.done += sz
                job.items_done += fl
            except OSError:
                pass
            return None
        if choice == KEEP_BOTH:
            dst = os.path.join(dest_dir, unique_name(name, exists_in(dest_dir), _isdir(src)))
        elif _isdir(src) and _isdir(dst):
            merge = True
        else:
            if _isdir(dst):
                return _replace_folder(job, src, dest_dir, move, name, dst)
            overwrite = True
    # realpath: dest_dir may be (or pass through) a symlink back into src
    if _isdir(src) and (is_inside(dst, src)
                        or is_inside(os.path.realpath(dst), os.path.realpath(src))):
        raise GLib.Error("Can't put a folder inside itself: " + _base(src))

    if move and not merge:
        try:
            flags = Gio.FileCopyFlags.NOFOLLOW_SYMLINKS | Gio.FileCopyFlags.NO_FALLBACK_FOR_MOVE
            if overwrite:
                flags |= Gio.FileCopyFlags.OVERWRITE
            job.progress(name)
            Gio.File.new_for_path(src).move(Gio.File.new_for_path(dst), flags, job.cancellable,
                                            None, None)
            sz, fl, _ = tree_size(dst)
            job.done += sz
            job.items_done += fl
            job.progress(name)
            return dst
        except GLib.Error as e:
            if e.matches(Gio.io_error_quark(), Gio.IOErrorEnum.CANCELLED):
                raise Cancelled()
            # different file system: copy, then delete the source below
    if _isdir(src):
        if not merge:
            os.mkdir(dst)
            try:
                os.chmod(dst, os.stat(src).st_mode & 0o7777)
            except OSError:
                pass
        for e in sorted(os.scandir(src), key=lambda e: e.name):
            _transfer(job, e.path, dst, move)
        if move:
            try:
                os.rmdir(src)
            except OSError:
                pass  # something inside was skipped
    else:
        _copy_file(job, src, dst, overwrite)
        if move:
            Gio.File.new_for_path(src).delete(job.cancellable)
    job.progress(name)
    return dst


def _replace_folder(job, src, dest_dir, move, name, dst):
    """Replace the folder dst by src: the folder is set aside under a hidden name and
    only removed once src is in place; if the copy fails it is put back."""
    aside = os.path.join(dest_dir, ".%s.hb-replace-%s" % (name, os.urandom(4).hex()))
    os.rename(dst, aside)
    try:
        out = _transfer(job, src, dest_dir, move, name)
    except BaseException:
        try:
            if os.path.lexists(dst) and not _isdir(dst):
                os.unlink(dst)  # a half-copied file
            if not os.path.lexists(dst):
                os.rename(aside, dst)
        except OSError:
            pass
        raise
    _remove_tree(aside, job.cancellable)
    return out


def transfer(job, sources, dest_dir, move=False):
    """Copy (or move) sources into dest_dir. Runs synchronously.

    Never overwrites without job.ask() saying REPLACE. Returns job; check
    job.errors / job.copied / job.cancelled afterwards.
    """
    job.move = bool(move)
    job.dest_dir = dest_dir or ""
    if sources:
        job.src_dir = os.path.dirname(sources[0].rstrip("/")) or "/"
    job.started_at = time.monotonic()
    total_bytes = 0
    total_files = 0
    for s in sources:
        sz, fl, _ = tree_size(s)
        total_bytes += sz
        total_files += fl
    job.total = total_bytes
    job.items_total = max(total_files, len(sources))
    for src in sources:
        try:
            if _isdir(src) and (is_inside(dest_dir, src) or is_inside(
                    os.path.realpath(dest_dir), os.path.realpath(src))):
                raise GLib.Error("Can't put a folder inside itself: " + _base(src))
            out = _transfer(job, src, dest_dir, move)
            if out:
                job.copied.append(out)
        except Cancelled:
            break
        except (GLib.Error, OSError) as e:
            if job.cancelled:
                break
            job.errors.append("%s: %s" % (_base(src), getattr(e, "message", None) or e))
    return job


def delete_permanently(job, paths):
    job.total = len(paths)
    for p in paths:
        if job.cancelled:
            break
        try:
            _remove_tree(p, job.cancellable)
        except (GLib.Error, OSError) as e:
            if job.cancelled:
                break
            job.errors.append("%s: %s" % (os.path.basename(p), getattr(e, "message", None) or e))
        job.done += 1
        job.progress(os.path.basename(p))
    return job


def trash_unsupported(err):
    """True when Gio can't trash on this drive at all (no usable .Trash-UID,
    e.g. a root-owned NTFS/FAT mount), as opposed to a per-file failure."""
    return (err.matches(Gio.io_error_quark(), Gio.IOErrorEnum.NOT_SUPPORTED)
            or "trash directory" in (err.message or ""))


def trash_paths(job, paths, trash=None):
    """Move paths to the trash (trash(gfile, cancellable) for tests)."""
    trash = trash or (lambda g, c: g.trash(c))
    job.total = len(paths)
    for p in paths:
        if job.cancelled:
            break
        try:
            trash(Gio.File.new_for_path(p), job.cancellable)
            job.copied.append(p)
        except GLib.Error as e:
            if trash_unsupported(e):
                job.no_trash.append(p)
            else:
                job.errors.append("%s: %s" % (os.path.basename(p), e.message))
        job.done += 1
        job.progress(os.path.basename(p))
    return job


NEW_NAMES = {"text": "New text document.txt", "empty": "New file"}


def new_item(folder, kind):
    """Create "New folder" / "New text document.txt" / "New file" with a free
    name (kind folder, text or empty); return the path."""
    if kind == "folder":
        name = unique_name("New folder", exists_in(folder), is_dir=True)
        path = os.path.join(folder, name)
        os.mkdir(path)
    else:
        name = unique_name(NEW_NAMES.get(kind, NEW_NAMES["text"]), exists_in(folder))
        path = os.path.join(folder, name)
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
        os.close(fd)
    return path


def dir_size(path, cancelled=None, budget=5.0, max_entries=300000):
    """(bytes, complete) of everything under path, staying on its drive and
    never following symlinks. Stops early (complete=False) after budget
    seconds or max_entries entries; (None, False) when cancelled."""
    if _native.available():
        res = _native.dir_size(path, cancelled=cancelled, budget=budget, max_entries=max_entries)
        if res is not None:
            return res
    import time
    start = time.monotonic()
    try:
        dev = os.lstat(path).st_dev
    except OSError:
        return None, False
    total, n, stack = 0, 0, [path]
    while stack:
        if cancelled is not None and cancelled():
            return None, False
        try:
            it = os.scandir(stack.pop())
        except OSError:
            continue
        with it:
            for e in it:
                n += 1
                try:
                    st = e.stat(follow_symlinks=False)
                    if e.is_dir(follow_symlinks=False):
                        if st.st_dev == dev:
                            stack.append(e.path)
                    else:
                        total += st.st_size
                except OSError:
                    continue
        if n > max_entries or (budget and time.monotonic() - start > budget):
            return total, False
    return total, True


def rename_path(path, new_name):
    """Rename in place; refuses bad or existing names (raises ValueError)."""
    folder = os.path.dirname(path)
    old = os.path.basename(path)
    err = validate_name(new_name, exists_in(folder), old)
    if err:
        raise ValueError(err)
    if new_name == old:
        return path
    g = Gio.File.new_for_path(path)
    out = g.set_display_name(new_name, None)
    return out.get_path()


def restore_target(orig_path):
    """Where a trashed item goes back to: orig path, or "name (2)" if taken."""
    folder = os.path.dirname(orig_path)
    name = os.path.basename(orig_path)
    return os.path.join(folder, unique_name(name, exists_in(folder)))


def run_in_thread(fn, done=None):
    """Run fn() in a daemon thread; done(result_or_exc) on the main loop."""
    def worker():
        try:
            res = fn()
        except Exception as e:  # pragma: no cover - surfaced to the UI
            res = e
        if done is not None:
            GLib.idle_add(lambda: (done(res), False)[1])
    t = threading.Thread(target=worker, daemon=True)
    t.start()
    return t


def quote_path(path):
    """Copy-as-path text (quoted like Explorer when it has spaces)."""
    return '"%s"' % path if " " in path else path


def uri_to_label(uri):
    return urllib.parse.unquote(uri)


# ------------------------------------------------------------------ terminal

# (program, argv builder). ptyxis is the GNOME 50 default terminal.
TERMINALS = (
    ("ptyxis", lambda p: ["ptyxis", "--new-window", "--working-directory=" + p]),
    ("gnome-terminal", lambda p: ["gnome-terminal", "--working-directory=" + p]),
    ("kgx", lambda p: ["kgx", "--working-directory=" + p]),
    ("konsole", lambda p: ["konsole", "--workdir", p]),
    ("xfce4-terminal", lambda p: ["xfce4-terminal", "--working-directory=" + p]),
    ("tilix", lambda p: ["tilix", "--working-directory=" + p]),
    ("alacritty", lambda p: ["alacritty", "--working-directory", p]),
    ("kitty", lambda p: ["kitty", "--directory", p]),
    ("foot", lambda p: ["foot", "--working-directory=" + p]),
    ("wezterm", lambda p: ["wezterm", "start", "--cwd", p]),
    ("xterm", lambda p: ["xterm", "-e", "cd " + _sh_quote(p) + " && exec \"${SHELL:-sh}\""]),
)


def _sh_quote(s):
    import shlex
    return shlex.quote(s)


def terminal_argv(path, have):
    """argv that opens a terminal in path, or None when no terminal is installed."""
    for prog, build in TERMINALS:
        if have(prog):
            return build(path)
    return None


# ------------------------------------------------------------------ archives

ARCHIVE_EXTS = (".zip", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.bz2", ".tbz2",
                ".tbz", ".tar.zst", ".tzst", ".tar.lzma")


def archive_kind(name):
    """"zip", "tar" or None, from the file name."""
    low = name.lower()
    if low.endswith(".zip"):
        return "zip"
    if any(low.endswith(e) for e in ARCHIVE_EXTS):
        return "tar"
    return None


def archive_stem(name):
    low = name.lower()
    for ext in sorted(ARCHIVE_EXTS, key=len, reverse=True):
        if low.endswith(ext) and len(name) > len(ext):
            return name[:-len(ext)]
    return split_ext(name)[0]


def safe_member_path(dest, member):
    """Where archive member `member` lands below dest.

    Raises ValueError for absolute names, ".." parts or anything else that
    would end up outside dest (zip-slip).
    """
    name = member.replace("\\", "/")
    if not name or name.startswith("/") or re.match(r"^[a-zA-Z]:", name) or "\0" in name:
        raise ValueError("unsafe path in archive: %s" % member)
    parts = [p for p in name.split("/") if p not in ("", ".")]
    if any(p == ".." for p in parts):
        raise ValueError("unsafe path in archive: %s" % member)
    if not parts:
        return os.path.realpath(dest)
    out = os.path.normpath(os.path.join(dest, *parts))
    root = os.path.realpath(dest)
    if not is_inside(os.path.realpath(out), root):
        raise ValueError("unsafe path in archive: %s" % member)
    return out


def _check_tar_member(dest, m):
    safe_member_path(dest, m.name)
    if m.issym() or m.islnk():
        link = m.linkname
        if link.startswith("/"):
            raise ValueError("unsafe link in archive: %s -> %s" % (m.name, link))
        base = os.path.dirname(m.name) if m.issym() else ""
        safe_member_path(dest, os.path.join(base, link) if base else link)


def extract_archive(job, archive, dest_parent):
    """Extract archive into a new folder "<stem>" (unique) in dest_parent.

    Every member is checked before anything is written; one unsafe member
    refuses the whole archive. Returns the new folder (also in job.copied).
    """
    import shutil
    import stat
    import tarfile
    import zipfile
    kind = archive_kind(os.path.basename(archive))
    if kind is None:
        raise ValueError("not an archive")
    folder = os.path.join(dest_parent, unique_name(archive_stem(os.path.basename(archive)),
                                                   exists_in(dest_parent), is_dir=True))
    if kind == "zip":
        with zipfile.ZipFile(archive) as zf:
            infos = zf.infolist()
            for i in infos:
                safe_member_path(folder, i.filename)
            job.total = sum(i.file_size for i in infos) or 1
            os.mkdir(folder)
            try:
                for i in infos:
                    job.check()
                    out = safe_member_path(folder, i.filename)
                    if i.is_dir():
                        os.makedirs(out, exist_ok=True)
                        continue
                    os.makedirs(os.path.dirname(out), exist_ok=True)
                    with zf.open(i) as src, open(out, "xb") as dst:
                        while True:
                            job.check()
                            chunk = src.read(1 << 20)
                            if not chunk:
                                break
                            dst.write(chunk)
                            job.done += len(chunk)
                            job.progress(i.filename)
                    mode = (i.external_attr >> 16) & 0o777
                    if mode and not stat.S_ISLNK(i.external_attr >> 16):
                        os.chmod(out, mode | 0o600)
            except BaseException:
                shutil.rmtree(folder, ignore_errors=True)
                raise
    else:
        with tarfile.open(archive, "r:*") as tf:
            members = tf.getmembers()
            for m in members:
                _check_tar_member(folder, m)
            members = [m for m in members if m.isreg() or m.isdir() or m.issym() or m.islnk()]
            job.total = sum(m.size for m in members) or 1
            os.mkdir(folder)
            try:
                for m in members:
                    job.check()
                    tf.extract(m, folder, set_attrs=True, filter="data")
                    job.done += m.size
                    job.progress(m.name)
            except BaseException:
                shutil.rmtree(folder, ignore_errors=True)
                raise
    job.copied.append(folder)
    return folder


def zip_name_for(paths):
    """Default archive name: first item's name (Explorer style)."""
    first = os.path.basename(paths[0].rstrip("/"))
    stem = first if os.path.isdir(paths[0]) else split_ext(first)[0]
    return (stem or "Archive") + ".zip"


def compress_zip(job, paths, dest_zip):
    """Write paths (files and folders, recursive, symlinks not followed into
    folders) into dest_zip. Removes the partial file on error or cancel."""
    import zipfile
    base = os.path.dirname(os.path.normpath(paths[0]))
    entries = []   # (abs path, arcname, is_dir)
    for p in paths:
        p = os.path.normpath(p)
        top = os.path.relpath(p, base)
        if os.path.isdir(p) and not os.path.islink(p):
            entries.append((p, top, True))
            for d, dirs, files in os.walk(p, followlinks=False):
                dirs.sort()
                rel = os.path.relpath(d, base)
                for name in dirs:
                    full = os.path.join(d, name)
                    if os.path.islink(full):
                        continue
                    entries.append((full, os.path.join(rel, name), True))
                for name in sorted(files):
                    entries.append((os.path.join(d, name), os.path.join(rel, name), False))
        else:
            entries.append((p, top, False))
    dest_real = os.path.realpath(dest_zip)
    entries = [e for e in entries if os.path.realpath(e[0]) != dest_real]
    job.total = 0
    for full, _arc, is_dir in entries:
        if not is_dir:
            try:
                job.total += os.stat(full).st_size
            except OSError:
                pass
    fd = os.open(dest_zip, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
    try:
        with os.fdopen(fd, "wb") as raw, zipfile.ZipFile(raw, "w", zipfile.ZIP_DEFLATED) as zf:
            for full, arc, is_dir in entries:
                job.check()
                if is_dir:
                    zf.writestr(zipfile.ZipInfo.from_file(full, arc + "/"), b"")
                    continue
                # O_NONBLOCK so a FIFO (or a link to one) can't block open();
                # anything that isn't a regular file is skipped and reported
                try:
                    sfd = os.open(full, os.O_RDONLY | os.O_NONBLOCK)
                except OSError as e:
                    job.errors.append("%s: %s" % (arc, e.strerror or e))
                    continue
                try:
                    if not stat.S_ISREG(os.fstat(sfd).st_mode):
                        os.close(sfd)
                        job.skipped += 1
                        job.errors.append("%s: skipped (not a regular file)" % arc)
                        continue
                    os.set_blocking(sfd, True)
                    zinfo = zipfile.ZipInfo.from_file(full, arc)
                except OSError as e:
                    os.close(sfd)
                    job.errors.append("%s: %s" % (arc, e.strerror or e))
                    continue
                zinfo.compress_type = zipfile.ZIP_DEFLATED
                with os.fdopen(sfd, "rb") as src, zf.open(zinfo, "w") as dst:
                    while True:
                        job.check()
                        chunk = src.read(1 << 20)
                        if not chunk:
                            break
                        dst.write(chunk)
                        job.done += len(chunk)
                        job.progress(arc)
    except BaseException:
        try:
            os.unlink(dest_zip)
        except OSError:
            pass
        raise
    job.copied.append(dest_zip)
    return dest_zip


# ------------------------------------------------------------------ command bar rules

def command_states(kind, sel, can_paste=False, writable=True, n_items=0):
    """Which commands are enabled.

    kind: home, thispc, folder, search, trash, network (any other non-path
    location). sel: one dict per selected item with keys is_dir, local
    (has a path), can_rename, can_trash, archive (bool).
    """
    n = len(sel)
    listing = kind in ("folder", "search", "trash", "network")
    files = kind in ("folder", "search")
    local = n > 0 and all(s.get("local") for s in sel)
    one = sel[0] if n == 1 else {}
    st = {
        "new": kind == "folder" and writable,
        "cut": files and local and all(s.get("can_trash", True) for s in sel),
        "copy": files and local,
        "paste": kind == "folder" and writable and can_paste,
        "rename": files and n > 0 and local and all(s.get("can_rename", True) for s in sel),
        "delete": (files and local) or (kind == "trash" and n > 0),
        "delete-permanent": (files and local) or (kind == "trash" and n > 0),
        "restore": kind == "trash" and n > 0,
        "empty-trash": kind == "trash" and n_items > 0,
        "open": n > 0 and kind != "trash",
        "open-new-tab": n > 0 and kind != "trash" and all(s.get("is_dir") for s in sel),
        "open-with": n == 1 and kind != "trash" and not one.get("is_dir"),
        "copy-path": (n > 0 and local) or (n == 0 and kind == "folder"),
        "compress": files and local,
        "extract": files and n == 1 and local and bool(one.get("archive")),
        "pin": (n == 1 and bool(one.get("is_dir")) and bool(one.get("local"))
                and kind != "trash") or (n == 0 and kind == "folder"),
        "terminal": kind == "folder" or (kind == "search" and n == 1 and bool(one.get("is_dir"))
                                         and bool(one.get("local"))),
        "properties": n > 0 or kind in ("folder", "trash"),
        "select-all": listing,
        "select-none": listing and n > 0,
        "invert-selection": listing,
        "sort": listing,
        "view": listing,
    }
    return st


def status_text(n_items, n_selected=0, selected_size=None):
    """Status bar text: "12 items  |  2 items selected  4.0 KB"."""
    from .common import human_size
    text = item_count_text(n_items)
    if n_selected:
        text += "  |  %s selected" % item_count_text(n_selected)
        if selected_size is not None:
            text += "  " + human_size(selected_size)
    return text


# ------------------------------------------------------------------ locations

HOME_PAGE, THIS_PC = "home", "thispc"
TRASH_URI, NETWORK_URI = "trash:///", "network:///"


def location_for(key):
    """Normalise parse_location()/show_page keys to a tab location:
    "home", "thispc" or a URI."""
    if key in (HOME_PAGE, THIS_PC):
        return key
    if key == "trash":
        return TRASH_URI
    if key == "/":
        return Gio.File.new_for_path("/").get_uri()
    if key.startswith("/"):
        return Gio.File.new_for_path(key).get_uri()
    return key


def location_kind(loc):
    if loc in (HOME_PAGE, THIS_PC):
        return loc
    if loc.startswith("trash:"):
        return "trash"
    if loc.startswith("file:"):
        return "folder"
    return "network"


def location_title(loc, home=None, path=None):
    """Tab title for a location ("Home", "This PC", "Documents", ...)."""
    home = home or home_dir()
    if loc == HOME_PAGE:
        return "Home"
    if loc == THIS_PC:
        return "This PC"
    if loc.startswith("trash:"):
        return "Trash"
    if loc.rstrip("/") in ("network:", "network:/"):
        return "Network"
    if path is None and loc.startswith("file:"):
        path = Gio.File.new_for_uri(loc).get_path()
    if path:
        path = os.path.normpath(path)
        if path == os.path.normpath(home):
            return "My files"
        if path == "/":
            return "File System"
        return os.path.basename(path)
    g = Gio.File.new_for_uri(loc)
    base = g.get_basename()
    if base and base != "/":
        return urllib.parse.unquote(base)
    return urllib.parse.unquote(loc)


def parent_location(loc):
    """Location for the Up button, or None."""
    if loc in (HOME_PAGE, THIS_PC):
        return None
    g = Gio.File.new_for_uri(loc)
    p = g.get_parent()
    if p is None:
        return THIS_PC if loc.startswith("file:") else None
    return p.get_uri()


def start_location(settings):
    """Where a new window / tab opens (Options > General > Open Reefora Files to)."""
    mode = settings.get("open_to")
    if mode == "home":
        return HOME_PAGE
    if mode == "last":
        last = settings.get("last_folder")
        if last and (not last.startswith("file:")
                     or os.path.isdir(Gio.File.new_for_uri(last).get_path() or "")):
            return last
    return THIS_PC


# ------------------------------------------------------------------ FileManager1 (D-Bus)

def _uri_path(uri):
    if uri.startswith("/"):
        return os.path.normpath(uri)
    g = Gio.File.new_for_uri(uri) if "://" in uri or uri.startswith("file:") \
        else Gio.File.new_for_path(uri)
    return g.get_path()


def fm1_targets(method, uris):
    """org.freedesktop.FileManager1 call -> what to open.

    ShowFolders  -> [(folder location, None)], one per folder
    ShowItems    -> [(parent folder location, [paths to select])], grouped by
                    parent in the order the parents first appear
    ShowItemProperties -> [(location, None)] (the window shows Properties)
    Bad / empty entries are skipped. Non-file URIs are kept as locations.
    """
    out = []
    if method == "ShowItems":
        groups = {}
        for u in uris or []:
            if not isinstance(u, str) or not u.strip():
                continue
            p = _uri_path(u.strip())
            if p:
                parent = os.path.dirname(p.rstrip("/")) or "/"
                loc = location_for(parent)
                if loc not in groups:
                    groups[loc] = []
                    out.append((loc, groups[loc]))
                groups[loc].append(p)
            else:
                g = Gio.File.new_for_uri(u.strip())
                par = g.get_parent()
                out.append(((par or g).get_uri(), None))
        return out
    if method in ("ShowFolders", "ShowItemProperties"):
        for u in uris or []:
            if not isinstance(u, str) or not u.strip():
                continue
            p = _uri_path(u.strip())
            out.append((location_for(p) if p else u.strip(), None))
        return out
    raise ValueError("unknown FileManager1 method: %s" % method)


# ------------------------------------------------------------------ default file manager

FILES_DESKTOP = "io.github.hafij_deu.Harbor.Files.desktop"
NAUTILUS_DESKTOP = "org.gnome.Nautilus.desktop"


def default_fm_query_argv():
    return ["xdg-mime", "query", "default", "inode/directory"]


def default_fm_set_argv(desktop_id):
    return ["xdg-mime", "default", desktop_id, "inode/directory"]


def default_fm_state(query_output, ours=FILES_DESKTOP):
    """"harbor", "other" or "unknown" from `xdg-mime query default` output."""
    cur = (query_output or "").strip().splitlines()
    cur = cur[0].strip() if cur else ""
    if not cur:
        return "unknown"
    return "harbor" if cur == ours else "other"


# ------------------------------------------------------------------ Wi-Fi power saving
# Power saving on the PC's Wi-Fi card adds up to seconds of delay per round
# trip, which makes phone and network folders slow. NetworkManager keeps the
# choice per Wi-Fi profile (802-11-wireless.powersave: 2 = off, 3 = on);
# the user can change it without a password. It can't be reapplied to a live
# connection, so it takes effect the next time Wi-Fi connects.

WIFI_PS_QUERY = r"""
for d in $(nmcli -t -f DEVICE,TYPE device 2>/dev/null | sed -n 's/:wifi$//p'); do
  printf 'live %s %s\n' "$d" "$(iw dev "$d" get power_save 2>/dev/null | sed -n 's/.*: *//p')"
done
nmcli -t -f UUID,TYPE connection show 2>/dev/null | sed -n 's/:802-11-wireless$//p' | while read -r u; do
  printf 'conn %s %s\n' "$u" "$(nmcli -g 802-11-wireless.powersave connection show "$u" 2>/dev/null)"
done
printf 'global %s\n' "$(cat /usr/lib/NetworkManager/conf.d/*.conf /etc/NetworkManager/NetworkManager.conf \
  /etc/NetworkManager/conf.d/*.conf 2>/dev/null | sed -n 's/^[[:space:]]*wifi\.powersave[[:space:]]*=[[:space:]]*//p' | tail -n1)"
"""


def wifi_ps_query_argv():
    return ["sh", "-c", WIFI_PS_QUERY]


def wifi_ps_state(output):
    """{"live": {device: bool}, "conns": {uuid: value}} from the query output."""
    live, conns, glob = {}, {}, ""
    for line in (output or "").splitlines():
        parts = line.split()
        if parts and parts[0] == "global":
            glob = parts[1] if len(parts) > 1 else ""
        elif len(parts) >= 2 and parts[0] == "live":
            v = parts[2].lower() if len(parts) > 2 else ""
            if v in ("on", "off"):
                live[parts[1]] = v == "on"
        elif len(parts) >= 2 and parts[0] == "conn":
            conns[parts[1]] = parts[2].lower() if len(parts) > 2 else ""
    return {"live": live, "conns": conns, "global": glob}


def wifi_ps_saved_on(state):
    """True/False for what the Wi-Fi profiles ask for, None without Wi-Fi.

    A profile set to "default" follows NetworkManager's global
    wifi.powersave (2 = off); anything else there counts as on."""
    vals = list(state["conns"].values())
    if not vals:
        return None
    glob_on = state.get("global", "") not in ("2", "disable")

    def on(v):
        if v in ("disable", "2"):
            return False
        if v in ("enable", "3"):
            return True
        return glob_on
    return any(on(v) for v in vals)


def wifi_ps_set_argv(uuids, on):
    value = "3" if on else "2"
    return ["sh", "-c",
            'for u; do nmcli connection modify "$u" 802-11-wireless.powersave %s || exit 1; done'
            % value, "sh"] + list(uuids)


# ------------------------------------------------------------------ Send to / shortcuts

def shortcut_name(name, exists, is_dir=False):
    """Explorer's "Name - Shortcut", made unique. Files keep their extension
    at the end ("report - Shortcut.pdf") so the link still opens with the right
    app; folders get the plain form."""
    if is_dir:
        base = "%s - Shortcut" % name
        return unique_name(base, exists, is_dir=True)
    stem, ext = split_ext(name)
    return unique_name("%s - Shortcut%s" % (stem or name, ext), exists)


def create_shortcut(target, folder, name=None):
    """Make a symlink to target in folder; return its path. Never overwrites."""
    target = os.path.abspath(target)
    is_dir = os.path.isdir(target)
    base = name or os.path.basename(target.rstrip("/")) or target
    link_name = shortcut_name(base, exists_in(folder), is_dir) if name is None \
        else unique_name(base, exists_in(folder), is_dir)
    path = os.path.join(folder, link_name)
    os.symlink(target, path)
    return path


MESHDROP_EXE = "/opt/MeshDrop/meshdrop-desktop"


def meshdrop_exe():
    """Reefora Drop's app (own file-sharing app) if installed, else ""."""
    import shutil
    if os.access(MESHDROP_EXE, os.X_OK):
        return MESHDROP_EXE
    return shutil.which("meshdrop-desktop") or ""


def send_to_targets(home=None, desktop=None, documents=None, removable=(), meshdrop=None):
    """Send to submenu entries: [(label, kind, dest)] with kind zip / meshdrop /
    link / copy. meshdrop: app path, "" for none, None to look it up."""
    home = home or home_dir()
    if desktop is None and documents is None:
        desktop, documents = user_folder("Desktop", home), user_folder("Documents", home)
    out = [("Compressed (zipped) folder", "zip", None)]
    if meshdrop is None:
        meshdrop = meshdrop_exe()
    if meshdrop:
        out.append(("Reefora Drop", "meshdrop", meshdrop))
    if desktop and os.path.normpath(desktop) != os.path.normpath(home):
        out.append(("Desktop (create shortcut)", "link", desktop))
    if documents and os.path.normpath(documents) != os.path.normpath(home):
        out.append(("Documents", "copy", documents))
    for label, path in removable:
        if path:
            out.append((label, "copy", path))
    return out


# ------------------------------------------------------------------ preview pane

PREVIEW_TEXT_LIMIT = 64 * 1024
_TEXTISH = ("application/json", "application/xml", "application/javascript",
            "application/x-shellscript", "application/x-yaml", "application/toml",
            "application/x-desktop", "application/sql", "application/x-php",
            "application/x-perl", "application/x-ruby", "application/x-m4",
            "application/x-wine-extension-ini", "application/x-subrip")
_TEXT_EXTS = (".txt", ".md", ".log", ".py", ".c", ".h", ".cpp", ".rs", ".go", ".js", ".ts",
              ".json", ".yml", ".yaml", ".toml", ".ini", ".cfg", ".conf", ".sh", ".css",
              ".html", ".xml", ".csv", ".rst", ".java", ".kt", ".sql", ".srt", ".desktop")
_FONT_EXTS = (".ttf", ".otf", ".woff", ".woff2")


OFFICE_EXTS = {".docx": "word", ".doc": "word", ".odt": "word", ".rtf": "word",
               ".pptx": "slides", ".xlsx": "sheet", ".csv": "sheet", ".tsv": "sheet"}


def office_kind(name):
    """"word", "slides", "sheet" or None (Craft Suite preview)."""
    return OFFICE_EXTS.get(os.path.splitext((name or "").lower())[1])


def preview_kind(content_type, name="", is_dir=False):
    """What the preview pane shows: folder, image, text, pdf, office, video,
    audio, font or none."""
    if is_dir:
        return "folder"
    ct = (content_type or "").lower()
    low = (name or "").lower()
    ext = os.path.splitext(low)[1]
    if ext in (".deb", ".apk"):
        return "package"
    if ext in OFFICE_EXTS:
        return "office"
    if ct == "application/pdf" or ext == ".pdf":
        return "pdf"
    if ct.startswith("font/") or ct in ("application/x-font-ttf", "application/x-font-otf",
                                        "application/vnd.ms-opentype") or ext in _FONT_EXTS:
        return "font"
    if ct.startswith("image/") and "djvu" not in ct:
        return "image"
    if ct.startswith("video/"):
        return "video"
    if ct.startswith("audio/"):
        return "audio"
    if ct.startswith("text/") or ct in _TEXTISH:
        return "text"
    if ct and ct not in ("application/octet-stream", "inode/x-unknown"):
        try:
            if Gio.content_type_is_a(ct, "text/plain"):
                return "text"
        except TypeError:
            pass
        return "none"
    if ext in (".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".svg"):
        return "image"
    if ext in _TEXT_EXTS:
        return "text"
    return "none"


def read_text_preview(path, limit=PREVIEW_TEXT_LIMIT):
    """(text, truncated): the first `limit` bytes as UTF-8 (bad bytes replaced)."""
    with open(path, "rb") as f:
        data = f.read(limit + 1)
    truncated = len(data) > limit
    data = data[:limit]
    import codecs
    # final=not truncated: a multi-byte character cut at the limit is dropped,
    # not shown as a replacement character
    text = codecs.getincrementaldecoder("utf-8")("replace").decode(data, final=not truncated)
    return text.replace("\0", "\ufffd"), truncated

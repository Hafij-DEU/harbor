"""Release notes inside Harbor Files."""

import time
from pathlib import Path

from gi.repository import Adw

from . import FILES_VERSION as VERSION

RELEASES = (
    (VERSION, "Native Rust core engine (libharbor_files_core) accelerating recursive search, folder size calculations, and pre-transfer tree scanning with automatic fallback."),
    ("0.5.68", "Modern Windows 11-style transfer progress window with a live accent speed graph, stat tiles, current file pill, and cleaner layout."),
    ("0.5.67", "Dedicated transfer progress window for copy and move operations with percentage, speed, ETA, items remaining, and Pause/Resume/Cancel controls."),
    ("0.5.66", "What’s new opens after an update and is available from the Harbor Files menu."),
    ("0.5.63", "Confirm before closing during a transfer. Paste into the mounted Drive to queue MeshDrop uploads, and merge or number same-name folders."),
    ("0.5.62", "Fixed a sidebar settings error that could open Harbor Files to a blank window."),
    ("0.5.61", "Show friendly names for MeshDrop and Google Drive locations under This PC."),
    ("0.5.60", "Access MeshDrop device files and Google Drive from the sidebar."),
)


def badge_seconds_remaining():
    return max(0, int(Path(__file__).stat().st_ctime + 3 * 24 * 60 * 60 - time.time() + 0.999))


def show(parent, settings):
    dialog = Adw.AlertDialog(
        heading="What’s new in Harbor Files",
        body="\n\n".join(f"{version}\n{change}" for version, change in RELEASES),
    )
    dialog.add_response("close", "Done")
    dialog.set_default_response("close")
    dialog.set_close_response("close")
    dialog.connect("response", lambda *_: settings.set("whats_new_seen", VERSION))
    dialog.present(parent)

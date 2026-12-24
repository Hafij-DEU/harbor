"""System tray (AppIndicator) helper for Harbor Task Manager (runs in a tiny GTK 3 process)."""

import os
import signal
import subprocess
import sys

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402

try:
    gi.require_version("AyatanaAppIndicator3", "0.1")
    from gi.repository import AyatanaAppIndicator3 as AppIndicator  # noqa: E402
except ValueError:
    AppIndicator = None

ICON = "io.github.hafij_deu.Harbor.TaskManager"


def main():
    if AppIndicator is None:
        return 0
    parent_pid = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else None

    ind = AppIndicator.Indicator.new(
        "harbor-taskmgr",
        ICON,
        AppIndicator.IndicatorCategory.APPLICATION_STATUS,
    )
    ind.set_title("Reefora Tasks")
    ind.set_status(AppIndicator.IndicatorStatus.ACTIVE)

    menu = Gtk.Menu()
    open_item = Gtk.MenuItem(label="Open Reefora Tasks")
    open_item.connect("activate", lambda *_: subprocess.Popen(["harbor-taskmgr"]))
    menu.append(open_item)

    menu.append(Gtk.SeparatorMenuItem())

    stop_item = Gtk.MenuItem(label="Don't run in background")
    stop_item.connect("activate", lambda *_: subprocess.Popen(
        ["gapplication", "action", ICON, "stop-background"]))
    menu.append(stop_item)

    quit_item = Gtk.MenuItem(label="Quit")

    def on_quit(*_):
        if parent_pid:
            try:
                os.kill(parent_pid, signal.SIGTERM)
            except OSError:
                pass
        Gtk.main_quit()

    quit_item.connect("activate", on_quit)
    menu.append(quit_item)
    menu.show_all()
    ind.set_menu(menu)

    if parent_pid:
        def check_parent():
            try:
                os.kill(parent_pid, 0)
                return True
            except OSError:
                Gtk.main_quit()
                return False
        GLib.timeout_add_seconds(2, check_parent)

    Gtk.main()
    return 0


if __name__ == "__main__":
    sys.exit(main())

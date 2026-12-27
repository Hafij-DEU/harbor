"""One-time uploads for paste into Reefora Drop's Google Drive mount."""

import http.client
import json
import os
from pathlib import Path
import socket
from urllib.parse import unquote, urlsplit


def mounted_drive_destination(path):
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    if not runtime:
        return None
    rel = os.path.relpath(path, os.path.join(runtime, "gvfs")).split(os.sep)
    mount, *destination = rel
    if not mount.startswith("dav:"):
        return None
    parts = dict(piece.split("=", 1) for piece in mount[4:].split(",") if "=" in piece)
    if parts.get("host") != "127.0.0.1" or parts.get("ssl") != "false":
        return None
    if unquote(parts.get("prefix", "")).rstrip("/") != "/webdav":
        return None
    config = Path(os.environ.get("MESHDROP_HOME") or (
        Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "meshdrop"))
    try:
        marker = urlsplit((config / "gdrive-dav-url").read_text().strip())
        port = int(parts.get("port", ""))
        if marker.scheme == "dav" and marker.hostname == "127.0.0.1" and marker.port == port:
            return port, destination
    except (OSError, ValueError):
        return None
    return None


class DriveConflict(ValueError):
    def __init__(self, message, conflict):
        super().__init__(message)
        self.item_name = conflict["name"]
        self.can_merge = conflict["canMerge"]


class _MeshDropSocket(http.client.HTTPConnection):
    def __init__(self, port):
        super().__init__("localhost")
        self.socket_path = os.path.join(os.environ["XDG_RUNTIME_DIR"], f"meshdrop-drive-paste-{port}.sock")

    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(3)
        self.sock.connect(self.socket_path)
        self.sock.settimeout(None)  # a large folder can take time to prepare


def drive_action(port, destination, **action):
    conn = _MeshDropSocket(port)
    try:
        conn.request("POST", "/paste", json.dumps({
            "port": port, "destination": destination, **action,
        }), headers={"Content-Type": "application/json"})
        response = conn.getresponse()
        result = json.load(response)
        if response.status == 409 and result.get("conflict"):
            raise DriveConflict(result["message"], result["conflict"])
        if response.status != 200:
            raise ValueError(result["message"])
        return result["message"]
    finally:
        conn.close()


def queue_mounted_paste(port, destination, paths, cut, conflict=None):
    resolution = {"conflict": conflict} if conflict else {}
    sources = [mounted_drive_destination(path) for path in paths]
    if any(source is not None for source in sources):
        if any(source is None or source[0] != port for source in sources):
            raise ValueError("Paste Drive items and local items separately.")
        return drive_action(port, destination, operation="relocate",
                            sources=[source[1] for source in sources], cut=cut, **resolution)
    return drive_action(port, destination, paths=paths, cut=cut, **resolution)

#!/bin/bash
# Build Files (Python) and Task Manager (Rust and GTK) independently.
set -euo pipefail
cd "$(dirname "$0")"

declare -A ID=([taskmgr]=TaskManager [files]=Files)
# Ship only finished apps: each one has a launcher in bin/.
APPS=("$@")
if [ ${#APPS[@]} -eq 0 ]; then
    for b in bin/harbor-*; do APPS+=("${b#bin/harbor-}"); done
fi

version_of() {
    if [ "$1" = taskmgr ]; then
        sed -n 's/^version *= *"\(.*\)"/\1/p' taskmgr/Cargo.toml
        return
    fi
    local key
    key=$(echo "$1" | tr '[:lower:]' '[:upper:]')_VERSION
    sed -n "s/^$key = \"\(.*\)\"/\1/p" src/harbor/__init__.py
}

control() {   # app version stage
    local app=$1 v=$2 stage=$3 depends recommends desc
    depends="python3 (>= 3.10), python3-gi, gir1.2-gtk-4.0, gir1.2-adw-1 (>= 1.7), gir1.2-glib-2.0"
    if [ "$app" = files ]; then
        # gtk-3.0: the Share over Wi-Fi tray process (app indicators are GTK 3)
        depends="$depends, 7zip, gir1.2-gtk-3.0"
        recommends="7zip-rar, python3-qrcode, gvfs-backends, gir1.2-ayatanaappindicator3-0.1, gir1.2-gstreamer-1.0, gstreamer1.0-plugins-bad, gstreamer1.0-gtk4"
        desc="Windows 11-style File Explorer for GNOME
 Reefora Files: a File Explorer with tabs, a breadcrumb address bar,
 recursive search, Home and This PC pages, Quick access pins, drives
 with mount and eject, trash with restore, cut / copy / paste with
 progress, 7-Zip compress and extract, a resizable preview pane (Office
 files through Craft Suite or LibreOffice), Customize folder, network
 locations (FTP, SFTP, SMB, WebDAV) and Share over Wi-Fi with a PIN.
 Delete moves to the trash; permanent delete asks first."
    else
        depends="$depends, libc6 (>= $glibc), libglib2.0-bin, systemd, xdg-utils, util-linux, coreutils"
        recommends="pkexec, network-manager, zram-tools, libnotify-bin"
        desc="Windows 11-style Task Manager for GNOME
 Reefora Tasks (formerly Harbor Task Manager): processes grouped by app with End task and
 Efficiency mode, live CPU / memory / swap / disk / network / GPU graphs,
 a Memory Sweep page (biggest apps, extra helper copies, files held in
 RAM in /tmp and /dev/shm, with suggestions to free memory), memory
 optimization settings for zram, swap file and zswap, a high-memory
 warning, app history, startup apps, users, details with priorities, and
 systemd services. Actions that need root ask through polkit."
    fi
    cat > "$stage/DEBIAN/control" <<CTL
Package: harbor-$app
Version: $v
Section: gnome
Priority: optional
Architecture: $arch
Depends: $depends
Recommends: $recommends
Breaks: harbor (<< 0.6)
Replaces: harbor (<< 0.6)
Maintainer: Md. Hafijur Rahman <mdhafijur.rahman@ogr.deu.edu.tr>
Installed-Size: $(du -sk "$stage/usr" | cut -f1)
Description: $desc
CTL
}

build() {
    local a=$1 v stage lib n f arch=all native glibc
    v=$(version_of "$a")
    [ -n "$v" ] || { echo "no ${a^^}_VERSION in src/harbor/__init__.py" >&2; exit 1; }
    stage=$(mktemp -d)       # dpkg rejects the 777 dirs of the NTFS checkout
    chmod 755 "$stage"
    if [ "$a" = taskmgr ]; then
        arch=$(dpkg --print-architecture)
        cargo build --release --manifest-path taskmgr-core-rs/Cargo.toml
        bash taskmgr/cargo.sh build --locked --release --manifest-path taskmgr/Cargo.toml --bin harbor-swap --bin harbor-process
        native="${CARGO_TARGET_DIR:-taskmgr/target}/release"
        glibc=$(objdump -T taskmgr-core-rs/target/release/libharbor_taskmgr_core.so "$native/harbor-swap" "$native/harbor-process" | grep -oE "GLIBC_[0-9.]+" | sort -Vu | tail -1 | cut -d_ -f2)
        lib="$stage/usr/lib/harbor-$a/harbor"
        for f in src/harbor/common.py src/harbor/device_count.py src/harbor/planner_glass.py src/harbor/"$a".py src/harbor/"$a"_*.py; do
            [ -f "$f" ] && install -Dm644 "$f" "$lib/$(basename "$f")"
        done
        sed "s/^VERSION = .*/VERSION = \"$v\"/" src/harbor/__init__.py > "$lib/__init__.py"
        chmod 644 "$lib/__init__.py"
        install -Dm644 taskmgr-core-rs/target/release/libharbor_taskmgr_core.so \
            "$stage/usr/lib/harbor-$a/libharbor_taskmgr_core.so"
        install -Dm644 taskmgr/releases.json "$lib/data/taskmgr_releases.json"
        install -Dm755 "bin/harbor-$a" "$stage/usr/bin/harbor-$a"
    else
        lib="$stage/usr/lib/harbor-$a/harbor"
        for f in src/harbor/common.py src/harbor/device_count.py src/harbor/planner_glass.py src/harbor/"$a".py src/harbor/"$a"_*.py; do
            [ -f "$f" ] && install -Dm644 "$f" "$lib/$(basename "$f")"
        done
        # this package's version becomes VERSION (About dialogs)
        sed "s/^VERSION = .*/VERSION = \"$v\"/" src/harbor/__init__.py > "$lib/__init__.py"
        chmod 644 "$lib/__init__.py"
        install -Dm755 "bin/harbor-$a" "$stage/usr/bin/harbor-$a"
    fi
    n=io.github.hafij_deu.Harbor.${ID[$a]}
    install -Dm644 "data/$n.desktop" "$stage/usr/share/applications/$n.desktop"
    install -Dm644 "data/icons/$n.svg" "$stage/usr/share/icons/hicolor/scalable/apps/$n.svg"
    if [ "$a" = taskmgr ]; then
        # Memory Sweep page: root helper for swap / zram / zswap and its polkit action.
        install -Dm755 "$native/harbor-swap" "$stage/usr/libexec/harbor/harbor-swap"
        install -Dm755 "$native/harbor-process" "$stage/usr/libexec/harbor/harbor-process"
        install -Dm644 data/io.github.hafij_deu.Harbor.policy \
            "$stage/usr/share/polkit-1/actions/io.github.hafij_deu.Harbor.policy"
    else
        # qr: Share over Wi-Fi; taskmgr_ui: shared toolbar buttons and confirm()
        for f in qr taskmgr_ui; do install -Dm644 "src/harbor/$f.py" "$lib/$f.py"; done
        # Harbor Files' own icon set (harbor-* names), found via the app's icon search path.
        (cd data/icons && find hicolor -name 'harbor-*.svg') | while read -r f; do
            install -Dm644 "data/icons/$f" "$stage/usr/share/harbor/icons/$f"
        done
        # accent-tinted app icon template (files_appicon) + native Rust core (.so)
        if [ -f files-core-rs/Cargo.toml ] && command -v cargo >/dev/null 2>&1; then
            CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/hb-core-target}" \
                cargo build --release --manifest-path files-core-rs/Cargo.toml >/dev/null
            cp "${CARGO_TARGET_DIR:-$HOME/.cache/hb-core-target}/release/libharbor_files_core.so" \
                src/harbor/data/libharbor_files_core.so
        fi
        for f in src/harbor/data/*; do install -Dm644 "$f" "$lib/data/$(basename "$f")"; done
        # blank Office files for New > Document / Spreadsheet / Presentation
        for f in data/templates/*; do
            install -Dm644 "$f" "$stage/usr/share/harbor/templates/$(basename "$f")"
        done
    fi
    install -Dm644 LICENSE "$stage/usr/share/doc/harbor-$a/copyright"

    mkdir -p "$stage/DEBIAN"
    control "$a" "$v" "$stage"
    cat > "$stage/DEBIAN/postinst" <<'SH'
#!/bin/sh
set -e
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q /usr/share/icons/hicolor || true
command -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true
SH
    cp "$stage/DEBIAN/postinst" "$stage/DEBIAN/postrm"
    chmod 755 "$stage/DEBIAN/postinst" "$stage/DEBIAN/postrm"
    mkdir -p dist
    dpkg-deb --root-owner-group --build "$stage" "dist/harbor-${a}_${v}_${arch}.deb"
    rm -rf "$stage"
}

for a in "${APPS[@]}"; do
    [ -n "${ID[$a]:-}" ] || { echo "unknown app: $a" >&2; exit 1; }
    build "$a"
done

#!/bin/bash
# gtk-rs uses pre-generated bindings. On runtime-only Ubuntu desktops provide
# pkg-config with the installed shared libraries without installing dev packages.
set -eu
if pkg-config --exists gtk4 libadwaita-1; then exec cargo "$@"; fi
# Runtime-only fallback on Debian-family systems. Keep linker paths stable between runs.
dir="${XDG_CACHE_HOME:-$HOME/.cache}/harbor-taskmgr/pkgconfig"
if [[ "$dir" == *" "* ]]; then
    dir=$(mktemp -d)
    trap 'rm -rf -- "$dir"' EXIT
fi
mkdir -p "$dir"
arch=$(dpkg-architecture -qDEB_HOST_MULTIARCH)
library() {
    local name=$1 lib=$2 soname=$3 pkg=$4 version
    if pkg-config --exists "$name"; then return; fi
    test -e "/usr/lib/$arch/lib$lib.so.$soname"
    version=$(dpkg-query -W -f='${Version}' "$pkg" | sed -E 's/^([0-9]+:)?([0-9.]+).*/\2/')
    ln -sfn "/usr/lib/$arch/lib$lib.so.$soname" "$dir/lib$lib.so"
    printf 'Name: %s\nDescription: Installed %s runtime\nVersion: %s\nLibs: -L%s -l%s\n' "$name" "$pkg" "$version" "$dir" "$lib" > "$dir/$name.pc"
}
library gtk4 gtk-4 1 libgtk-4-1
library libadwaita-1 adwaita-1 0 libadwaita-1-0
library cairo cairo 2 libcairo2
library cairo-gobject cairo-gobject 2 libcairo-gobject2
library pango pango-1.0 0 libpango-1.0-0
library gdk-pixbuf-2.0 gdk_pixbuf-2.0 0 libgdk-pixbuf-2.0-0
library graphene-gobject-1.0 graphene-1.0 0 libgraphene-1.0-0
PKG_CONFIG_PATH="$dir${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" cargo "$@"

#!/bin/bash
# Builds the native part of Ferry for phones. Needs the Android NDK and cargo-ndk.
set -eu
cd "$(dirname "$(readlink -f "$0")")"
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$HOME"/Android/Sdk/ndk/* | tail -1)}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$HOME/.cache/harbor-ferry}
# Android 15 phones may use 16 KB memory pages
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
abis=(-t arm64-v8a)
have=$(rustup target list --installed)
case $have in *armv7-linux-androideabi*) abis+=(-t armeabi-v7a) ;; esac
case $have in *x86_64-linux-android*) abis+=(-t x86_64) ;; esac
cargo ndk "${abis[@]}" --platform 29 -o ../app/src/main/jniLibs build --release --offline --lib

#!/bin/sh
set -eu
cd "$(dirname "$0")"
profile=${1:-release}
case "$profile" in
    debug) cargo build --locked ;;
    release) cargo build --release --locked ;;
    *) echo "Gunakan debug atau release" >&2; exit 2 ;;
esac
app="dist/Ureka Simulator.app/Contents"
mkdir -p "$app/MacOS"
cp "${CARGO_TARGET_DIR:-target}/$profile/ureka-simulator" "$app/MacOS/ureka-simulator"
strip -S "$app/MacOS/ureka-simulator"
cp Info.plist "$app/Info.plist"
codesign --force --sign - "dist/Ureka Simulator.app"

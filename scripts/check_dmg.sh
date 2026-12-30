#!/bin/sh
# Refuse a disk image that does not hold the app it was made from: mount it
# read-only and check the app's presence, version, size, signature and files.
# Usage: scripts/check_dmg.sh [image] [app]
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DMG=${1:-$ROOT/dist/Oxidive.dmg}
APP=${2:-$ROOT/dist/Oxidive.app}
MNT=$(mktemp -d)
IN="$MNT/Oxidive.app"
trap 'hdiutil detach -quiet "$MNT" 2>/dev/null || true; rmdir "$MNT" 2>/dev/null || true' EXIT
bad() { echo "bad disk image: $1" >&2; exit 1; }
of() { /usr/libexec/PlistBuddy -c "Print $2" "$1/Contents/Info.plist"; }
kb() { du -sk "$1" | cut -f1; }

[ -d "$APP" ] || bad "no app to compare with at $APP"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$MNT" "$DMG" || bad "it does not open"
[ -d "$IN" ] || bad "Oxidive.app is not in it"
[ "$(readlink "$MNT/Applications")" = /Applications ] || bad "the Applications link is missing"
for key in CFBundleShortVersionString CFBundleVersion; do
  [ "$(of "$IN" $key)" = "$(of "$APP" $key)" ] || bad "$key is $(of "$IN" $key), not $(of "$APP" $key)"
done
[ "$(kb "$IN")" -ge $(($(kb "$APP") * 9 / 10)) ] || bad "the app in it is too small"
# Not --strict: the image keeps a Finder attribute on the app.
codesign --verify --deep "$IN" || bad "the signature of the app in it does not hold"
diff -rq "$APP" "$IN" || bad "the app in it is not the one that was built"
echo "disk image holds Oxidive $(of "$IN" CFBundleShortVersionString) ($(of "$IN" CFBundleVersion))"

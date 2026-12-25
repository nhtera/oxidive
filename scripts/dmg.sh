#!/bin/sh
# Package the notarised dist/Oxidive.app into dist/Oxidive.dmg: the app, an
# Applications link and a background that says to drag one onto the other,
# laid out by dmgbuild (pinned by hash in assets/dmg/requirements.txt) with no
# Finder needed. Then sign, notarise (Accepted only), staple and check it.
# Run after scripts/notarize.sh. OXIDIVE_DMG_PREVIEW=1 stops before signing.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PROFILE=${OXIDIVE_NOTARY_PROFILE:-oxidive}
APP="$ROOT/dist/Oxidive.app"
DMG="$ROOT/dist/Oxidive.dmg"
VENV="$ROOT/.dmgbuild"
if [ ! -x "$VENV/bin/dmgbuild" ]; then
  python3 -m venv "$VENV"
  "$VENV/bin/pip" install --quiet --require-hashes --no-deps --only-binary :all: -r "$ROOT/assets/dmg/requirements.txt"
fi
# The version in the volume's name: macOS can refuse to write an app to
# /Volumes/Oxidive/Oxidive.app, a path it has seen before.
VERSION=$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$APP/Contents/Info.plist")
rm -f "$DMG"
"$VENV/bin/dmgbuild" -s "$ROOT/assets/dmg/settings.py" -D app="$APP" -D here="$ROOT/assets/dmg" "Oxidive $VERSION" "$DMG"
# dmgbuild goes on when the app could not be copied: leave no such image behind.
"$ROOT/scripts/check_dmg.sh" "$DMG" "$APP" || { rm -f "$DMG"; exit 1; }
[ "${OXIDIVE_DMG_PREVIEW:-}" = 1 ] && { echo "preview: $DMG"; exit 0; }
IDENTITY=$(security find-identity -v -p codesigning | awk -F'"' '/Developer ID Application/ {print $2; exit}')
codesign --force --timestamp --sign "$IDENTITY" "$DMG"
OUT=$(mktemp)
xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait --output-format json > "$OUT" || true
# --wait returns 0 for an Invalid status too: accept "Accepted" only.
grep -q '"status" *: *"Accepted"' "$OUT" || {
  cat "$OUT" >&2
  id=$(sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' "$OUT" | head -1)
  [ -n "$id" ] && xcrun notarytool log "$id" --keychain-profile "$PROFILE" >&2 || true
  exit 1
}
rm -f "$OUT"
xcrun stapler staple "$DMG"
xcrun stapler validate "$DMG"
spctl -a -vv -t install "$DMG"
"$ROOT/scripts/check_dmg.sh" "$DMG" "$APP" || { rm -f "$DMG"; exit 1; }
echo "dmg: $DMG"

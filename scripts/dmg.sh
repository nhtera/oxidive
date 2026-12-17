#!/bin/sh
# Package the notarised dist/Oxidive.app into dist/Oxidive.dmg with a
# drag-to-Applications background, then sign, notarise and staple the DMG.
# Run after scripts/notarize.sh.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PROFILE=${OXIDIVE_NOTARY_PROFILE:-oxidive}
APP="$ROOT/dist/Oxidive.app"
DMG="$ROOT/dist/Oxidive.dmg"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Oxidive.app"
SetFile -a E "$STAGE/Oxidive.app" 2>/dev/null || true
rm -f "$DMG"
create-dmg \
  --volname "Oxidive" \
  --volicon "$ROOT/assets/Oxidive.icns" \
  --background "$ROOT/assets/dmg/background.tiff" \
  --window-pos 200 160 --window-size 660 448 \
  --icon-size 112 --text-size 13 \
  --icon "Oxidive.app" 180 232 --hide-extension "Oxidive.app" \
  --app-drop-link 480 232 \
  --no-internet-enable \
  "$DMG" "$STAGE"
[ "${OXIDIVE_DMG_PREVIEW:-}" = 1 ] && { echo "preview: $DMG"; exit 0; }
IDENTITY=$(security find-identity -v -p codesigning | awk -F'"' '/Developer ID Application/ {print $2; exit}')
codesign --force --sign "$IDENTITY" --timestamp "$DMG"
xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$DMG"
spctl --assess --type open --context context:primary-signature --verbose "$DMG"
echo "dmg: $DMG"

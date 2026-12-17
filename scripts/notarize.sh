#!/bin/sh
# Notarise and staple dist/Oxidive.app, then zip it for download.
# One-time setup by the account owner (stores an app-specific password in
# the Keychain; nothing is written to this repo):
#   xcrun notarytool store-credentials oxidive --apple-id <apple id> --team-id <your team id>
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PROFILE=${OXIDIVE_NOTARY_PROFILE:-oxidive}
APP="$ROOT/dist/Oxidive.app"
ZIP="$ROOT/dist/Oxidive.zip"
codesign --verify --strict --deep "$APP"
ditto -c -k --keepParent "$APP" "$ZIP"
OUT=$(mktemp)
xcrun notarytool submit "$ZIP" --keychain-profile "$PROFILE" --wait --output-format json > "$OUT" || true
# --wait returns 0 for an Invalid status too: accept "Accepted" only.
grep -q '"status" *: *"Accepted"' "$OUT" || {
  cat "$OUT" >&2
  id=$(sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' "$OUT" | head -1)
  [ -n "$id" ] && xcrun notarytool log "$id" --keychain-profile "$PROFILE" >&2 || true
  exit 1
}
rm -f "$OUT"
xcrun stapler staple "$APP"
xcrun stapler validate "$APP"
rm -f "$ZIP"
# The update archive: Oxidive.app alone, without resource forks or extended attributes.
ditto -c -k --norsrc --noextattr --keepParent "$APP" "$ZIP"
[ "$(unzip -Z1 "$ZIP" | cut -d/ -f1 | sort -u)" = "Oxidive.app" ] || { echo "the zip must hold Oxidive.app alone" >&2; exit 1; }
spctl --assess --type execute --verbose "$APP"
echo "notarised: $ZIP"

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
xcrun notarytool submit "$ZIP" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$APP"
rm -f "$ZIP"
ditto -c -k --keepParent "$APP" "$ZIP"
spctl --assess --type execute --verbose "$APP"
echo "notarised: $ZIP"

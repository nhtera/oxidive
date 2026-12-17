#!/bin/sh
# Build Oxidive.app into dist/: the Swift shell with the Rust core inside.
# Ad-hoc signed for local use; a Developer ID signature comes with M6.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
cargo build --release -p oxidive-core
(cd app && swift build -c release)
APP="$ROOT/dist/Oxidive.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp assets/Oxidive.icns "$APP/Contents/Resources/Oxidive.icns"
cp scripts/pointer.py scripts/install-pointer.sh "$APP/Contents/Resources/"
cp app/.build/release/Oxidive "$APP/Contents/MacOS/Oxidive"
cp target/release/oxidive-core "$APP/Contents/MacOS/oxidive-core"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Oxidive</string>
  <key>CFBundleDisplayName</key><string>Oxidive</string>
  <key>CFBundleIdentifier</key><string>dev.nhtera.oxidive</string>
  <key>CFBundleExecutable</key><string>Oxidive</string>
  <key>CFBundleIconFile</key><string>Oxidive</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${OXIDIVE_VERSION:-0.9.1}</string>
  <key>CFBundleVersion</key><string>${OXIDIVE_BUILD:-16}</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>CFBundleURLTypes</key><array><dict>
    <key>CFBundleURLName</key><string>dev.nhtera.oxidive</string>
    <key>CFBundleURLSchemes</key><array><string>oxidive</string></array>
  </dict></array>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSpeechRecognitionUsageDescription</key><string>Oxidive turns what you say while holding the talk key into a task.</string>
  <key>NSMicrophoneUsageDescription</key><string>Oxidive listens only while you hold the talk key, to turn your words into a task.</string>
</dict>
</plist>
PLIST
# A stable identity keeps macOS privacy grants across rebuilds; ad-hoc
# signatures change every build and macOS then forgets the grants.
# Prefer Developer ID (the one notarisation needs), else Apple Development.
IDS=$(security find-identity -v -p codesigning)
IDENTITY=${OXIDIVE_SIGN:-$(echo "$IDS" | sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -1)}
IDENTITY=${IDENTITY:-$(echo "$IDS" | sed -n 's/.*"\(Apple Development:[^"]*\)".*/\1/p' | tail -1)}
IDENTITY=${IDENTITY:--}
# Hardened runtime and a secure timestamp, as notarisation requires.
RUNTIME=""
if [ "$IDENTITY" != "-" ]; then RUNTIME="--options runtime --timestamp"; fi
codesign --force $RUNTIME --sign "$IDENTITY" --identifier dev.nhtera.oxidive.core "$APP/Contents/MacOS/oxidive-core"
codesign --force $RUNTIME --entitlements "$ROOT/scripts/Oxidive.entitlements" --sign "$IDENTITY" "$APP"
echo "signed with: $IDENTITY" | sed 's/(.*)/(…)/'
echo "built $APP"

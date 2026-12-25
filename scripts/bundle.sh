#!/bin/sh
# Build Oxidive.app into dist/: the Swift shell with the Rust core inside.
# Ad-hoc signed for local use; a Developer ID signature comes with M6.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
# The programs must not carry the builder's home folder in their messages.
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build --remap-path-prefix=$ROOT=/build/oxidive"
export RUSTFLAGS
cargo build --release -p oxidive-core -p oxidive-stt
(cd app && swift build -c release)
APP="$ROOT/dist/Oxidive.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp assets/Oxidive.icns "$APP/Contents/Resources/Oxidive.icns"
cp scripts/pointer.py scripts/install-pointer.sh "$APP/Contents/Resources/"
cp app/.build/release/Oxidive "$APP/Contents/MacOS/Oxidive"
cp target/release/oxidive-core "$APP/Contents/MacOS/oxidive-core"
# On-device speech (Vietnamese zipformer): the helper and its two runtime
# libraries, found next to it through an @executable_path rpath.
cp target/release/oxidive-stt "$APP/Contents/MacOS/oxidive-stt"
cp target/release/libonnxruntime.1.17.1.dylib target/release/libsherpa-onnx-c-api.dylib "$APP/Contents/MacOS/"
ln -sf libonnxruntime.1.17.1.dylib "$APP/Contents/MacOS/libonnxruntime.dylib"
for f in Oxidive oxidive-core oxidive-stt; do
  if strings -a "$APP/Contents/MacOS/$f" | grep -qF "$HOME/"; then
    echo "$f holds a path in $HOME" >&2
    exit 1
  fi
done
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
  <key>CFBundleShortVersionString</key><string>${OXIDIVE_VERSION:-0.12.38}</string>
  <key>CFBundleVersion</key><string>${OXIDIVE_BUILD:-73}</string>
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
for lib in "$APP/Contents/MacOS/libonnxruntime.1.17.1.dylib" "$APP/Contents/MacOS/libsherpa-onnx-c-api.dylib"; do
  codesign --force $RUNTIME --sign "$IDENTITY" "$lib"
done
codesign --force $RUNTIME --sign "$IDENTITY" --identifier dev.nhtera.oxidive.stt "$APP/Contents/MacOS/oxidive-stt"
codesign --force $RUNTIME --sign "$IDENTITY" --identifier dev.nhtera.oxidive.core "$APP/Contents/MacOS/oxidive-core"
codesign --force $RUNTIME --entitlements "$ROOT/scripts/Oxidive.entitlements" --sign "$IDENTITY" "$APP"
echo "signed with: $IDENTITY" | sed 's/(.*)/(…)/'
echo "built $APP"

#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

export MACOSX_DEPLOYMENT_TARGET=14.0

VERSION="$(awk -F'"' '
  /^\[/ { section = $0; next }
  section == "[workspace.package]" && /^version[[:space:]]*=/ { print $2; exit }
' Cargo.toml)"
if [[ -z "$VERSION" ]]; then
  echo "error: could not read [workspace.package] version from Cargo.toml" >&2
  exit 1
fi
NAME="AIUsageHUD"
case "$(uname -m)" in
  arm64) ARCH="aarch64" ;;
  *) ARCH="x64" ;;
esac

cargo build --release -p aiusage-ffi

swift build --package-path apps/macos -c release \
  -Xlinker -L"$ROOT/target/release" -Xlinker -laiusage_ffi -Xlinker -liconv

BIN="$(swift build --package-path apps/macos -c release --show-bin-path)/$NAME"
BUNDLE_DIR="$ROOT/target/release/bundle"
APP="$BUNDLE_DIR/macos/$NAME.app"
DMG_DIR="$BUNDLE_DIR/dmg"
DMG="$DMG_DIR/${NAME}_${VERSION}_${ARCH}.dmg"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$NAME"
cp "$ROOT/apps/desktop/src-tauri/icons/icon.icns" "$APP/Contents/Resources/icon.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>$NAME</string>
  <key>CFBundleIconFile</key>
  <string>icon</string>
  <key>CFBundleIdentifier</key>
  <string>com.aiusagehud.desktop</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>$NAME</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleVersion</key>
  <string>$VERSION</string>
  <key>LSMinimumSystemVersion</key>
  <string>14.0</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

codesign --force --deep --sign - "$APP"
codesign --verify --strict "$APP"

STAGING="$(mktemp -d "${TMPDIR:-/tmp}/aiusagehud-dmg.XXXXXX")"
trap 'rm -rf "$STAGING"' EXIT
cp -R "$APP" "$STAGING/"
ln -s /Applications "$STAGING/Applications"
mkdir -p "$DMG_DIR"
for attempt in 1 2 3; do
  if hdiutil create -volname "$NAME" -srcfolder "$STAGING" -ov -format UDZO "$DMG"; then
    break
  fi
  if [[ "$attempt" -eq 3 ]]; then
    echo "error: hdiutil create failed after $attempt attempts" >&2
    exit 1
  fi
  echo "hdiutil create failed (attempt $attempt), retrying in 2s" >&2
  sleep 2
done
codesign --force --sign - "$DMG"

echo "$APP"
echo "$DMG"

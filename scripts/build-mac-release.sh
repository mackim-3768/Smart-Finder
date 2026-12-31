#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

APP_NAME="Smart Finder"
VERSION="${1:-Beta-1.0.1}"
ARCH="$(uname -m)"
if [ "$ARCH" = "arm64" ]; then
  ARCH_TAG="arm64"
else
  ARCH_TAG="$ARCH"
fi

RELEASE_DIR="$ROOT_DIR/release"
APP_BUNDLE="$RELEASE_DIR/$APP_NAME.app"
DMG_STAGING="$RELEASE_DIR/dmg-staging"
DMG_PATH="$RELEASE_DIR/Smart-Finder-${VERSION}-macOS-${ARCH_TAG}.dmg"
ZIP_PATH="$RELEASE_DIR/Smart-Finder-${VERSION}-macOS-${ARCH_TAG}.zip"
CHECKSUM_PATH="$RELEASE_DIR/SHA256SUMS.txt"

echo "[1/5] Building Pure Rust release binary..."
cd "$ROOT_DIR"
# Link against Xcode's latest macOS SDK (26/27+) when available so macOS 26 Liquid Glass renders natively!
XCODE_SDK="/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
if [ -d "$XCODE_SDK" ]; then
  export SDKROOT="$XCODE_SDK"
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi
cargo build --release

BIN_SRC="$ROOT_DIR/target/release/smart-finder"
if [ ! -f "$BIN_SRC" ]; then
  echo "ERROR: Compiled binary not found at $BIN_SRC" >&2
  exit 1
fi

echo "[2/5] Assembling macOS .app bundle..."
rm -rf "$RELEASE_DIR"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$BIN_SRC" "$APP_BUNDLE/Contents/MacOS/$APP_NAME"
chmod +x "$APP_BUNDLE/Contents/MacOS/$APP_NAME"

if [ -f "$ROOT_DIR/assets/icon.icns" ]; then
  cp "$ROOT_DIR/assets/icon.icns" "$APP_BUNDLE/Contents/Resources/icon.icns"
fi

cat > "$APP_BUNDLE/Contents/Info.plist" << 'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Smart Finder</string>
  <key>CFBundleDisplayName</key>
  <string>Smart Finder</string>
  <key>CFBundleIdentifier</key>
  <string>com.smartfinder.desktop</string>
  <key>CFBundleExecutable</key>
  <string>Smart Finder</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0.1-beta</string>
  <key>CFBundleVersion</key>
  <string>101</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key>
  <true/>
  <key>NSQuitAlwaysKeepsWindows</key>
  <false/>
  <key>NSDesktopFolderUsageDescription</key>
  <string>Smart Finder reads files in your Desktop folder locally to build Zero-Move AI virtual folders and local RAG search.</string>
  <key>NSDocumentsFolderUsageDescription</key>
  <string>Smart Finder reads files in your Documents folder locally to build Zero-Move AI virtual folders and local RAG search.</string>
  <key>NSDownloadsFolderUsageDescription</key>
  <string>Smart Finder reads files in your Downloads folder locally to build Zero-Move AI virtual folders and local RAG search.</string>
  <key>NSRemovableVolumesUsageDescription</key>
  <string>Smart Finder can optionally index files on external drives you explicitly add.</string>
  <key>NSNetworkVolumesUsageDescription</key>
  <string>Smart Finder can optionally index files on local NAS volumes you explicitly add.</string>
</dict>
</plist>
PLIST

echo "[3/5] Ad-hoc code signing bundle..."
codesign --force --deep --sign - "$APP_BUNDLE"

echo "[4/5] Creating DMG and ZIP packages..."
rm -rf "$DMG_STAGING"
mkdir -p "$DMG_STAGING"
ditto "$APP_BUNDLE" "$DMG_STAGING/$APP_NAME.app"
ln -s /Applications "$DMG_STAGING/Applications"

hdiutil create \
  -volname "$APP_NAME" \
  -srcfolder "$DMG_STAGING" \
  -ov \
  -format UDZO \
  "$DMG_PATH"

rm -rf "$DMG_STAGING"

(
  cd "$RELEASE_DIR"
  ditto -c -k --sequesterRsrc --keepParent "$APP_NAME.app" "$(basename "$ZIP_PATH")"
)

echo "[5/5] Writing SHA-256 checksums..."
(
  cd "$RELEASE_DIR"
  shasum -a 256 "$(basename "$DMG_PATH")" "$(basename "$ZIP_PATH")" > "$(basename "$CHECKSUM_PATH")"
)

echo ""
echo "=== Pure Rust macOS Release Ready ==="
ls -lh "$APP_BUNDLE/Contents/MacOS/$APP_NAME" "$DMG_PATH" "$ZIP_PATH"
cat "$CHECKSUM_PATH"

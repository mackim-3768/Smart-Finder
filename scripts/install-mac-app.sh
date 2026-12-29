#!/usr/bin/env bash
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "이 스크립트는 macOS 전용입니다."
  exit 1
fi

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DESKTOP_DIR="$ROOT_DIR/desktop"
SRC_ELECTRON_APP="$DESKTOP_DIR/node_modules/electron/dist/Electron.app"
DST_APP="/Applications/Smart Finder.app"
ICON_ICNS="$DESKTOP_DIR/assets/icon.icns"

if [ ! -d "$SRC_ELECTRON_APP" ]; then
  echo "[1/4] Electron 런타임 설치 중..."
  (cd "$DESKTOP_DIR" && npm install)
fi

echo "[2/4] /Applications/Smart Finder.app 번들 생성 중..."
pkill -f "/Applications/Smart Finder.app/Contents/MacOS/Electron" 2>/dev/null || true
rm -rf "$DST_APP"
ditto "$SRC_ELECTRON_APP" "$DST_APP"

# default_app.asar 제거 후 로컬 main.cjs 를 부팅하는 app 디렉토리 구성
rm -f "$DST_APP/Contents/Resources/default_app.asar"
mkdir -p "$DST_APP/Contents/Resources/app"

cat > "$DST_APP/Contents/Resources/app/package.json" <<'JSON'
{
  "name": "smart-finder",
  "version": "1.0.0",
  "main": "bootstrap.cjs"
}
JSON

node -e '
const fs = require("fs");
const path = require("path");
const rootDir = process.argv[1];
const desktopDir = process.argv[2];
const outPath = process.argv[3];
const content = [
  `process.env.SMART_FINDER_ROOT = ${JSON.stringify(rootDir)};`,
  `require(${JSON.stringify(path.join(desktopDir, "main.cjs"))});`,
  "",
].join("\n");
fs.writeFileSync(outPath, content, "utf8");
' "$ROOT_DIR" "$DESKTOP_DIR" "$DST_APP/Contents/Resources/app/bootstrap.cjs"

# Info.plist 및 아이콘 적용
PLIST="$DST_APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleName Smart Finder" "$PLIST"
/usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName Smart Finder" "$PLIST"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier com.smartfinder.desktop" "$PLIST"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString 1.0.0" "$PLIST" || \
  /usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string 1.0.0" "$PLIST"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion 1" "$PLIST" || \
  /usr/libexec/PlistBuddy -c "Add :CFBundleVersion string 1" "$PLIST"

if [ -f "$ICON_ICNS" ]; then
  cp -f "$ICON_ICNS" "$DST_APP/Contents/Resources/electron.icns"
fi

# LaunchServices 등록 및 아이콘 캐시 갱신
touch "$DST_APP"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DST_APP" || true

echo "[3/4] macOS Dock 에 Smart Finder 고정 중..."
if ! defaults read com.apple.dock persistent-apps | grep -q "Smart%20Finder.app"; then
  defaults write com.apple.dock persistent-apps -array-add \
    "<dict><key>tile-data</key><dict><key>file-data</key><dict><key>_CFURLString</key><string>file:///Applications/Smart%20Finder.app/</string><key>_CFURLStringType</key><integer>15</integer></dict><key>file-label</key><string>Smart Finder</string></dict><key>tile-type</key><string>file-tile</string></dict>"
  killall Dock
  sleep 1.5
fi

echo "[4/4] Smart Finder 실행 중..."
open -a "$DST_APP"
echo "완료: $DST_APP 설치 및 Dock 고정 완료!"

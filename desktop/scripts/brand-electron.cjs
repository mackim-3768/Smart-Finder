/**
 * macOS 개발 실행(npm start) 시에도 상단 메뉴바·Dock·Cmd+Tab 앱 이름이
 * "Electron" 대신 "Smart Finder"와 학사모 아이콘으로 표시되도록
 * 로컬 node_modules/electron/dist/Electron.app 번들의 Info.plist 및 아이콘을 반영합니다.
 * Windows/Linux에서는 안전하게 스킵됩니다.
 */
const fs = require('fs')
const path = require('path')
const { execFileSync } = require('child_process')

const APP_NAME = 'Smart Finder'
const BUNDLE_ID = 'com.smartfinder.desktop'

function setPlistKey(plistPath, key, value) {
  try {
    execFileSync('/usr/libexec/PlistBuddy', ['-c', `Set :${key} ${value}`, plistPath], {
      stdio: 'ignore',
    })
  } catch {
    execFileSync('/usr/libexec/PlistBuddy', ['-c', `Add :${key} string ${value}`, plistPath], {
      stdio: 'ignore',
    })
  }
}

function main() {
  if (process.platform !== 'darwin') {
    return
  }

  const desktopDir = path.resolve(__dirname, '..')
  const appBundle = path.join(desktopDir, 'node_modules', 'electron', 'dist', 'Electron.app')
  const plistPath = path.join(appBundle, 'Contents', 'Info.plist')
  const targetIcns = path.join(appBundle, 'Contents', 'Resources', 'electron.icns')
  const sourceIcns = path.join(desktopDir, 'assets', 'icon.icns')

  if (!fs.existsSync(plistPath)) {
    return
  }

  try {
    setPlistKey(plistPath, 'CFBundleName', APP_NAME)
    setPlistKey(plistPath, 'CFBundleDisplayName', APP_NAME)
    setPlistKey(plistPath, 'CFBundleIdentifier', BUNDLE_ID)

    if (fs.existsSync(sourceIcns)) {
      fs.copyFileSync(sourceIcns, targetIcns)
    }

    const now = new Date()
    fs.utimesSync(appBundle, now, now)
  } catch (err) {
    // non-fatal: Electron still launches with app.setName()
    console.warn(`[brand-electron] warning: ${err.message}`)
  }
}

main()

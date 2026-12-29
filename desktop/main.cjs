const { app, BrowserWindow, Menu, shell } = require('electron')
const { spawn } = require('child_process')
const http = require('http')
const path = require('path')
const fs = require('fs')

const HOST = process.env.TIDY_AI_HOST || '127.0.0.1'
const PORT = Number(process.env.TIDY_AI_PORT || 8742)
const BASE_URL = `http://${HOST}:${PORT}`
const BASE_ORIGIN = new URL(BASE_URL).origin
const ROOT_DIR = path.resolve(__dirname, '..')
const BACKEND_DIR = path.join(ROOT_DIR, 'backend')
const APP_ICON_PNG = path.join(__dirname, 'assets', 'icon.png')

app.setName('Smart Finder')
if (process.platform === 'win32') {
  app.setAppUserModelId('com.smartfinder.desktop')
}

const gotSingleInstanceLock = app.requestSingleInstanceLock()
if (!gotSingleInstanceLock) {
  app.quit()
}

let mainWindow = null
let backendProc = null

function checkHealth() {
  return new Promise((resolve) => {
    const req = http.get(`${BASE_URL}/api/health`, { timeout: 1200 }, (res) => {
      if (res.statusCode !== 200) {
        res.resume()
        resolve(false)
        return
      }
      let raw = ''
      res.setEncoding('utf8')
      res.on('data', (chunk) => {
        if (raw.length < 16384) raw += chunk
      })
      res.on('end', () => {
        try {
          const parsed = JSON.parse(raw)
          resolve(parsed && parsed.status === 'ok')
        } catch {
          resolve(false)
        }
      })
    })
    req.on('error', () => resolve(false))
    req.on('timeout', () => {
      req.destroy()
      resolve(false)
    })
  })
}

function resolveVenvPython() {
  if (process.platform === 'win32') {
    const p = path.join(BACKEND_DIR, '.venv', 'Scripts', 'python.exe')
    return fs.existsSync(p) ? p : 'python'
  }
  const p = path.join(BACKEND_DIR, '.venv', 'bin', 'python')
  return fs.existsSync(p) ? p : 'python3'
}

function killBackend() {
  if (!backendProc) return
  const proc = backendProc
  backendProc = null
  try {
    if (process.platform === 'win32' && proc.pid) {
      spawn('taskkill', ['/pid', String(proc.pid), '/T', '/F'], {
        stdio: 'ignore',
        windowsHide: true,
      })
    } else if (!proc.killed) {
      proc.kill('SIGTERM')
    }
  } catch {
    // ignore
  }
}

async function ensureBackendRunning() {
  if (await checkHealth()) {
    return true
  }

  const pyBin = resolveVenvPython()
  const childEnv = { ...process.env }
  if (process.platform === 'darwin') {
    const extraPaths = ['/opt/homebrew/bin', '/usr/local/bin', '/usr/bin', '/bin']
    const cur = childEnv.PATH || ''
    childEnv.PATH = [...extraPaths, ...cur.split(':').filter(Boolean)].join(':')
  }
  // stdio: 'ignore' 로 파이프 버퍼(64KB) 교착(deadlock) 원천 방지
  backendProc = spawn(
    pyBin,
    ['-m', 'tidy_ai.cli', 'serve', '--host', HOST, '--port', String(PORT)],
    {
      cwd: BACKEND_DIR,
      env: childEnv,
      stdio: 'ignore',
      windowsHide: true,
    },
  )

  backendProc.on('exit', () => {
    backendProc = null
  })

  for (let i = 0; i < 45; i += 1) {
    if (await checkHealth()) {
      return true
    }
    await new Promise((r) => setTimeout(r, 300))
  }
  // 타임아웃 시 좀비 프로세스 방지
  killBackend()
  return false
}

function isAllowedExternalUrl(rawUrl) {
  try {
    const parsed = new URL(rawUrl)
    return parsed.protocol === 'http:' || parsed.protocol === 'https:'
  } catch {
    return false
  }
}

function isSameAppOrigin(rawUrl) {
  try {
    return new URL(rawUrl).origin === BASE_ORIGIN
  } catch {
    return false
  }
}

function buildAppMenu() {
  const isMac = process.platform === 'darwin'
  const template = [
    ...(isMac
      ? [
          {
            label: 'Smart Finder',
            submenu: [
              { role: 'about', label: 'About Smart Finder' },
              { type: 'separator' },
              { role: 'hide', label: 'Hide Smart Finder' },
              { role: 'hideOthers' },
              { role: 'unhide' },
              { type: 'separator' },
              { role: 'quit', label: 'Quit Smart Finder' },
            ],
          },
        ]
      : []),
    {
      label: 'File',
      submenu: [
        {
          label: 'Focus RAG Search',
          accelerator: 'CmdOrCtrl+K',
          click: () => mainWindow?.webContents.send('focus-rag-search'),
        },
        { type: 'separator' },
        isMac ? { role: 'close', label: 'Close Window' } : { role: 'quit', label: 'Quit' },
      ],
    },
    {
      label: 'Edit',
      submenu: [
        { role: 'undo' },
        { role: 'redo' },
        { type: 'separator' },
        { role: 'cut' },
        { role: 'copy' },
        { role: 'paste' },
        { role: 'selectAll' },
      ],
    },
    {
      label: 'View',
      submenu: [
        { role: 'reload', label: 'Reload' },
        { role: 'toggleDevTools', label: 'Toggle Developer Tools' },
        { type: 'separator' },
        { role: 'resetZoom' },
        { role: 'zoomIn' },
        { role: 'zoomOut' },
        { type: 'separator' },
        { role: 'togglefullscreen', label: 'Toggle Full Screen' },
      ],
    },
  ]
  Menu.setApplicationMenu(Menu.buildFromTemplate(template))
}

async function createMainWindow() {
  const ready = await ensureBackendRunning()

  const winOpts = {
    width: 1180,
    height: 760,
    minWidth: 880,
    minHeight: 540,
    backgroundColor: '#ffffff',
    title: 'Smart Finder',
    icon: fs.existsSync(APP_ICON_PNG) ? APP_ICON_PNG : undefined,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.cjs'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  }

  if (process.platform === 'darwin') {
    winOpts.titleBarStyle = 'hiddenInset'
    winOpts.trafficLightPosition = { x: 16, y: 18 }
  }

  mainWindow = new BrowserWindow(winOpts)

  // 같은 창 내 외부 URL/file:// 네비게이션 탈취 원천 차단
  mainWindow.webContents.on('will-navigate', (event, url) => {
    if (!isSameAppOrigin(url)) {
      event.preventDefault()
      if (isAllowedExternalUrl(url)) {
        void shell.openExternal(url)
      }
    }
  })

  // 새 창 팝업: 동일 origin만 허용, 외부는 http/https 스킴만 기본 브라우저로 안전 리디렉션
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    if (isSameAppOrigin(url)) {
      return { action: 'allow' }
    }
    if (isAllowedExternalUrl(url)) {
      void shell.openExternal(url)
    }
    return { action: 'deny' }
  })

  mainWindow.once('ready-to-show', () => {
    mainWindow?.show()
  })

  if (ready) {
    await mainWindow.webContents.session.clearCache()
    await mainWindow.loadURL(BASE_URL)
  } else {
    const errHtml = encodeURIComponent(
      `<html><body style="background:#14161c;color:#e6e8ef;font-family:-apple-system,sans-serif;padding:40px;">` +
        `<h2>Smart Finder Local Backend Connection Failed</h2>` +
        `<p>Could not start the local server at ${BASE_URL}. Please ensure <code>backend/.venv</code> is installed.</p>` +
        `</body></html>`,
    )
    await mainWindow.loadURL(`data:text/html;charset=utf-8,${errHtml}`)
  }

  mainWindow.on('closed', () => {
    mainWindow = null
  })
}

app.on('second-instance', () => {
  if (mainWindow) {
    if (mainWindow.isMinimized()) mainWindow.restore()
    mainWindow.show()
    mainWindow.focus()
  }
})

app.whenReady().then(() => {
  if (!gotSingleInstanceLock) return
  app.setAboutPanelOptions({
    applicationName: 'Smart Finder',
    applicationVersion: '1.0.0',
    iconPath: fs.existsSync(APP_ICON_PNG) ? APP_ICON_PNG : undefined,
  })
  if (process.platform === 'darwin' && app.dock && fs.existsSync(APP_ICON_PNG)) {
    app.dock.setIcon(APP_ICON_PNG)
  }
  buildAppMenu()
  void createMainWindow()

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) {
      void createMainWindow()
    }
  })
})

app.on('before-quit', killBackend)
app.on('will-quit', killBackend)
process.on('SIGINT', () => {
  killBackend()
  app.quit()
})
process.on('SIGTERM', () => {
  killBackend()
  app.quit()
})

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') {
    app.quit()
  }
})

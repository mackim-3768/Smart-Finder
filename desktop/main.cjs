const { app, BrowserWindow, ipcMain, Menu, shell } = require('electron')
const { spawn } = require('child_process')
const http = require('http')
const path = require('path')
const fs = require('fs')

const HOST = process.env.TIDY_AI_HOST || '127.0.0.1'
const PORT = Number(process.env.TIDY_AI_PORT || 8742)
const BASE_URL = `http://${HOST}:${PORT}`
const BASE_ORIGIN = new URL(BASE_URL).origin
const ROOT_DIR = process.env.SMART_FINDER_ROOT || path.resolve(__dirname, '..')
const BACKEND_DIR = path.join(ROOT_DIR, 'backend')
const APP_ICON_PNG = path.join(__dirname, 'assets', 'icon.png')

app.setName('Smart Finder')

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
  const p = path.join(BACKEND_DIR, '.venv', 'bin', 'python')
  return fs.existsSync(p) ? p : 'python3'
}

function killBackend() {
  if (!backendProc) return
  const proc = backendProc
  backendProc = null
  try {
    if (!proc.killed) {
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

  const extraPaths = ['/opt/homebrew/bin', '/usr/local/bin', '/usr/bin', '/bin']
  const childEnv = {
    ...process.env,
    PATH: [...extraPaths, ...(process.env.PATH || '').split(':').filter(Boolean)].join(':'),
  }

  const packagedBin = path.join(process.resourcesPath, 'backend', 'smart-finder-backend')
  const packagedFrontend = path.join(process.resourcesPath, 'frontend_dist')

  if (app.isPackaged && fs.existsSync(packagedBin)) {
    childEnv.SMART_FINDER_FRONTEND_DIST = packagedFrontend
    backendProc = spawn(packagedBin, ['--host', HOST, '--port', String(PORT)], {
      cwd: path.dirname(packagedBin),
      env: childEnv,
      stdio: 'ignore',
    })
  } else {
    const pyBin = resolveVenvPython()
    backendProc = spawn(
      pyBin,
      ['-m', 'tidy_ai.cli', 'serve', '--host', HOST, '--port', String(PORT)],
      {
        cwd: BACKEND_DIR,
        env: childEnv,
        stdio: 'ignore',
      },
    )
  }

  backendProc.on('exit', () => {
    backendProc = null
  })

  for (let i = 0; i < 60; i += 1) {
    if (await checkHealth()) {
      return true
    }
    await new Promise((r) => setTimeout(r, 300))
  }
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
  const template = [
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
    {
      label: 'File',
      submenu: [
        {
          label: 'Focus RAG Search',
          accelerator: 'Cmd+K',
          click: () => mainWindow?.webContents.send('focus-rag-search'),
        },
        { type: 'separator' },
        { role: 'close', label: 'Close Window' },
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

  const mainWinOpts = {
    width: 1180,
    height: 760,
    minWidth: 880,
    minHeight: 540,
    backgroundColor: '#ffffff',
    title: 'Smart Finder',
    titleBarStyle: 'hiddenInset',
    trafficLightPosition: { x: 16, y: 18 },
    icon: fs.existsSync(APP_ICON_PNG) ? APP_ICON_PNG : undefined,
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.cjs'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  }

  mainWindow = new BrowserWindow(mainWinOpts)

  mainWindow.webContents.on('will-navigate', (event, url) => {
    if (!isSameAppOrigin(url)) {
      event.preventDefault()
      if (isAllowedExternalUrl(url)) {
        void shell.openExternal(url)
      }
    }
  })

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
      `<html><body style="background:#ffffff;color:#1d1d1f;font-family:-apple-system,sans-serif;padding:48px;">` +
        `<h2>Smart Finder Local Backend Connection Failed</h2>` +
        `<p>Could not start the local server at ${BASE_URL}. Please try relaunching Smart Finder.</p>` +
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
  ipcMain.handle('open-mac-privacy-settings', async () => {
    await shell.openExternal(
      'x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders',
    )
  })
  app.setAboutPanelOptions({
    applicationName: 'Smart Finder',
    applicationVersion: 'Beta-1.0.0',
    iconPath: fs.existsSync(APP_ICON_PNG) ? APP_ICON_PNG : undefined,
  })
  if (app.dock && fs.existsSync(APP_ICON_PNG)) {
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
  // macOS standard: keep app alive in Dock until Cmd+Q
})

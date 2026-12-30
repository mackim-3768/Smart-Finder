const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('tidyDesktop', {
  isDesktopApp: true,
  platform: process.platform,
  onFocusSearch: (callback) => {
    const handler = () => callback()
    ipcRenderer.on('focus-rag-search', handler)
    return () => ipcRenderer.removeListener('focus-rag-search', handler)
  },
  openMacPrivacySettings: () => ipcRenderer.invoke('open-mac-privacy-settings'),
})

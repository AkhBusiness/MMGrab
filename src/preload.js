const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('api', {
  info: (link) => ipcRenderer.invoke('info', link),
  download: (options) => ipcRenderer.invoke('download', options),
  update: () => ipcRenderer.invoke('update'),
  cancel: () => ipcRenderer.invoke('cancel'),
  folder: () => ipcRenderer.invoke('folder'),
  chooseFolder: () => ipcRenderer.invoke('choose-folder'),
  showFile: () => ipcRenderer.invoke('show-file'),
  onProgress: (fn) => ipcRenderer.on('progress', (_e, p) => fn(p))
})

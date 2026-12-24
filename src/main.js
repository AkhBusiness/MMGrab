const { app, BrowserWindow, dialog, ipcMain, shell } = require('electron')
const fs = require('node:fs')
const path = require('node:path')
const { YtDlp } = require('./ytdlp')

let win, yt, busy = false, lastFile = ''
const settingsFile = () => path.join(app.getPath('userData'), 'settings.json')

function readSettings() {
  try { return JSON.parse(fs.readFileSync(settingsFile(), 'utf8')) } catch { return {} }
}
function folder() {
  const saved = readSettings().folder
  return saved && fs.existsSync(saved) ? saved : app.getPath('downloads')
}

function prepareTools() {
  const vendor = app.isPackaged ? path.join(process.resourcesPath, 'vendor') : path.join(__dirname, '..', 'vendor')
  // yt-dlp updates itself, so it runs from a folder the user can always write to.
  const bin = path.join(app.getPath('userData'), 'bin')
  const ytdlp = path.join(bin, 'yt-dlp.exe')
  if (!fs.existsSync(ytdlp)) {
    fs.mkdirSync(bin, { recursive: true })
    fs.copyFileSync(path.join(vendor, 'yt-dlp.exe'), ytdlp)
  }
  return { ytdlp, ffmpegDir: vendor, node: process.execPath }
}

// One job at a time; errors come back as values so the page gets a clean message.
function handleJob(name, job) {
  ipcMain.handle(name, async (_e, arg) => {
    if (busy) return { error: 'Something is already running.' }
    busy = true
    try { return { value: await job(arg) } }
    catch (e) { return { error: e.message, cancelled: !!e.cancelled } }
    finally { busy = false }
  })
}

app.whenReady().then(() => {
  try { yt = new YtDlp(prepareTools()) } catch {
    dialog.showErrorBox('MMGrab', 'yt-dlp is missing. Run "npm run setup" first.')
    return app.quit()
  }

  handleJob('info', (link) => yt.info(link))
  handleJob('download', async (options) => {
    lastFile = await yt.download({ ...options, folder: folder() }, (p) => {
      if (!win.isDestroyed()) win.webContents.send('progress', p)
    })
    return path.basename(lastFile)
  })
  handleJob('update', () => yt.update())
  ipcMain.handle('cancel', () => yt.cancel())
  ipcMain.handle('folder', () => folder())
  ipcMain.handle('choose-folder', async () => {
    const r = await dialog.showOpenDialog(win, { defaultPath: folder(), properties: ['openDirectory', 'createDirectory'] })
    if (!r.canceled) fs.writeFileSync(settingsFile(), JSON.stringify({ ...readSettings(), folder: r.filePaths[0] }))
    return folder()
  })
  ipcMain.handle('show-file', () => { if (lastFile) shell.showItemInFolder(lastFile) })

  win = new BrowserWindow({
    width: 760, height: 640, minWidth: 520, minHeight: 560,
    autoHideMenuBar: true,
    webPreferences: { preload: path.join(__dirname, 'preload.js') }
  })
  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }))
  win.webContents.on('will-navigate', (e) => e.preventDefault())
  win.loadFile(path.join(__dirname, 'index.html'))
})

app.on('window-all-closed', () => { yt?.cancel(); app.quit() })

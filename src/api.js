// The page's only way to reach the app. Every call gives { value } or { error, cancelled }.
const { invoke } = window.__TAURI__.core
const call = (name, args) => invoke(name, args).then(
  (value) => ({ value }),
  (e) => (e && e.error ? e : { error: String(e) })
)

window.api = {
  info: (link, queued = false) => call('info', { link, queued }),
  download: (options) => call('download', { wanted: options }),
  update: () => call('update'),
  cancel: () => call('cancel'),
  folder: () => call('folder'),
  chooseFolder: () => call('choose_folder'),
  openFolder: () => call('open_folder'),
  showFile: (id) => call('show_file', { id }),
  missing: () => call('missing'),
  settings: () => call('settings'),
  setSetting: (key, value) => call('set_setting', { key, value }),
  onProgress: (fn) => window.__TAURI__.event.listen('progress', (e) => fn(e.payload))
}

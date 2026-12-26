// The queue: one download at a time, with the videos of a playlist gathered under its name.
const $ = (id) => document.getElementById(id)
const queue = []
const groups = new Map() // folder name -> its place on the page
let running = false
let filter = 'all'

// States: waiting, active, paused, done, missing (saved, but the file is gone), failed, cancelled
const FILTERS = [
  ['all', 'All', () => true],
  ['progress', 'In progress', (i) => i.state === 'waiting' || i.state === 'active'],
  ['paused', 'Paused', (i) => i.state === 'paused'],
  ['done', 'Finished', (i) => i.state === 'done'],
  ['failed', 'Not successful', (i) => i.state === 'failed' || i.state === 'cancelled'],
  ['missing', 'Deleted or moved', (i) => i.state === 'missing']
]
const matches = (item, name) => FILTERS.find(([f]) => f === name)[2](item)
const canPause = (i) => i.state === 'waiting' || i.state === 'active'
const isPaused = (i) => i.state === 'paused'
const isUnfinished = (i) => canPause(i) || isPaused(i)
// Items that failed stay on the list until they are tried again or removed.
const isOver = (i) => ['done', 'missing', 'cancelled'].includes(i.state)

function make(tag, className, text = '') {
  const el = document.createElement(tag)
  el.className = className
  el.textContent = text
  return el
}

function button(label, action) {
  const b = make('button', '', t(label))
  b.type = 'button'
  if (label === 'Remove') b.title = t('Takes it off this list. Saved files stay where they are.')
  b.addEventListener('click', action)
  return b
}

function clock(s) {
  s = Math.round(s)
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = String(s % 60).padStart(2, '0')
  return h ? `${h}:${String(m).padStart(2, '0')}:${sec}` : `${m}:${sec}`
}

// ---- Items ----

// A small picture for the list. YouTube's can be told from the link, so playlists have them at once.
function pictureOf({ url, thumb }) {
  const id = /^https?:\/\/(?:[\w-]+\.)*(?:youtube\.com\/(?:watch\?(?:.*&)?v=|shorts\/|live\/|embed\/)|youtu\.be\/)([\w-]{11})/.exec(url)?.[1]
  return id ? `https://i.ytimg.com/vi/${id}/mqdefault.jpg` : /^https:/.test(thumb) ? thumb : null
}
function showPicture(item) {
  const src = pictureOf(item)
  if (item.picture.firstChild?.src === src || !src) return
  const img = document.createElement('img')
  img.alt = ''
  img.loading = 'lazy'
  // Some sites do not let other apps show their pictures, and some pictures are only there for a while.
  img.addEventListener('error', () => img.remove())
  img.src = src
  item.picture.replaceChildren(img)
}

function addItem(item, state = 'waiting') {
  item.id ??= crypto.randomUUID().replaceAll('-', '').slice(0, 12)
  item.row = make('li', 'item')
  item.picture = make('div', 'thumb')
  item.thumb ??= item.video?.thumbnail
  showPicture(item)
  item.label = make('span', 'name')
  item.label.dir = 'auto'
  item.status = make('span', 'state muted')
  item.actions = make('div', 'actions')
  item.bar = document.createElement('progress')
  item.bar.max = 100
  item.row.append(item.picture, item.label, item.status, item.actions, item.bar)
  queue.push(item)
  placeOf(item).append(item.row)
  setState(item, state)
}

const BUTTONS = {
  waiting: [['Pause', pause], ['Remove', remove]],
  active: [['Pause', pause], ['Cancel', cancel]],
  paused: [['Resume', resume], ['Remove', remove]],
  done: [['Show in folder', show], ['Remove', remove]],
  missing: [['Download again', retry], ['Remove', remove]],
  failed: [['Try again', retry], ['Remove', remove]],
  cancelled: [['Try again', retry], ['Remove', remove]]
}

// What an item says in each state. Everything it needs is kept on the item, and saved with it.
function describe(item) {
  switch (item.state) {
    case 'waiting': return 'Waiting'
    case 'paused': return item.percent ? () => t('Paused at {percent}%', item) : 'Paused'
    case 'done': return () => savedText(item.result)
    case 'missing': return 'The file was deleted or moved.'
    case 'cancelled': return 'Cancelled'
    case 'failed': return item.error
  }
}

function setState(item, state, text) {
  item.state = state
  item.text = text ?? describe(item)
  item.bar.hidden = state !== 'active'
  item.bar.removeAttribute('value')
  showItem(item)
  refreshQueue()
}

function showItem(item) {
  item.label.textContent = item.label.title = item.name || item.title
  item.status.textContent = textOf(item.text)
  item.status.classList.toggle('error', item.state === 'failed')
  item.actions.replaceChildren(...BUTTONS[item.state].map(([label, action]) => button(label, () => action(item))))
  if (item.stop) item.actions.querySelectorAll('button').forEach((b) => { b.disabled = true })
}

// Stopping a running download takes a moment. work() then gives the item the state it was stopped for.
function stop(item, why) {
  item.stop = why
  showItem(item)
  window.api.cancel()
}
function pause(item) {
  if (item.state === 'active') stop(item, 'paused')
  else setState(item, 'paused')
}
function resume(item) {
  setState(item, 'waiting')
  work()
}
function cancel(item) {
  if (item.state === 'active') stop(item, 'cancelled')
  else {
    discard(item)
    setState(item, 'cancelled')
  }
}
// Unfinished files are only worth keeping while the download can still go on.
function discard(item) {
  item.percent = null
  window.api.discard(item.id)
}
function remove(item) {
  if (item.state === 'active') return stop(item, 'removed')
  discard(item)
  queue.splice(queue.indexOf(item), 1)
  item.row.remove()
  refreshQueue()
}
function retry(item) {
  // To the end of the line, behind whatever is waiting.
  queue.push(...queue.splice(queue.indexOf(item), 1))
  placeOf(item).append(item.row)
  resume(item)
}
async function show(item) {
  const r = await window.api.showFile(item.saved)
  if (r.error) say(r.error, true)
  findMissing()
}

// Marks downloads whose files were deleted or moved, and takes the mark off when they are back.
async function findMissing() {
  if (!queue.some((i) => i.state === 'done' || i.state === 'missing')) return
  const r = await window.api.missing()
  if (r.error) return
  for (const item of queue) {
    const gone = r.value.includes(item.saved)
    if (item.state === 'done' && gone) setState(item, 'missing')
    else if (item.state === 'missing' && !gone) setState(item, 'done')
  }
}
window.addEventListener('focus', findMissing)

// ---- Playlists ----

const itemsIn = (group) => queue.filter((i) => i.folder === group.folder)

function placeOf(item) {
  if (!item.folder) return $('items')
  if (!groups.has(item.folder)) {
    const group = { folder: item.folder, open: false, row: make('li', 'group'), head: make('div', 'head'), list: make('ul', '') }
    group.toggle = make('button', 'toggle')
    group.toggle.type = 'button'
    group.label = make('span', 'name', item.folder)
    group.label.dir = 'auto'
    group.label.title = item.folder
    group.toggle.append(group.label)
    group.toggle.addEventListener('click', () => { group.open = !group.open; refreshQueue() })
    group.status = make('span', 'state muted')
    group.actions = make('div', 'actions')
    group.bar = document.createElement('progress')
    group.head.append(group.toggle, group.status, group.actions, group.bar)
    group.row.append(group.head, group.list)
    groups.set(item.folder, group)
    $('items').append(group.row)
  }
  return groups.get(item.folder).list
}

function showGroupRow(group) {
  const items = itemsIn(group)
  if (!items.length) {
    group.row.remove()
    return groups.delete(group.folder)
  }
  const done = items.filter((i) => i.state === 'done' || i.state === 'missing').length
  const failed = items.filter((i) => matches(i, 'failed')).length
  group.row.hidden = !items.some((i) => matches(i, filter))
  group.list.hidden = !group.open
  group.toggle.setAttribute('aria-expanded', group.open)
  group.status.textContent = [t('{done} of {count} finished', { done, count: items.length }), failed && t('{count} not successful', { count: failed })].filter(Boolean).join(' · ')
  group.bar.max = items.length
  group.bar.value = done
  group.bar.hidden = !items.some(isUnfinished)
  // Only replaced when they change, so that a click is not lost while something downloads.
  const wanted = [items.some(canPause) && 'Pause', items.some(isPaused) && 'Resume', failed && 'Try again', 'Remove'].filter(Boolean)
  const key = language + wanted
  if (group.shown === key) return
  group.shown = key
  const all = (test, action) => () => itemsIn(group).filter(test).forEach(action)
  const actions = { Pause: all(canPause, pause), Resume: all(isPaused, resume), 'Try again': all((i) => matches(i, 'failed'), retry), Remove: all(() => true, remove) }
  group.actions.replaceChildren(...wanted.map((label) => button(label, actions[label])))
}

// ---- The whole list ----

// Many items can change at once, so the list is brought up to date once, after all of them.
let refreshing = false
function refreshQueue() {
  if (refreshing) return
  refreshing = true
  queueMicrotask(() => { refreshing = false; showQueue(); saveQueue() })
}

// ---- Keeping the queue for the next time ----

let loaded = false
let saving = false
let changed = false

async function writeQueue() {
  changed = false
  const r = await window.api.saveQueue(queue.map(({ id, url, title, name, folder, want, sub, state, percent, error, result, saved, thumb }) =>
    ({ id, url, title, name, folder, want, sub, state, percent, error, result, saved, thumb })))
  if (r.error) say(r.error, true)
}

async function saveQueue() {
  changed = true
  if (!loaded || saving) return
  saving = true
  // At once, in case the window is closed next. What changes meanwhile is saved together, a little later.
  while (changed) {
    await writeQueue()
    await new Promise((done) => setTimeout(done, 300))
  }
  // Once more, because the app adds where the unfinished files are, and knows that only after a download began.
  await writeQueue()
  saving = false
  if (changed) saveQueue()
}

// Downloads that were not finished come back paused, so that nothing starts by itself.
async function loadQueue() {
  const r = await window.api.loadQueue()
  for (const item of r.value ?? []) {
    if (!item.id || !item.url || !BUTTONS[item.state]) continue
    for (const key of ['folder', 'name']) item[key] ??= undefined
    if (item.state === 'missing') item.state = 'done'
    if (item.state === 'done' && (item.saved === null || !item.result)) continue
    addItem(item, canPause(item) ? 'paused' : item.state)
  }
  loaded = true
  findMissing()
}

function showQueue() {
  $('queue').hidden = !queue.length
  if (!queue.length) filter = 'all'
  for (const item of queue) item.row.hidden = !matches(item, filter)
  for (const group of [...groups.values()]) showGroupRow(group)
  for (const b of $('filters').children) {
    const count = queue.filter((i) => matches(i, b.dataset.filter)).length
    b.textContent = `${t(b.dataset.label)} (${count})`
    b.setAttribute('aria-pressed', b.dataset.filter === filter)
  }
  $('noMatch').hidden = queue.some((i) => matches(i, filter))
  // A single item has its own buttons for these.
  $('pauseBtn').hidden = queue.filter(canPause).length < 2
  $('resumeBtn').hidden = queue.filter(isPaused).length < 2
  $('stopBtn').hidden = queue.filter(isUnfinished).length < 2
  $('clearBtn').hidden = !queue.some(isOver)
}

for (const [name, label] of FILTERS) {
  const b = button(label, () => {
    filter = name
    // Show what was found inside playlists too.
    for (const group of groups.values()) group.open = name !== 'all'
    showQueue()
    findMissing()
  })
  b.dataset.filter = name
  b.dataset.label = label
  $('filters').append(b)
}

$('pauseBtn').addEventListener('click', () => queue.filter(canPause).forEach(pause))
$('resumeBtn').addEventListener('click', () => queue.filter(isPaused).forEach(resume))
$('stopBtn').addEventListener('click', () => queue.filter(isUnfinished).forEach(cancel))
$('clearBtn').addEventListener('click', () => queue.filter(isOver).forEach(remove))

// ---- Downloading ----

// Turns "up to 1080p" into something this video really has.
function settle(video, want) {
  if (want === 'mp3') return video.hasAudio ? { kind: 'mp3' } : { error: 'This video has no sound, so there is nothing to save as MP3.' }
  if (!video.hasVideo) return { kind: 'mp3' }
  const height = video.heights.find((h) => h <= Number(want)) ?? video.heights.at(-1)
  return { kind: 'mp4', height: height ?? null }
}

// A language becomes what this video has: subtitles by a person first, then the automatic ones.
function settleSubtitle(video, sub) {
  if (!sub?.language) return sub
  const fits = (s) => s.code === sub.language || s.code.startsWith(`${sub.language}-`)
  const found = video.subtitles.find((s) => !s.auto && fits(s)) ?? video.subtitles.find(fits)
  return found ? { code: found.code, auto: found.auto } : null
}

async function download(item) {
  item.stop = null
  setState(item, 'active', item.video ? 'Starting...' : 'Looking for the video...')
  if (!item.video) {
    const r = await window.api.info(item.url, true)
    if (r.error) return r
    item.video = r.value.video
    item.title = item.video.title
    item.thumb = item.video.thumbnail
    showPicture(item)
    if (!item.stop) setState(item, 'active', 'Starting...')
  }
  if (item.stop) return { cancelled: true }
  const choice = settle(item.video, item.want)
  if (choice.error) return choice
  const subtitle = choice.kind === 'mp4' ? settleSubtitle(item.video, item.sub) : null
  item.noSubtitles = !!item.sub && !subtitle
  // The save folder may have been deleted or unplugged. The app then uses Downloads, so show that.
  showFolder(await window.api.folder())
  if (item.stop) return { cancelled: true }
  return window.api.download({
    id: item.id, url: item.video.url, kind: choice.kind, height: choice.height ?? null,
    subfolder: item.folder ?? null, name: item.name || null, subtitle
  })
}

function savedText({ count, subtitles, noSubtitles }) {
  return [
    count > 1 ? t('Saved {count} files', { count }) : t('Saved'),
    subtitles && t('With subtitles'),
    subtitles === false && t('The subtitles could not be downloaded'),
    noSubtitles && t('No subtitles in the language you chose')
  ].filter(Boolean).join(' · ')
}

// ---- The taskbar icon and the notification ----

let ended = 0 // how many items the queue is through since it started working
let part = 0 // how much of the running item is done, from 0 to 1
let withPicture = null // the last video of a post that had a separate picture download
let shown = null

function showTaskbar(known) {
  const count = ended + queue.filter(canPause).length
  const percent = known && count ? Math.min(100, Math.floor((ended + part) / count * 100)) : null
  const now = `${running} ${percent}`
  if (now === shown) return
  shown = now
  window.api.taskbar(running, percent)
}
// The picture and the sound come one after the other, and the sound is the small one.
function partOf({ stage, percent, item, count }) {
  if (stage === 'video') withPicture = item
  const one = stage === 'video' ? percent * 0.9 : withPicture === item ? 90 + percent * 0.1 : percent
  return count > 1 ? (item - 1 + one / 100) / count : one / 100
}

// Only when the user is looking at something else.
function tell(saved, failed) {
  if (settings.notify !== 'on' || document.hasFocus() || !(saved.length + failed.length)) return
  if (saved.length + failed.length === 1) {
    const item = saved[0] ?? failed[0]
    return window.api.notify(t(saved.length ? 'Download finished' : 'Download not successful'), item.name || item.title)
  }
  window.api.notify(t('The queue has finished'), [
    saved.length && t('{count} saved', { count: saved.length }),
    failed.length && t('{count} not successful', { count: failed.length })
  ].filter(Boolean).join(' · '))
}

async function work() {
  if (running) return
  running = true
  refreshButtons()
  const saved = [], failed = []
  let item, why
  ended = 0
  while ((item = queue.find((i) => i.state === 'waiting'))) {
    part = 0
    withPicture = null
    showTaskbar(false)
    const r = await download(item)
    why = item.stop
    item.stop = null
    if (r.value) {
      const { id, count, subtitles } = r.value
      item.saved = id
      saved.push(item)
      item.result = { count, subtitles, noSubtitles: item.noSubtitles }
      item.percent = null
      setState(item, 'done')
    } else if (r.cancelled && why === 'paused') setState(item, 'paused')
    else if (r.cancelled) cancel(Object.assign(item, { state: 'paused' }))
    else {
      item.error = r.error
      setState(item, 'failed')
      failed.push(item)
    }
    ended++
    if (why === 'removed') remove(item)
  }
  running = false
  refreshButtons()
  showTaskbar(false)
  // Stopped by hand is not finished.
  if (!why) tell(saved, failed)
}

window.api.onProgress((p) => {
  const item = queue.find((i) => i.state === 'active')
  if (!item) return
  // Pause or Cancel was pressed just before the download itself began.
  if (item.stop) return window.api.cancel()
  const known = p.percent !== null
  item.percent = known ? Math.floor(p.percent) : null
  if (known && p.stage !== 'finishing') part = Math.max(part, partOf(p))
  if (known || part) showTaskbar(true)
  if (known) item.bar.value = p.percent
  else item.bar.removeAttribute('value')
  item.text = p.stage === 'subtitles' ? 'Getting the subtitles...' : p.stage === 'finishing' ? 'Finishing the file...' : () => [
    t(p.stage === 'audio' ? 'Downloading audio' : 'Downloading video'),
    p.count > 1 && t('{item} of {count}', p),
    known && `${Math.floor(p.percent)}%`,
    p.speed && t('{speed} MB/s', { speed: (p.speed / 1048576).toFixed(1) }),
    p.eta && t('{time} left', { time: clock(p.eta) })
  ].filter(Boolean).join(' · ')
  item.status.textContent = textOf(item.text)
})

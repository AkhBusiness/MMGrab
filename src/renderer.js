const $ = (id) => document.getElementById(id)
const NAMES = { 2160: '4K (2160p)', 1440: '1440p', 1080: 'Full HD (1080p)', 720: 'HD (720p)', 480: '480p', 360: '360p' }
const nameOf = (h) => NAMES[h] || `${h}p`

function say(text, isError = false) {
  $('message').textContent = text
  $('message').classList.toggle('error', isError)
  $('message').hidden = !text
}
function clock(s) {
  s = Math.round(s)
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = String(s % 60).padStart(2, '0')
  return h ? `${h}:${String(m).padStart(2, '0')}:${sec}` : `${m}:${sec}`
}
function linksIn(text) {
  const all = text.split(/(?=https?:\/\/)/i).map((t) => t.trim().split(/\s/)[0].replace(/[,;]+$/, ''))
  return [...new Set(all.filter((t) => /^https?:\/\//i.test(t)))]
}

// ---- Choosing what to download ----

let chosen = null // { video } for one link that was looked up, or { items, folder } for several
let finding = false
let updating = false

function refreshButtons() {
  $('link').disabled = $('findBtn').disabled = finding || updating
  $('downloadBtn').disabled = $('listBtn').disabled = updating
  $('downloadBtn').textContent = running || chosen?.items ? 'Add to queue' : 'Download'
  // Updating replaces the downloader, so it has to wait until nothing uses it.
  $('updateBtn').disabled = finding || updating || running
}

// Languages offered for several videos at once, when it is not known yet what each one has.
const LANGUAGES = [['Arabic', 'ar'], ['English', 'en'], ['French', 'fr'], ['German', 'de'], ['Spanish', 'es'], ['Turkish', 'tr']]
const languageName = (code) => LANGUAGES.find(([, c]) => c === code)[0]

// Arabic and English first, then the rest by name.
function subtitleOptions(list) {
  const rank = (s) => { const i = ['ar', 'en'].indexOf(s.code.split('-')[0]); return i < 0 ? 2 : i }
  const label = (s) => (s.auto ? `${s.name.replace(/ \(Original\)$/, '') || s.code} (automatic)` : s.name || s.code)
  return [...list].sort((a, b) => rank(a) - rank(b) || label(a).localeCompare(label(b))).map((s) => [label(s), JSON.stringify({ code: s.code, auto: s.auto })])
}

function showSubtitles(options) {
  $('sub').replaceChildren(new Option(options.length ? 'No subtitles' : 'None for this video', ''), ...options.map(([text, value]) => new Option(text, value)))
  $('sub').disabled = !options.length
}
// Subtitles go with a video, not with an MP3.
const refreshSubtitles = () => { $('subRow').hidden = $('format').value === 'mp3' }
$('format').addEventListener('change', refreshSubtitles)

function showChoice(choice, title, meta, picture, options, start) {
  chosen = choice
  $('title').textContent = title
  $('meta').textContent = meta
  $('thumb').hidden = !picture
  if (picture) $('thumb').src = picture
  $('format').replaceChildren(...options.map(([text, value]) => new Option(text, value)))
  if (start) $('format').value = String(start)
  refreshSubtitles()
  $('inList').hidden = !choice.list
  $('video').hidden = false
  refreshButtons()
  $('downloadBtn').focus()
}

// The same setting for many videos, whose real qualities are not known yet.
function showGroup(choice, title, meta) {
  const heights = Object.keys(NAMES).map(Number).sort((a, b) => b - a)
  const options = heights.map((h) => [`MP4 video, up to ${nameOf(h)}`, h])
  showSubtitles(LANGUAGES.map(([name, language]) => [name, JSON.stringify({ language })]))
  showChoice(choice, title, meta, '', [...options, ['MP3 audio only', 'mp3']], 1080)
}

function showMany(links) {
  say('')
  $('link').value = ''
  showGroup({ items: links.map((url) => ({ url, title: url })) }, `${links.length} links`, 'They all get the same setting.')
}

function showPlaylist(list) {
  const videos = list.videos.length, listed = videos + list.skipped
  const meta = [
    list.author,
    list.total > listed ? `the first ${videos} of ${list.total} videos` : `${videos} ${videos === 1 ? 'video' : 'videos'}`,
    list.skipped && `${list.skipped} private or deleted`
  ]
  showGroup({ items: list.videos, folder: list.title || 'Playlist' }, list.title || 'Playlist', meta.filter(Boolean).join(' · '))
}

// The playlist a video link was copied from. Mixes (RD) never end, and WL and LL are private to you.
function listOf(link) {
  try {
    const url = new URL(link)
    const id = url.searchParams.get('list')
    return /(^|\.)(youtube\.com|youtu\.be)$/.test(url.hostname) && id && !/^(RD|WL|LL)/.test(id) ? id : null
  } catch { return null }
}

function showOne(video, link) {
  const options = video.heights.map((h) => [`MP4 video, ${nameOf(h)}`, h])
  if (!options.length && video.hasVideo) options.push(['MP4 video, best quality', 'best'])
  if (video.hasAudio) options.push(['MP3 audio only', 'mp3'])
  const meta = [video.author, video.count > 1 && `${video.count} videos`, video.duration && clock(video.duration)]
  showSubtitles(subtitleOptions(video.subtitles))
  // Start on Full HD, or the best quality below it.
  showChoice({ video, list: listOf(link) }, video.title, meta.filter(Boolean).join(' · '), video.thumbnail, options, video.heights.find((h) => h <= 1080))
}

$('link').addEventListener('paste', (e) => {
  const links = linksIn(e.clipboardData.getData('text'))
  if (links.length < 2) return
  e.preventDefault()
  showMany(links)
})

$('find').addEventListener('submit', (e) => {
  e.preventDefault()
  const text = $('link').value.trim()
  if (!text) return say('Paste a link first.', true)
  const links = linksIn(text)
  if (links.length > 1) return showMany(links)
  lookUp(links[0] || text)
})

$('listBtn').addEventListener('click', () => {
  const link = `https://www.youtube.com/playlist?list=${encodeURIComponent(chosen.list)}`
  $('link').value = link
  lookUp(link)
})

async function lookUp(link) {
  $('video').hidden = true
  chosen = null
  finding = true
  refreshButtons()
  say('Looking for the video...')
  const r = await window.api.info(link)
  finding = false
  refreshButtons()
  if (r.error) return say(r.error, true)
  say('')
  if (r.value.playlist) showPlaylist(r.value.playlist)
  else showOne(r.value.video, link)
}

$('downloadBtn').addEventListener('click', () => {
  const want = $('format').value
  const sub = want !== 'mp3' && $('sub').value ? JSON.parse($('sub').value) : null
  const wanted = chosen.items
    ? chosen.items.map((i) => ({ url: i.url, title: i.title, folder: chosen.folder, want, sub }))
    : [{ url: chosen.video.url, title: chosen.video.title, video: chosen.video, want, sub }]
  const added = wanted.filter((w) => !queue.some((i) => i.url === w.url && i.want === w.want && i.folder === w.folder && ['waiting', 'active'].includes(i.state)))
  added.forEach(addItem)
  say(added.length === wanted.length ? '' : added.length ? 'Videos already in the queue were left out.' : 'That is already in the queue.')
  chosen = null
  $('video').hidden = true
  $('link').value = ''
  $('link').focus()
  work()
})

// ---- The queue ----

const queue = []
let running = false

function make(tag, className, text = '') {
  const el = document.createElement(tag)
  el.className = className
  el.textContent = text
  return el
}

function addItem(item) {
  item.row = make('li')
  item.name = make('span', 'name')
  item.name.dir = 'auto'
  item.status = make('span', 'state muted')
  item.actions = make('div', 'actions')
  item.bar = document.createElement('progress')
  item.bar.max = 100
  item.row.append(item.name, item.status, item.actions, item.bar)
  queue.push(item)
  $('items').append(item.row)
  setState(item, 'waiting', 'Waiting')
}

function setState(item, state, text) {
  item.state = state
  item.name.textContent = item.name.title = item.title
  item.status.textContent = text
  item.status.classList.toggle('error', state === 'failed' && text !== 'Cancelled')
  item.bar.hidden = state !== 'active'
  item.bar.removeAttribute('value')
  const buttons = {
    waiting: [['Remove', remove]],
    active: [['Cancel', cancel]],
    done: [['Show in folder', show], ['Remove', remove]],
    failed: [['Try again', retry], ['Remove', remove]]
  }[state]
  item.actions.replaceChildren(...buttons.map(([label, action]) => {
    const b = make('button', '', label)
    b.type = 'button'
    if (label === 'Remove') b.title = 'Takes it off this list. Saved files stay where they are.'
    b.addEventListener('click', () => action(item))
    return b
  }))
  refreshQueue()
}

// Items that failed stay on the list until they are tried again or removed.
const isOver = (i) => i.state === 'done' || i.status.textContent === 'Cancelled'

function refreshQueue() {
  $('queue').hidden = !queue.length
  $('clearBtn').hidden = !queue.some(isOver)
  // One waiting or running item has its own button for this.
  $('stopBtn').hidden = queue.filter((i) => ['waiting', 'active'].includes(i.state)).length < 2
}

function remove(item) {
  queue.splice(queue.indexOf(item), 1)
  item.row.remove()
  refreshQueue()
}
function retry(item) {
  // To the end of the line, behind whatever is waiting.
  queue.push(...queue.splice(queue.indexOf(item), 1))
  $('items').append(item.row)
  setState(item, 'waiting', 'Waiting')
  work()
}
function cancel(item) {
  item.stop = true
  item.actions.querySelector('button').disabled = true
  window.api.cancel()
}
async function show(item) {
  const r = await window.api.showFile(item.saved)
  if (r.error) say(r.error, true)
}

$('stopBtn').addEventListener('click', () => {
  queue.filter((i) => i.state === 'waiting').forEach((i) => setState(i, 'failed', 'Cancelled'))
  queue.filter((i) => i.state === 'active').forEach(cancel)
})
$('clearBtn').addEventListener('click', () => queue.filter(isOver).forEach(remove))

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
  item.stop = false
  setState(item, 'active', item.video ? 'Starting...' : 'Looking for the video...')
  if (!item.video) {
    const r = await window.api.info(item.url, true)
    if (r.error) return r
    item.video = r.value.video
    item.title = item.video.title
    setState(item, 'active', 'Starting...')
  }
  if (item.stop) return { cancelled: true }
  const choice = settle(item.video, item.want)
  if (choice.error) return choice
  const subtitle = choice.kind === 'mp4' ? settleSubtitle(item.video, item.sub) : null
  item.missing = item.sub && !subtitle
  return window.api.download({ url: item.video.url, kind: choice.kind, height: choice.height ?? null, subfolder: item.folder ?? null, subtitle })
}

async function work() {
  if (running) return
  running = true
  refreshButtons()
  let item
  while ((item = queue.find((i) => i.state === 'waiting'))) {
    const r = await download(item)
    if (r.cancelled) setState(item, 'failed', 'Cancelled')
    else if (r.error) setState(item, 'failed', r.error)
    else {
      item.saved = r.value.id
      const saved = r.value.count > 1 ? `Saved ${r.value.count} files` : 'Saved'
      setState(item, 'done', r.value.subtitles ? `${saved} with subtitles`
        : r.value.subtitles === false ? `${saved}, but the subtitles could not be downloaded`
          : item.missing ? `${saved}. It has no ${item.sub.language ? languageName(item.sub.language) + ' ' : ''}subtitles` : saved)
    }
  }
  running = false
  refreshButtons()
}

window.api.onProgress((p) => {
  const item = queue.find((i) => i.state === 'active')
  if (!item) return
  // Cancel was pressed just before the download itself began.
  if (item.stop) return window.api.cancel()
  if (p.stage === 'finishing' || p.stage === 'subtitles') {
    item.status.textContent = p.stage === 'subtitles' ? 'Getting the subtitles...' : 'Finishing the file...'
    return item.bar.removeAttribute('value')
  }
  if (p.percent === null) item.bar.removeAttribute('value')
  else item.bar.value = p.percent
  const part = p.count > 1 ? ` ${p.item} of ${p.count}` : ''
  item.status.textContent = [
    (p.stage === 'audio' ? 'Downloading audio' : 'Downloading video') + part,
    p.percent !== null && `${Math.floor(p.percent)}%`,
    p.speed && `${(p.speed / 1048576).toFixed(1)} MB/s`,
    p.eta && `${clock(p.eta)} left`
  ].filter(Boolean).join(' · ')
})

// ---- The bottom bar ----

$('folderBtn').addEventListener('click', async () => {
  const r = await window.api.chooseFolder()
  if (r.error) say(r.error, true)
  else $('folder').textContent = r.value
})
$('updateBtn').addEventListener('click', async () => {
  updating = true
  refreshButtons()
  say('Updating the downloader...')
  const r = await window.api.update()
  updating = false
  refreshButtons()
  say(r.error || 'The downloader is up to date.', !!r.error)
})

// Some sites do not let other apps show their pictures.
$('thumb').addEventListener('error', () => { $('thumb').hidden = true })

window.api.folder().then((r) => { $('folder').textContent = r.value })

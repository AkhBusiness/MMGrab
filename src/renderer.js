// The page around the queue: finding videos, choosing how to save them, and the settings.
const HEIGHTS = [2160, 1440, 1080, 720, 480, 360]
const NAMES = { 2160: '4K (2160p)', 1080: 'Full HD (1080p)', 720: 'HD (720p)' }
const nameOf = (h) => (language === 'en' && NAMES[h]) || `${h}p`
// Languages offered for several videos at once, when it is not known yet what each one has.
const LANGUAGES = [['Arabic', 'ar'], ['English', 'en'], ['French', 'fr'], ['German', 'de'], ['Spanish', 'es'], ['Turkish', 'tr']]

const THEMES = [['Same as Windows', 'system'], ['Light', 'light'], ['Dark', 'dark']]

const settings = { quality: '1080', subtitles: '', theme: 'system', quick: 'off', notify: 'on' }

let message = null
function say(text, isError = false) {
  message = text
  $('message').textContent = text && textOf(text)
  $('message').classList.toggle('error', isError)
  $('message').hidden = !text
}
function linksIn(text) {
  const all = text.split(/(?=https?:\/\/)/i).map((part) => part.trim().split(/\s/)[0].replace(/[,;]+$/, ''))
  const links = [...new Set(all.filter((part) => /^https?:\/\//i.test(part)))]
  // A link may also be copied without its https:// part.
  return links.length || !/^[^\s/:]+\.[^\s/:]+\/\S+$/.test(text.trim()) ? links : [`https://${text.trim()}`]
}
const fill = (select, options) => select.replaceChildren(...options.map(([text, value]) => new Option(text, value)))

// ---- Choosing what to download ----

// { video, list } for one link that was looked up, { links } for several, or { playlist }
let chosen = null
let finding = false
let updating = false

function refreshButtons() {
  $('link').disabled = $('pasteBtn').disabled = $('findBtn').disabled = finding || updating
  $('downloadBtn').disabled = $('listBtn').disabled = updating
  $('downloadBtn').textContent = t(running || (chosen && !chosen.video) ? 'Add to queue' : 'Download')
  // Updating replaces the downloader, so it has to wait until nothing uses it.
  $('updateBtn').disabled = finding || updating || running
  if (!updating && !updated) $('updateText').textContent = t(running ? 'Wait until the queue has stopped.' : 'Use this if downloads stop working.')
}

const groupFormats = () => [...HEIGHTS.map((h) => [t('MP4 video, up to {quality}', { quality: nameOf(h) }), h]), [t('MP3 audio only'), 'mp3']]
const groupSubtitles = () => [[t('No subtitles'), ''], ...LANGUAGES.map(([name, code]) => [t(name), JSON.stringify({ language: code })])]

// Arabic and English first, then the rest by name.
function subtitleOptions(list) {
  if (!list.length) return [[t('None for this video'), '']]
  const rank = (s) => { const i = ['ar', 'en'].indexOf(s.code.split('-')[0]); return i < 0 ? 2 : i }
  const label = (s) => {
    const name = t(s.name.replace(/ \(Original\)$/, '') || s.code)
    return s.auto ? t('{name} (automatic)', { name }) : name
  }
  const sorted = [...list].sort((a, b) => rank(a) - rank(b) || label(a).localeCompare(label(b)))
  return [[t('No subtitles'), ''], ...sorted.map((s) => [label(s), JSON.stringify({ code: s.code, auto: s.auto })])]
}

function videoFormats(video) {
  const options = video.heights.map((h) => [t('MP4 video, {quality}', { quality: nameOf(h) }), h])
  if (!options.length && video.hasVideo) options.push([t('MP4 video, best quality'), 'best'])
  if (video.hasAudio) options.push([t('MP3 audio only'), 'mp3'])
  return options
}

// Fills in the part of the page that says what was found. Also runs when the language changes.
function showWords() {
  const { video, links, playlist } = chosen
  let meta
  if (video) {
    $('title').textContent = video.title
    meta = [video.author, video.count > 1 && t('{count} videos', { count: video.count }), video.duration && clock(video.duration)]
    fill($('format'), videoFormats(video))
    fill($('sub'), subtitleOptions(video.subtitles))
  } else {
    $('title').textContent = playlist ? playlist.title : t('{count} links', { count: links.length })
    if (playlist) {
      const videos = playlist.videos.length, listed = videos + playlist.skipped
      meta = [
        playlist.author,
        playlist.total > listed ? t('the first {videos} of {total} videos', { videos, total: playlist.total }) : videos === 1 ? t('1 video') : t('{count} videos', { count: videos }),
        playlist.skipped && t('{count} private or deleted', { count: playlist.skipped })
      ]
    } else meta = [t('They all get the same setting.')]
    fill($('format'), groupFormats())
    fill($('sub'), groupSubtitles())
  }
  $('meta').textContent = meta.filter(Boolean).join(' · ')
  $('sub').disabled = $('sub').options.length < 2
}

function showChoice(choice) {
  chosen = choice
  const { video, playlist } = choice
  say('')
  showWords()
  $('thumb').hidden = !video?.thumbnail
  if (video?.thumbnail) $('thumb').src = video.thumbnail
  const has = (select, value) => [...select.options].some((o) => o.value === String(value))
  const { quality, subtitles } = settings
  // The usual quality, or the best one below it.
  const start = quality === 'mp3' || !video ? quality : video.heights.find((h) => h <= Number(quality)) ?? video.heights.at(-1)
  if (has($('format'), start)) $('format').value = start
  const sub = subtitles && (video ? settleSubtitle(video, { language: subtitles }) : { language: subtitles })
  if (sub) $('sub').value = JSON.stringify(sub)
  $('listFolder').value = playlist?.title ?? ''
  $('names').value = 'keep'
  $('name').value = video?.title.slice(0, 110) ?? ''
  $('inList').hidden = !choice.list
  $('video').hidden = false
  refreshRows()
  refreshButtons()
  $('downloadBtn').focus()
}

const numbered = (name, i, count) => `${name} ${String(i + 1).padStart(String(count).length, '0')}`

function refreshRows() {
  const { video, playlist, links } = chosen
  const number = !video && $('names').value === 'number'
  $('folderRow').hidden = !playlist
  $('namesRow').hidden = !!video
  $('nameRow').hidden = !video && !number
  // Subtitles go with a video, not with an MP3.
  $('subRow').hidden = $('format').value === 'mp3'
  const name = $('name').value.trim()
  const count = (playlist?.videos ?? links)?.length
  $('nameHint').textContent = video
    ? name === video.title.slice(0, 110).trim() ? t("This is the video's own name. Change it if you like.") : ''
    : name ? t('The videos will be named like this: {name}', { name: numbered(name, 0, count) }) : ''
}
for (const id of ['format', 'names']) $(id).addEventListener('change', refreshRows)
$('name').addEventListener('input', refreshRows)
$('names').addEventListener('change', () => {
  if ($('names').value !== 'number') return
  if (!$('name').value) $('name').value = chosen.playlist?.title.slice(0, 110) ?? ''
  refreshRows()
  $('name').focus()
})

function showMany(links) {
  $('link').value = ''
  showChoice({ links })
  if (settings.quick === 'on') addChosen()
}

// The playlist a video link was copied from. Mixes (RD) never end, and WL and LL are private to you.
function listOf(link) {
  try {
    const url = new URL(link)
    const id = url.searchParams.get('list')
    return /(^|\.)(youtube\.com|youtu\.be)$/.test(url.hostname) && id && !/^(RD|WL|LL)/.test(id) ? id : null
  } catch { return null }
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

$('pasteBtn').addEventListener('click', async () => {
  const links = linksIn(await navigator.clipboard.readText().catch(() => ''))
  if (!links.length) return say('There is no link to paste. Copy one first.', true)
  if (links.length > 1) return showMany(links)
  $('link').value = links[0]
  lookUp(links[0])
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
  const { playlist, video } = r.value
  if (playlist) showChoice({ playlist: { ...playlist, title: playlist.title || 'Playlist' } })
  else {
    showChoice({ video, list: listOf(link) })
    if (settings.quick === 'on') addChosen()
  }
}

$('downloadBtn').addEventListener('click', addChosen)
function addChosen() {
  const { video, playlist, links } = chosen
  const want = $('format').value
  const sub = want !== 'mp3' && $('sub').value ? JSON.parse($('sub').value) : null
  const name = $('nameRow').hidden ? '' : $('name').value.trim()
  let wanted
  if (video) {
    const changed = name && name !== video.title.slice(0, 110).trim()
    wanted = [{ url: video.url, title: video.title, video, name: changed ? name : null }]
  } else {
    const all = playlist ? playlist.videos : links.map((url) => ({ url, title: url }))
    const folder = playlist && ($('listFolder').value.trim() || playlist.title)
    wanted = all.map((v, i) => ({ url: v.url, title: v.title, folder: folder || undefined, name: name ? numbered(name, i, all.length) : null }))
  }
  const same = (w) => (i) => i.url === w.url && i.want === want && i.folder === w.folder && isUnfinished(i)
  const added = wanted.filter((w) => !queue.some(same(w)))
  added.forEach((w) => addItem({ ...w, want, sub }))
  say(added.length === wanted.length ? '' : added.length ? 'Videos already in the queue were left out.' : 'That is already in the queue.')
  chosen = null
  $('video').hidden = true
  $('link').value = ''
  $('link').focus()
  work()
}

// Some sites do not let other apps show their pictures.
$('thumb').addEventListener('error', () => { $('thumb').hidden = true })

// ---- The bottom bar ----

function showFolder(r) {
  if (r.error) say(r.error, true)
  else $('folder').textContent = $('folder').title = r.value
}
window.addEventListener('focus', async () => showFolder(await window.api.folder()))
$('folderBtn').addEventListener('click', async () => showFolder(await window.api.chooseFolder()))
$('openBtn').addEventListener('click', async () => {
  const r = await window.api.openFolder()
  if (r.error) say(r.error, true)
})

// ---- Settings ----

let updated = false // whether the result of an update is on the page

function setTheme(name) {
  settings.theme = name
  // Empty follows Windows. The title bar is changed by the app itself.
  document.documentElement.style.colorScheme = name === 'system' ? '' : name
}

function setLanguage(code) {
  language = code
  translatePage()
  $('language').value = code
  fill($('theme'), THEMES.map(([name, value]) => [t(name), value]))
  $('theme').value = settings.theme
  fill($('quality'), groupFormats())
  $('quality').value = settings.quality
  fill($('subtitles'), [[t('No subtitles'), ''], ...LANGUAGES.map(([name, c]) => [t(name), c])])
  $('subtitles').value = settings.subtitles
  if (chosen) {
    const keep = [$('format').value, $('sub').value]
    showWords()
    ;[$('format').value, $('sub').value] = keep
    refreshRows()
  }
  showNews()
  if (message) $('message').textContent = textOf(message)
  updated = false
  queue.forEach(showItem)
  showQueue()
  refreshButtons()
}

async function keep(key, value) {
  settings[key] = value
  const r = await window.api.setSetting(key, value)
  if (r.error) say(r.error, true)
}

$('language').addEventListener('change', () => {
  setLanguage($('language').value)
  keep('language', language)
})
for (const key of ['quality', 'subtitles']) $(key).addEventListener('change', () => keep(key, $(key).value))

$('theme').addEventListener('change', () => {
  setTheme($('theme').value)
  keep('theme', settings.theme)
})
for (const key of ['quick', 'notify']) $(key).addEventListener('change', () => keep(key, $(key).checked ? 'on' : 'off'))

$('settingsBtn').addEventListener('click', () => {
  updated = false
  refreshButtons()
  $('settings').showModal()
})
$('closeBtn').addEventListener('click', () => $('settings').close())

$('updateBtn').addEventListener('click', async () => {
  updating = updated = true
  refreshButtons()
  $('updateText').textContent = t('Updating the downloader...')
  const r = await window.api.update()
  updating = false
  refreshButtons()
  $('updateText').textContent = t(r.error || 'The downloader is up to date.')
})

// The first time, the user chooses the language before anything else.
$('welcome').addEventListener('cancel', (e) => e.preventDefault())
for (const b of $('welcome').querySelectorAll('button')) {
  b.addEventListener('click', () => {
    setLanguage(b.dataset.language)
    keep('language', language)
    $('welcome').close()
    $('link').focus()
  })
}

// ---- New versions ----

let newer = null
function showNews() {
  $('news').hidden = !newer
  $('newsText').textContent = newer ? t('MMGrab {version} is available.', { version: newer }) : ''
}
function isNewer(a, b) {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number))
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i]
  return false
}
// Says nothing when it does not work: being offline is no reason to bother anyone.
async function checkVersion(current) {
  try {
    const r = await fetch('https://api.github.com/repos/AkhBusiness/MMGrab/releases/latest', { cache: 'no-store' })
    const latest = r.ok && /^v?(\d+\.\d+\.\d+)$/.exec((await r.json()).tag_name)?.[1]
    if (latest && isNewer(latest, current)) newer = latest
  } catch { return }
  showNews()
}
$('getBtn').addEventListener('click', async () => {
  const r = await window.api.openRelease()
  if (r.error) say(r.error, true)
})
$('laterBtn').addEventListener('click', () => { newer = null; showNews() })

async function start() {
  const r = await window.api.settings()
  const { language: known, version, ...rest } = r.value ?? {}
  if (rest.quality === 'mp3' || HEIGHTS.includes(Number(rest.quality))) settings.quality = rest.quality
  if (LANGUAGES.some(([, code]) => code === rest.subtitles)) settings.subtitles = rest.subtitles
  if (THEMES.some(([, value]) => value === rest.theme)) setTheme(rest.theme)
  for (const key of ['quick', 'notify']) {
    if (rest[key] === 'on' || rest[key] === 'off') settings[key] = rest[key]
    $(key).checked = settings[key] === 'on'
  }
  $('version').textContent = version ?? ''
  setLanguage(known === 'ar' ? 'ar' : 'en')
  if (known !== 'ar' && known !== 'en') $('welcome').showModal()
  await loadQueue()
  showFolder(await window.api.folder())
  if (version) checkVersion(version)
}
start()

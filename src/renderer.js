const $ = (id) => document.getElementById(id)
const NAMES = { 2160: '4K (2160p)', 1440: '1440p', 1080: 'Full HD (1080p)', 720: 'HD (720p)', 480: '480p', 360: '360p' }
let video = null

function say(text, isError = false) {
  $('message').textContent = text
  $('message').classList.toggle('error', isError)
  $('message').hidden = !text
}
function setBusy(on) {
  for (const id of ['link', 'findBtn', 'format', 'downloadBtn', 'folderBtn', 'updateBtn']) $(id).disabled = on
}
function clock(s) {
  s = Math.round(s)
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = String(s % 60).padStart(2, '0')
  return h ? `${h}:${String(m).padStart(2, '0')}:${sec}` : `${m}:${sec}`
}

$('find').addEventListener('submit', async (e) => {
  e.preventDefault()
  const link = $('link').value.trim()
  if (!link) return say('Paste a link first.', true)
  $('video').hidden = $('done').hidden = true
  setBusy(true)
  say('Looking for the video...')
  const r = await window.api.info(link)
  setBusy(false)
  if (r.error) return say(r.error, true)
  say('')
  video = r.value
  $('title').textContent = video.title
  $('meta').textContent = [video.author, video.duration && clock(video.duration)].filter(Boolean).join(' · ')
  $('thumb').hidden = !video.thumbnail
  if (video.thumbnail) $('thumb').src = video.thumbnail
  const options = video.heights.map((h) => new Option(`MP4 video, ${NAMES[h]}`, h))
  if (!options.length) options.push(new Option('MP4 video, best quality', 'best'))
  options.push(new Option('MP3 audio only', 'mp3'))
  $('format').replaceChildren(...options)
  if (video.heights.includes(1080)) $('format').value = '1080'
  $('video').hidden = false
  $('downloadBtn').focus()
})

$('downloadBtn').addEventListener('click', async () => {
  const choice = $('format').value
  setBusy(true)
  say('')
  $('done').hidden = true
  $('bar').removeAttribute('value')
  $('stage').textContent = 'Starting...'
  $('detail').textContent = ''
  $('cancelBtn').disabled = false
  $('progress').hidden = false
  $('cancelBtn').scrollIntoView({ block: 'nearest' })
  const r = await window.api.download({ url: video.url, kind: choice === 'mp3' ? 'mp3' : 'mp4', height: Number(choice) || null })
  $('progress').hidden = true
  setBusy(false)
  if (r.cancelled) return say('Download cancelled.')
  if (r.error) return say(r.error, true)
  $('file').textContent = r.value
  $('done').hidden = false
  $('showBtn').scrollIntoView({ block: 'nearest' })
})

window.api.onProgress((p) => {
  if (p.stage === 'finishing') {
    $('stage').textContent = 'Finishing the file...'
    $('detail').textContent = ''
    return $('bar').removeAttribute('value')
  }
  $('stage').textContent = p.stage === 'audio' ? 'Downloading audio' : 'Downloading video'
  if (p.percent === null) $('bar').removeAttribute('value')
  else $('bar').value = p.percent
  $('detail').textContent = [
    p.percent !== null && `${Math.floor(p.percent)}%`,
    p.speed && `${(p.speed / 1048576).toFixed(1)} MB/s`,
    p.eta && `${clock(p.eta)} left`
  ].filter(Boolean).join(' · ')
})

$('cancelBtn').addEventListener('click', () => { $('cancelBtn').disabled = true; window.api.cancel() })
$('showBtn').addEventListener('click', async () => {
  const r = await window.api.showFile()
  if (r.error) say(r.error, true)
})
$('folderBtn').addEventListener('click', async () => {
  const r = await window.api.chooseFolder()
  if (r.error) say(r.error, true)
  else $('folder').textContent = r.value
})
$('updateBtn').addEventListener('click', async () => {
  setBusy(true)
  say('Updating the downloader...')
  const r = await window.api.update()
  setBusy(false)
  say(r.error || 'The downloader is up to date.', !!r.error)
})
window.api.folder().then((r) => { $('folder').textContent = r.value })

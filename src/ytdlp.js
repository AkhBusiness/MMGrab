// Everything that talks to yt-dlp. No Electron imports, so it can be tested on its own.
const { spawn, execFile } = require('node:child_process')
const path = require('node:path')

const HEIGHTS = [2160, 1440, 1080, 720, 480, 360]

function checkUrl(text) {
  let url
  try { url = new URL(String(text).trim()) } catch { throw new Error('That does not look like a link.') }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') throw new Error('Only http and https links work.')
  return url.href
}

function friendlyError(stderr) {
  const lines = stderr.split(/\r?\n/).filter((l) => l.startsWith('ERROR:'))
  const raw = (lines.pop() || '').replace(/^ERROR:\s*(\[[^\]]+\]\s*)?/, '')
  if (/unsupported url/i.test(raw)) return 'No downloadable media was found at this link.'
  if (/private video/i.test(raw)) return 'This video is private.'
  if (/not a bot/i.test(raw)) return 'YouTube is asking for a sign-in to prove you are not a bot. Try again later.'
  if (/getaddrinfo|timed out|unable to connect/i.test(raw)) return 'Could not connect. Check your internet connection.'
  if (/HTTP Error 403|signature|nsig/i.test(raw)) return 'The site refused the download. Try "Update downloader", then try again.'
  return raw || 'Something went wrong.'
}

class YtDlp {
  // tools: { ytdlp, ffmpegDir, node } where node is an executable that can act as Node.js
  constructor(tools) { this.tools = tools; this.current = null }

  start(args) {
    return spawn(this.tools.ytdlp, args, {
      windowsHide: true,
      // Electron's own executable behaves as Node.js with this set; yt-dlp needs it for YouTube.
      env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' }
    })
  }

  baseArgs() {
    return ['--ignore-config', '--encoding', 'utf-8', '--no-playlist', '--js-runtimes', `node:${this.tools.node}`]
  }

  run(args, onLine) {
    return new Promise((resolve, reject) => {
      const child = this.start(args)
      let out = '', err = '', pending = ''
      child.stdout.setEncoding('utf8')
      child.stderr.setEncoding('utf8')
      child.stdout.on('data', (d) => {
        if (!onLine) { out += d; return }
        const lines = (pending + d).split(/\r?\n/)
        pending = lines.pop()
        lines.forEach(onLine)
      })
      child.stderr.on('data', (d) => { err += d })
      child.on('error', () => reject(new Error('The downloader could not start. Run the setup again.')))
      child.on('close', (code) => {
        if (onLine && pending) onLine(pending)
        if (child.cancelled) reject(Object.assign(new Error('Cancelled'), { cancelled: true }))
        else if (code === 0) resolve(out)
        else reject(new Error(friendlyError(err)))
      })
      this.current = child
    }).finally(() => { this.current = null })
  }

  async info(link) {
    const out = await this.run([...this.baseArgs(), '--flat-playlist', '-J', '--', checkUrl(link)])
    const v = JSON.parse(out)
    if (v._type === 'playlist') throw new Error('This is a playlist or channel. Paste the link of a single video.')
    if (v.is_live) throw new Error('This is a live stream. Try again once it has ended.')
    const available = (v.formats || []).filter((f) => f.vcodec !== 'none' && f.height).map((f) => f.height)
    const max = Math.max(0, ...available)
    return {
      url: v.webpage_url || link,
      title: v.title || 'Untitled',
      author: v.uploader || v.channel || '',
      duration: v.duration || 0,
      thumbnail: v.thumbnail || '',
      heights: HEIGHTS.filter((h) => h <= max)
    }
  }

  async download({ url, kind, height, folder }, onProgress) {
    const args = [...this.baseArgs(),
      '--ffmpeg-location', this.tools.ffmpegDir,
      '--windows-filenames', '--newline', '--no-simulate', '--progress',
      '--progress-template', 'download:PROG|%(info.vcodec)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s',
      '--progress-template', 'postprocess:POST|',
      '--print', 'after_move:FILE|%(filepath)s',
      '-P', folder]
    if (kind === 'mp3') {
      args.push('-f', 'ba/b', '-x', '--audio-format', 'mp3', '--audio-quality', '0', '-o', '%(title).150B.%(ext)s')
    } else {
      const res = HEIGHTS.includes(height) ? `res:${height}` : 'res'
      args.push('-f', 'bv*+ba/b', '-S', `${res},vcodec:h264,acodec:aac`,
        '--merge-output-format', 'mp4', '--remux-video', 'mp4', '-o', '%(title).150B [%(height)sp].%(ext)s')
    }
    args.push('--', checkUrl(url))

    let file = ''
    await this.run(args, (line) => {
      if (line.startsWith('FILE|')) file = line.slice(5)
      else if (line.startsWith('POST|')) onProgress({ stage: 'finishing' })
      else if (line.startsWith('PROG|')) {
        const [, vcodec, done, total, estimate, speed, eta] = line.split('|')
        const num = (s) => { const n = Number(s); return Number.isFinite(n) ? n : 0 }
        const size = num(total) || num(estimate)
        onProgress({
          stage: vcodec === 'none' ? 'audio' : 'video',
          percent: size ? Math.min(100, (num(done) / size) * 100) : null,
          speed: num(speed), eta: num(eta)
        })
      }
    })
    if (!file) throw new Error('The download finished but no file was saved.')
    return path.normalize(file)
  }

  update() { return this.run(['--ignore-config', '-U']) }

  cancel() {
    const child = this.current
    if (!child) return
    child.cancelled = true
    // yt-dlp runs as a parent and child process, so stop the whole tree.
    execFile('taskkill', ['/pid', String(child.pid), '/T', '/F'], { windowsHide: true }, () => {})
  }
}

module.exports = { YtDlp, checkUrl, friendlyError }

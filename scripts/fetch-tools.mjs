// Downloads yt-dlp and ffmpeg into vendor/, checking each against its published SHA-256.
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const vendor = join(dirname(fileURLToPath(import.meta.url)), '..', 'vendor')
mkdirSync(vendor, { recursive: true })

async function get(url) {
  const res = await fetch(url)
  if (!res.ok) throw new Error(`${res.status} for ${url}`)
  return Buffer.from(await res.arrayBuffer())
}

async function getVerified(base, file, sums) {
  console.log(`Downloading ${file}...`)
  const [data, list] = await Promise.all([get(`${base}/${file}`), get(`${base}/${sums}`)])
  const line = list.toString().split(/\r?\n/).find((l) => l.trim().split(/\s+\*?/)[1] === file)
  const actual = createHash('sha256').update(data).digest('hex')
  if (!line || line.trim().split(/\s+/)[0].toLowerCase() !== actual) throw new Error(`Checksum mismatch: ${file}`)
  return data
}

if (!existsSync(join(vendor, 'yt-dlp.exe'))) {
  const base = 'https://github.com/yt-dlp/yt-dlp/releases/latest/download'
  writeFileSync(join(vendor, 'yt-dlp.exe'), await getVerified(base, 'yt-dlp.exe', 'SHA2-256SUMS'))
}

if (!existsSync(join(vendor, 'ffmpeg.exe')) || !existsSync(join(vendor, 'ffprobe.exe'))) {
  const base = 'https://github.com/yt-dlp/FFmpeg-Builds/releases/latest/download'
  const name = 'ffmpeg-master-latest-win64-gpl'
  const tmp = join(vendor, 'tmp')
  mkdirSync(tmp, { recursive: true })
  writeFileSync(join(tmp, 'ffmpeg.zip'), await getVerified(base, `${name}.zip`, 'checksums.sha256'))
  // Windows' own tar can read zip files.
  execFileSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-xf', 'ffmpeg.zip'], { cwd: tmp })
  for (const exe of ['ffmpeg.exe', 'ffprobe.exe']) copyFileSync(join(tmp, name, 'bin', exe), join(vendor, exe))
  rmSync(tmp, { recursive: true, force: true })
}
console.log('Ready:', readdirSync(vendor).join(', '))

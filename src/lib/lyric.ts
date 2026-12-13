import type { LyricInfo } from './types'

export interface Word { text: string; start: number; end: number } // seconds, absolute
export interface LyricLine {
  time: number // seconds
  text: string
  words?: Word[]
  trans?: string
  roma?: string
}

const TIME_RX = /\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g
const OFFSET_RX = /\[offset:\s*([+-]?\d+)\]/i
// "Role: name" lines (作词：…, 录音工程：…, OP: …). Short label, then a colon.
const CREDIT_RX = /^[\p{L}\p{N} .&/·'’()（）_-]{1,16}\s*[：:]\s*\S/u
// Section markers some providers ship as timed lines: [verse], [chorus 2], [副歌]…
const SECTION_RX = /^\[(?:intro|verse|pre-?chorus|chorus|bridge|outro|interlude|hook|refrain|solo|instrumental|main|ending|前奏|主歌|导歌|副歌|桥段|间奏|尾奏)(?:[ .:：-]?\d*)\]\s*$/i

function toSec(m: string, s: string, f?: string): number {
  const frac = f ? Number(f) / 10 ** f.length : 0
  return Number(m) * 60 + Number(s) + frac
}

/** Plain LRC -> sorted lines. Supports several timestamps per line and [offset:]. */
export function parseLrc(text?: string | null): LyricLine[] {
  if (!text) return []
  const offset = Number(OFFSET_RX.exec(text)?.[1] ?? 0) / 1000
  const out: LyricLine[] = []
  for (const raw of text.split(/\r?\n/)) {
    TIME_RX.lastIndex = 0
    const times: number[] = []
    let m: RegExpExecArray | null
    let last = 0
    while ((m = TIME_RX.exec(raw))) {
      if (m.index !== last) break
      times.push(toSec(m[1], m[2], m[3]) - offset)
      last = TIME_RX.lastIndex
    }
    if (!times.length) continue
    const content = raw.slice(last).trim()
    if (SECTION_RX.test(content)) continue
    for (const t of times) out.push({ time: Math.max(0, t), text: content })
  }
  out.sort((a, b) => a.time - b.time)
  return out
}

/** LX per-word format: `[mm:ss.xxx]<offsetMs,durMs>字<offsetMs,durMs>字…` (offsets relative to the line). */
export function parseLxLyric(text?: string | null): LyricLine[] {
  if (!text) return []
  const lines: LyricLine[] = []
  const WORD_RX = /<(-?\d+),(\d+)(?:,\d+)?>([^<]*)/g
  for (const raw of text.split(/\r?\n/)) {
    TIME_RX.lastIndex = 0
    const tm = TIME_RX.exec(raw)
    if (!tm || tm.index !== 0) continue
    const t = toSec(tm[1], tm[2], tm[3])
    const body = raw.slice(TIME_RX.lastIndex)
    const words: Word[] = []
    WORD_RX.lastIndex = 0
    let w: RegExpExecArray | null
    while ((w = WORD_RX.exec(body))) {
      const start = t + Number(w[1]) / 1000
      words.push({ text: w[3], start, end: start + Number(w[2]) / 1000 })
    }
    const textOnly = words.length ? words.map(x => x.text).join('') : body.replace(/<[^>]*>/g, '')
    lines.push({ time: t, text: textOnly.trim(), words: words.length ? words : undefined })
  }
  lines.sort((a, b) => a.time - b.time)
  return lines
}

/** Builds display lines: per-word when available, with translation/romaji attached by time. */
export function buildLyric(info: LyricInfo | null | undefined): { lines: LyricLine[]; hasWords: boolean; credits: string[] } {
  if (!info) return { lines: [], hasWords: false, credits: [] }
  const words = parseLxLyric(info.lxlyric)
  let lines = words.length >= 3 ? words : parseLrc(info.lyric)
  const hasWords = lines === words
  const attach = (extra: LyricLine[], key: 'trans' | 'roma') => {
    if (!extra.length) return
    let j = 0
    for (const line of lines) {
      // Providers mostly retime translations exactly, but a few ship them a bit
      // off (e.g. 200–300 ms); pair with the nearest remaining line within a
      // half-second window instead of dropping the translation.
      while (j < extra.length && extra[j].time < line.time - 0.45) j++
      if (j < extra.length && Math.abs(extra[j].time - line.time) <= 0.45 && extra[j].text && extra[j].text !== '//') {
        line[key] = extra[j].text
        j++
      }
    }
  }
  attach(parseLrc(info.tlyric), 'trans')
  attach(parseLrc(info.rlyric), 'roma')
  // Credits and the "歌名 - 歌手" title line go to a footer, like Apple Music does.
  const isCredit = (l: LyricLine, i: number) =>
    !l.text || (l.text.length <= 60 && CREDIT_RX.test(l.text)) || (i === 0 && / - /.test(l.text))
  let start = 0
  while (start < lines.length && isCredit(lines[start], start)) start++
  let end = lines.length
  while (end > start && isCredit(lines[end - 1], -1)) end--
  const credits = [...lines.slice(0, start), ...lines.slice(end)].map(l => l.text).filter(t => t && !/ - /.test(t))
  lines = lines.slice(start, end)
  lines = lines.filter((l, i) => l.text || (i > 0 && lines[i - 1].text)) // keep one blank as a pause marker
  return { lines, hasWords, credits }
}

/** Index of the line playing at time t (seconds), -1 before the first line. */
export function activeIndex(lines: LyricLine[], t: number): number {
  let lo = 0
  let hi = lines.length - 1
  let ans = -1
  while (lo <= hi) {
    const mid = (lo + hi) >> 1
    if (lines[mid].time <= t + 0.05) {
      ans = mid
      lo = mid + 1
    } else hi = mid - 1
  }
  return ans
}

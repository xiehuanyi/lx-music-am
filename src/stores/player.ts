import { computed, reactive, watch } from 'vue'
import { api, img, isTauri, localPlaySrc, playSrc } from '../lib/api'
import { byPlayable, notePlayable, pickAlts, searchAll } from '../lib/aggregate'
import { buildLyric, type LyricLine } from '../lib/lyric'
import { debounce, parseInterval } from '../lib/format'
import type { LyricInfo, MusicInfo, Quality } from '../lib/types'
import { settings } from './settings'
import { addRecent } from './library'
import { toast } from './ui'

const audio = new Audio()
audio.preload = 'auto'

export const player = reactive({
  queue: [] as MusicInfo[],
  index: -1,
  playing: false,
  loading: false,
  time: 0,
  duration: 0,
  buffered: 0,
  quality: null as Quality | null,
  via: '' as string,
  fallback: false,
  cover: '' as string, // raw (unproxied) large cover URL
  lyric: { lines: [] as LyricLine[], hasWords: false, credits: [] as string[], loading: false, error: '' },
  /** Raw lyric payload kept so display options can rebuild without refetching. */
  lyricRaw: null as LyricInfo | null,
  error: '',
})

export const current = computed<MusicInfo | null>(() => player.queue[player.index] ?? null)

/** Precise playback position for animation frames (timeupdate only fires ~4×/s). */
export function now(): number {
  // Before the stream is loaded (e.g. a restored queue), follow the saved position.
  if (!audio.src || audio.readyState === 0) return player.time
  return audio.currentTime || 0
}

let loadSeq = 0
let fails = 0
/**
 * Where to start a song once its stream loads (restored queue, a seek before the
 * link arrived, refetching an expired link). Tied to one song id: a bare number
 * leaked into whatever song was opened next, which then started mid-way.
 */
let pendingSeek: { id: string; t: number } | null = null
const setPendingSeek = (id: string, t: number) => (pendingSeek = t > 0 ? { id, t } : null)
const pendingSeekFor = (id: string) => (pendingSeek?.id === id ? pendingSeek.t : 0)
let loadedUrlFor = ''
let refetchedFor = ''
let cacheKeyFor = ''
let skipCacheFor = ''
/**
 * Which copy of the current song plays: after a failure, the same song from
 * another platform (`song.alts`). The next one is chosen by what has played
 * here lately, so after a region-blocked platform fails its other copies wait.
 */
let alt = { for: '', pick: null as MusicInfo | null, tried: new Set<string>(), searched: false }
function altOf(song: MusicInfo) {
  if (alt.for !== song.id) alt = { for: song.id, pick: null, tried: new Set([song.id]), searched: false }
  return alt
}
/** Moves to the untried copy most likely to play; false when none is left. */
function nextAlt(song: MusicInfo): boolean {
  const a = altOf(song)
  const next = byPlayable((song.alts ?? []).filter(x => !a.tried.has(x.id)))[0]
  if (!next) return false
  a.tried.add(next.id)
  a.pick = next
  return true
}
/** Like `nextAlt`, searching every platform once when the known copies run out. */
async function switchCopy(song: MusicInfo): Promise<boolean> {
  if (nextAlt(song)) return true
  const a = altOf(song)
  if (a.searched) return false
  a.searched = true
  await ensureAlts(song)
  return alt === a && nextAlt(song)
}
const history: number[] = []

audio.volume = settings.volume
watch(() => settings.volume, v => (audio.volume = Math.min(1, Math.max(0, v))))

audio.addEventListener('timeupdate', () => (player.time = audio.currentTime))
audio.addEventListener('durationchange', () => {
  if (Number.isFinite(audio.duration)) player.duration = audio.duration
})
audio.addEventListener('progress', () => {
  if (audio.buffered.length) player.buffered = audio.buffered.end(audio.buffered.length - 1)
})
audio.addEventListener('playing', () => {
  player.playing = true
  player.loading = false
  fails = 0
  refetchedFor = ''
  skipCacheFor = ''
})
audio.addEventListener('pause', () => (player.playing = false))
audio.addEventListener('waiting', () => (player.loading = true))
audio.addEventListener('canplay', () => (player.loading = false))
audio.addEventListener('ended', () => {
  if (settings.repeat === 'one') {
    audio.currentTime = 0
    void audio.play()
  } else next(true)
})
audio.addEventListener('error', () => {
  if (!audio.src || !current.value) return
  const code = audio.error?.code
  const linux = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent)
  const why =
    code === 4
      ? linux
        ? '格式不支持或链接已失效（Linux 播放 AAC/M4A 需安装 gstreamer1.0-libav）'
        : '格式不支持或链接已失效'
      : code === 2
        ? '网络错误'
        : '无法播放'
  const song = current.value
  // A cached file that will not play: drop it and stream the song instead.
  if (cacheKeyFor) {
    void api.audioCacheDrop(cacheKeyFor)
    cacheKeyFor = ''
    skipCacheFor = song.id
    loadedUrlFor = ''
    setPendingSeek(song.id, player.time > 1 ? player.time : 0)
    void load(player.index, true)
    return
  }
  if (song.source === 'local') return fail(`「${song.name}」${code === 4 ? '格式不支持' : '无法播放'}`)
  // A long pause can outlive a signed URL: refetch once at the same position.
  // `refetchedFor` stops a loop when the fresh link fails as well.
  if (player.time > 1 && loadedUrlFor === song.id && refetchedFor !== song.id) {
    refetchedFor = song.id
    loadedUrlFor = ''
    setPendingSeek(song.id, player.time)
    void load(player.index, true)
    return
  }
  // Then the same song on another platform, if one turns up.
  loadedUrlFor = ''
  const seq = loadSeq
  void switchCopy(song).then(ok => {
    // The user may have moved on while a search ran.
    if (seq !== loadSeq || current.value?.id !== song.id) return
    if (!ok) return fail(`「${song.name}」${why}`)
    setPendingSeek(song.id, player.time > 1 ? player.time : 0)
    void load(player.index, true)
  })
})

async function ensureAlts(song: MusicInfo): Promise<void> {
  try {
    const r = await searchAll(`${song.name} ${song.singer}`.trim(), 1, 20)
    // Search results are merged per song: the other platforms' copies sit in `alts`.
    const known = new Set((song.alts ?? []).map(a => a.id))
    const found = r.list.flatMap(s => [s, ...(s.alts ?? [])]).filter(s => !known.has(s.id))
    song.alts = [...(song.alts ?? []), ...pickAlts(song, found)]
  } catch {
    /* keep playing what we have */
  }
}

function fail(msg: string) {
  // Every copy failed: start from the song itself if it is tried again later.
  alt.for = ''
  player.loading = false
  player.playing = false
  player.error = msg
  toast(msg, 'error', 3600)
  fails++
  if (settings.autoSkip && player.queue.length > 1 && fails < Math.min(player.queue.length, 5)) {
    setTimeout(() => next(true), 1200)
  }
}

async function loadCover(song: MusicInfo, seq: number) {
  let url = song.meta.picUrl || ''
  try {
    if (!url) url = (await api.pic(song)) || ''
    if (url && song.source !== 'local') url = await api.resizePic(song.source, url, 800)
  } catch {
    /* keep whatever we have */
  }
  if (seq !== loadSeq) return
  if (url && !song.meta.picUrl) song.meta.picUrl = url
  player.cover = url
  updateMediaSession(song)
}

async function loadLyric(song: MusicInfo, seq: number) {
  player.lyric = { lines: [], hasWords: false, credits: [], loading: true, error: '' }
  player.lyricRaw = null
  try {
    const info = await api.lyric(song)
    if (seq !== loadSeq) return
    player.lyricRaw = info
    const { lines, hasWords, credits } = buildLyric(info)
    player.lyric = { lines, hasWords, credits, loading: false, error: lines.length ? '' : credits.length ? '纯音乐，请欣赏' : '暂无歌词' }
    void fillRoma(song)
  } catch (e) {
    if (seq !== loadSeq) return
    player.lyric = { lines: [], hasWords: false, credits: [], loading: false, error: '暂无歌词' }
  }
}

let romaRetriedFor = ''
/**
 * Only QQ ships romaji. When the playing copy comes from another platform (or
 * QQ's qrc payload happened to omit the roma block), borrow the romaji from
 * the same song's QQ copy — `song.alts` — instead of showing nothing. Matching
 * is by line time, since the two platforms' lyric timing differs slightly.
 */
async function fillRoma(song: MusicInfo | null = current.value): Promise<void> {
  if (!song || !settings.showRoma || player.lyric.lines.some(l => l.roma)) return
  const romaLines = (info: LyricInfo | null) =>
    info?.rlyric ? buildLyric(info).lines.filter(l => l.roma) : []
  let extra = romaLines(player.lyricRaw)
  if (!extra.length && song.source === 'tx' && romaRetriedFor !== song.id) {
    romaRetriedFor = song.id
    extra = romaLines(await api.lyric(song).catch(() => null))
  }
  if (!extra.length && song.source !== 'tx') {
    for (const alt of (song.alts ?? []).filter(a => a.source === 'tx')) {
      extra = romaLines(await api.lyric(alt).catch(() => null))
      if (extra.length) break
    }
  }
  if (!extra.length || current.value?.id !== song.id) return
  let j = 0
  for (const line of player.lyric.lines) {
    while (j < extra.length && extra[j].time < line.time - 0.4) j++
    if (j < extra.length && Math.abs(extra[j].time - line.time) <= 0.4 && !line.roma) {
      line.roma = extra[j].roma
      j++
    }
  }
}

watch(() => settings.showRoma, on => {
  if (on) void fillRoma()
})

/** Loads queue[index]; plays unless `autoplay` is false (used on restore). */
async function load(index: number, autoplay = true) {
  const song = player.queue[index]
  if (!song) return
  const seq = ++loadSeq
  const sameSong = player.index === index && loadedUrlFor === song.id
  player.index = index
  player.error = ''
  if (!sameSong) {
    player.time = pendingSeekFor(song.id)
    player.duration = parseInterval(song.interval)
    player.buffered = 0
    player.cover = song.meta.picUrl || ''
    player.via = ''
    player.fallback = false
    void loadCover(song, seq)
    void loadLyric(song, seq)
  }
  updateMediaSession(song)
  if (!autoplay) return
  player.loading = true
  audio.pause()
  try {
    let src: string | null
    if (song.source === 'local') {
      cacheKeyFor = ''
      player.quality = null
      player.via = ''
      player.fallback = false
      src = await localPlaySrc(await api.localSrc(song.meta.songId))
      if (seq !== loadSeq) return
    } else {
      const pick = altOf(song).pick ?? song
      const hit = skipCacheFor === song.id ? null : await api.audioCached(pick.id, settings.quality).catch(() => null)
      if (seq !== loadSeq) return
      src = hit ? await playSrc(hit) : null
      if (hit && src) {
        cacheKeyFor = hit.key
        player.quality = hit.quality
        player.via = hit.via ?? ''
        player.fallback = false
      } else {
        cacheKeyFor = ''
        // Streams straight from the source; the backend caches a copy meanwhile.
        const got = await api.musicUrl(pick, settings.quality).catch(e => {
          notePlayable(pick.source, false)
          throw e
        })
        notePlayable(pick.source, true)
        if (seq !== loadSeq) return
        player.quality = got.quality
        player.via = got.via ?? ''
        player.fallback = Boolean(got.fallback)
        src = got.url
      }
    }
    loadedUrlFor = song.id
    audio.src = src
    const t = pendingSeekFor(song.id)
    pendingSeek = null
    if (t) {
      // Skip it if another song was opened before this one's metadata arrived;
      // otherwise the listener would fire for that song instead.
      audio.addEventListener('loadedmetadata', () => seq === loadSeq && (audio.currentTime = t), { once: true })
    }
    await audio.play()
    addRecent(song)
  } catch (e) {
    if (seq !== loadSeq) return
    const msg = e instanceof Error ? e.message : String(e)
    const name = (e as DOMException)?.name
    if (name === 'NotAllowedError' || name === 'AbortError') {
      player.loading = false
      return
    }
    // An unplayable link also fires the audio 'error' event, which reports it in
    // Chinese and auto-skips; failing here too showed WebKit's English "The
    // operation is not supported." and skipped two songs at once.
    if (name === 'NotSupportedError') return
    if (song.source === 'local') return fail(`「${song.name}」${msg}`)
    const ok = await switchCopy(song)
    if (seq !== loadSeq) return
    if (!ok) return fail(msg)
    setPendingSeek(song.id, player.time > 1 ? player.time : 0)
    void load(player.index, true)
  }
}

/** Menu-bar / tray actions while the window is hidden. */
export function bindTray() {
  if (!isTauri) return
  void import('@tauri-apps/api/event').then(({ listen }) => {
    void listen<string>('tray', e => {
      if (e.payload === 'play-pause') toggle()
      else if (e.payload === 'next') next()
      else if (e.payload === 'prev') prev()
    })
  })
}

/** Copies a song's edited info onto another copy of it. */
export function applyInfo(s: MusicInfo, u: MusicInfo) {
  s.name = u.name
  s.singer = u.singer
  s.interval = u.interval ?? s.interval
  s.meta = { ...s.meta, albumName: u.meta.albumName }
}

/**
 * After a local file's tags were edited: updates the queue's copies, and
 * reloads the open song, whose bytes the edit moved.
 */
export function patchSong(updated: MusicInfo) {
  for (const s of player.queue) if (s.id === updated.id) applyInfo(s, updated)
  const cur = current.value
  if (cur?.id !== updated.id) return
  updateMediaSession(cur)
  if (loadedUrlFor !== cur.id) return
  if (player.playing) {
    setPendingSeek(cur.id, audio.currentTime)
    void load(player.index, true)
  } else {
    // The next play reloads it from the current position.
    loadedUrlFor = ''
  }
}

export function playList(list: MusicInfo[], start = 0) {
  if (!list.length) return
  player.queue = list.slice()
  history.length = 0
  if (settings.shuffle && start < 0) start = Math.floor(Math.random() * list.length)
  void load(Math.max(0, start))
}

export function shufflePlay(list: MusicInfo[]) {
  settings.shuffle = true
  playList(list, Math.floor(Math.random() * list.length))
}

/** Plays a song now: inserted after the current one, or jumped to when already queued. */
export function playSong(song: MusicInfo) {
  const i = player.queue.findIndex(s => s.id === song.id)
  if (i >= 0) return void load(i)
  player.queue.splice(player.index + 1, 0, song)
  void load(player.index + 1)
}

export function playNext(song: MusicInfo) {
  const i = player.queue.findIndex(s => s.id === song.id)
  if (i >= 0 && i !== player.index) {
    player.queue.splice(i, 1)
    if (i < player.index) player.index--
  } else if (i === player.index) return
  player.queue.splice(player.index + 1, 0, song)
  toast(`「${song.name}」将在下一首播放`)
}

export function addToQueue(songs: MusicInfo[]) {
  const have = new Set(player.queue.map(s => s.id))
  const fresh = songs.filter(s => !have.has(s.id))
  player.queue.push(...fresh)
  if (player.index < 0 && fresh.length) player.index = 0
  toast(`已添加 ${fresh.length} 首到待播清单`)
}

export function removeFromQueue(i: number) {
  if (i === player.index) return
  player.queue.splice(i, 1)
  if (i < player.index) player.index--
}

/** Reorders songs after the current one (indices relative to the upcoming tail). */
export function moveUpcoming(from: number, to: number) {
  const start = player.index + 1
  const tail = player.queue.slice(start)
  if (from < 0 || from >= tail.length || to < 0 || to > tail.length) return
  const [song] = tail.splice(from, 1)
  tail.splice(to > from ? to - 1 : to, 0, song)
  player.queue.splice(start, tail.length, ...tail)
}

export function clearQueue() {
  const cur = current.value
  player.queue = cur ? [cur] : []
  player.index = cur ? 0 : -1
}

export function toggle() {
  if (!current.value) return
  if (player.playing) return audio.pause()
  if (loadedUrlFor === current.value.id && audio.src) {
    void audio.play().catch(() => load(player.index))
  } else {
    setPendingSeek(current.value.id, player.time > 1 ? player.time : 0)
    void load(player.index)
  }
}

export function next(auto = false) {
  const n = player.queue.length
  if (!n) return
  let i: number
  if (settings.shuffle && n > 1) {
    do i = Math.floor(Math.random() * n)
    while (i === player.index)
  } else {
    i = player.index + 1
    if (i >= n) {
      if (auto && settings.repeat === 'off') {
        player.playing = false
        return
      }
      i = 0
    }
  }
  history.push(player.index)
  void load(i)
}

export function prev() {
  if (audio.currentTime > 3) {
    audio.currentTime = 0
    return
  }
  const n = player.queue.length
  if (!n) return
  const back = settings.shuffle ? history.pop() : undefined
  void load(back ?? (player.index - 1 + n) % n)
}

export function seek(t: number) {
  if (!current.value) return
  t = Math.max(0, Math.min(t, player.duration || t))
  player.time = t
  if (loadedUrlFor === current.value.id && audio.src) audio.currentTime = t
  else setPendingSeek(current.value.id, t)
}

export function toggleShuffle() {
  settings.shuffle = !settings.shuffle
}

export function cycleRepeat() {
  settings.repeat = settings.repeat === 'all' ? 'one' : settings.repeat === 'one' ? 'off' : 'all'
}

function updateMediaSession(song: MusicInfo) {
  if (!('mediaSession' in navigator)) return
  try {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: song.name,
      artist: song.singer,
      album: song.meta.albumName,
      artwork: player.cover ? [{ src: img(player.cover), sizes: '800x800' }] : [],
    })
  } catch {
    /* unsupported */
  }
}

if ('mediaSession' in navigator) {
  const ms = navigator.mediaSession
  const set = (a: MediaSessionAction, h: MediaSessionActionHandler) => {
    try {
      ms.setActionHandler(a, h)
    } catch {
      /* unsupported action */
    }
  }
  set('play', () => toggle())
  set('pause', () => audio.pause())
  set('nexttrack', () => next())
  set('previoustrack', () => prev())
  set('seekto', d => d.seekTime != null && seek(d.seekTime))
}

// ---- persistence -------------------------------------------------------------
let restored = false
export async function restoreQueue() {
  try {
    const q = await api.storeGet<{ queue: MusicInfo[]; index: number; time: number }>('queue')
    if (q?.queue?.length) {
      player.queue = q.queue
      const i = Math.min(Math.max(q.index, 0), q.queue.length - 1)
      setPendingSeek(q.queue[i].id, q.time || 0)
      await load(i, false)
      player.time = q.time || 0
    }
  } catch (e) {
    console.warn('queue', e)
  }
  restored = true
}
const saveQueue = debounce(() => {
  if (!restored) return
  api.storeSet('queue', { queue: player.queue, index: player.index, time: player.time }).catch(() => {})
}, 1500)
// A string key so the watcher only fires when one of these actually changes,
// not on every timeupdate (which would keep resetting the debounce).
watch(() => `${player.queue.length}:${player.index}:${Math.floor(player.time / 5)}`, saveQueue)

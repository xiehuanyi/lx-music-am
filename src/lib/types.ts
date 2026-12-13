// Mirrors crates/lx-core/src/models.rs (LX Music v2 shapes).
export type Source = 'kw' | 'kg' | 'tx' | 'wy' | 'mg'
/** Where a song comes from: a platform, or a file in the local music folders
 *  (then `meta.songId` is its absolute path). */
export type SongSource = Source | 'local'
export type Quality = '128k' | '320k' | 'flac' | 'flac24bit'

export interface QualityInfo { type: Quality; size: string | null; hash?: string }

export interface MusicMeta {
  songId: string
  albumName: string
  picUrl?: string | null
  qualitys: QualityInfo[]
  _qualitys: Partial<Record<Quality, { size: string | null; hash?: string }>>
  albumId?: string
  hash?: string
  albumAudioId?: string
  strMediaMid?: string
  id?: number
  albumMid?: string
  copyrightId?: string
  lrcUrl?: string
  mrcUrl?: string
  trcUrl?: string
}

export interface MusicInfo {
  id: string
  name: string
  singer: string
  source: SongSource
  interval: string | null
  meta: MusicMeta
  /** Other platforms' copies of the same song, used if this one will not play. */
  alts?: MusicInfo[]
}

export interface SearchResult { list: MusicInfo[]; allPage: number; total: number; limit: number; source: Source }
export interface LyricInfo { lyric: string; tlyric?: string | null; rlyric?: string | null; lxlyric?: string | null }
export interface BoardItem { id: string; name: string; bangid: string; pic?: string | null }
export interface BoardListResult { list: MusicInfo[]; total: number; limit: number; page: number; source: Source }
export interface SongListSort { id: string; name: string }
export interface Tag { id: string; name: string }
export interface TagsResult { hotTag: Tag[]; tags: { name: string; list: Tag[] }[]; source: Source }
export interface SongListItem {
  id: string; name: string; img: string; author: string; playCount: string
  desc?: string | null; total?: number | null; time?: string | null; source: Source
}
export interface SongListPage { list: SongListItem[]; total: number; page: number; limit: number; source: Source }
export interface SongListDetail {
  list: MusicInfo[]; page: number; limit: number; total: number; source: Source
  info: { name: string; img: string; desc?: string | null; author: string; playCount: string }
}

export interface UserApiInfo { id: string; name: string; description: string; version: string; author: string; homepage: string }
export interface ScriptStatus {
  id: string
  status: 'none' | 'ok' | 'error' | string
  message: string | null
  ok: number
  fail: number
}
export interface UserApiStatus {
  activeId: string | null
  status: 'none' | 'loading' | 'ok' | 'error'
  message: string | null
  sources: { sources: Partial<Record<Source | 'local', { type: string; actions: string[]; qualitys: Quality[] }>> } | null
  alert: { log: string; updateUrl?: string | null } | null
  logs: { level: string; message: string }[]
  scripts: ScriptStatus[]
}

export interface UserList {
  id: string
  name: string
  createdAt: number
  list: MusicInfo[]
  /** Set when the list was saved from an online playlist, so it can be re-synced. */
  origin?: { source: Source; id: string }
}

// ---- Music downloads (Rust side: download.rs) ----
export type DownloadFileName = 'name-singer' | 'singer-name' | 'name'
export interface DownloadOptions {
  /** Empty means the platform default folder (Music/洛雪音乐). */
  dir: string
  fileName: DownloadFileName
  quality: Quality
  /** 1-6 concurrent songs. */
  parallel: number
  skipExisting: boolean
  /** Fall back to other platforms / sources when the preferred one fails. */
  useOtherSource: boolean
  saveLyric: boolean
  embedPic: boolean
  embedLyric: boolean
}
export type DownloadState = 'waiting' | 'running' | 'done' | 'error' | 'skipped'
export interface DownloadTask {
  id: string
  name: string
  singer: string
  source: SongSource
  quality: Quality
  state: DownloadState
  path: string | null
  error: string | null
  /** Bytes written / total bytes when known (0 when unknown). */
  done: number
  total: number
}

export const SOURCE_NAMES: Record<SongSource, string> = {
  kw: '酷我', kg: '酷狗', tx: 'QQ音乐', wy: '网易云', mg: '咪咕', local: '本地',
}
export const SOURCES: Source[] = ['kw', 'kg', 'tx', 'wy', 'mg']
export const QUALITY_NAMES: Record<Quality, string> = {
  '128k': '标准 128k', '320k': '高品质 320k', flac: '无损 FLAC', flac24bit: 'Hi-Res 24bit',
}

// ---- Bilibili downloads (bili-dl) ----
export interface BiliSearchItem {
  bvid: string
  title: string
  author: string
  pic: string
  /** Seconds. */
  duration: number
  play: number
}
export interface BiliSearchPage {
  items: BiliSearchItem[]
  page: number
  pages: number
  total: number
}
export interface BiliPage {
  cid: number
  page: number
  part: string
  duration: number
}
export interface BiliVideo {
  bvid: string
  aid: number
  title: string
  owner: string
  pic: string
  duration: number
  pages: BiliPage[]
}
export type BiliFind =
  | { kind: 'video'; video: BiliVideo; page: number | null }
  | { kind: 'search'; keyword: string; result: BiliSearchPage }
export interface BiliTask {
  id: string
  bvid: string
  page: number
  title: string
  owner: string
  pic: string
  state: 'queued' | 'running' | 'done' | 'error'
  done: number
  total: number | null
  path: string | null
  quality: string | null
  existed: boolean
  error: string | null
  tagError: string | null
}

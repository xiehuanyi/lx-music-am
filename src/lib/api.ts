import { invoke } from '@tauri-apps/api/core'
import type {
  BoardItem, BoardListResult, LyricInfo, MusicInfo, Quality, SearchResult, Source, SongListDetail,
  SongListPage, SongListSort, TagsResult, UserApiInfo, UserApiStatus,
} from './types'

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const BRIDGE = (import.meta.env.VITE_BRIDGE as string | undefined) ?? 'http://127.0.0.1:1431'
const ua = typeof navigator !== 'undefined' ? navigator.userAgent : ''
export type Platform = 'mac' | 'windows' | 'linux'
// In a plain browser (dev bridge) `?platform=windows|mac|linux` previews another OS's window chrome.
const forced = !isTauri && typeof location !== 'undefined' ? new URLSearchParams(location.search).get('platform') : null
export const platform: Platform =
  forced === 'mac' || forced === 'windows' || forced === 'linux'
    ? forced
    : /Mac OS X|Macintosh/.test(ua)
      ? 'mac'
      : /Windows/.test(ua)
        ? 'windows'
        : 'linux'
export const isMac = platform === 'mac'
/** macOS draws its own traffic lights (Overlay title bar); we only draw them elsewhere. */
export const nativeLights = isMac && isTauri
const httpSchemes = /Windows|Android/.test(ua)

/** Calls `lx_service::Service::call` through Tauri, or the dev bridge in a plain browser. */
export async function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (isTauri) return invoke<T>('call', { cmd, args })
  const r = await fetch(BRIDGE + '/call', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ cmd, args }),
  })
  const j = await r.json()
  if (!j.ok) throw new Error(j.error)
  return j.data as T
}

/** True for http(s) links; custom source `homepage` fields are often free text. */
export function isWebUrl(s?: string | null): s is string {
  return !!s && /^https?:\/\/\S+$/i.test(s.trim())
}

/** Opens a link in the system browser (Tauri blocks `target="_blank"` windows). */
export async function openExternal(url: string) {
  if (isTauri) await invoke('open_url', { url })
  else window.open(url, '_blank', 'noopener')
}

/**
 * Cover URL routed through the Rust cache (CORS enabled). With `source` and `px`
 * the platform's CDN is asked for that size first.
 */
export function img(url?: string | null, source?: string, px?: number): string {
  if (!url) return ''
  let q = '?u=' + encodeURIComponent(url)
  if (source && px) q += `&s=${source}&px=${px}`
  if (!isTauri) return `${BRIDGE}/img${q}`
  return (httpSchemes ? 'http://lximg.localhost/' : 'lximg://localhost/') + q
}

export const api = {
  search: (source: Source, keyword: string, page = 1, limit = 30) => call<SearchResult>('search', { source, keyword, page, limit }),
  tipSearch: (source: Source, keyword: string) => call<string[]>('tipSearch', { source, keyword }),
  hotSearch: (source: Source) => call<string[]>('hotSearch', { source }),
  lyric: (info: MusicInfo) => call<LyricInfo>('lyric', { info }),
  pic: (info: MusicInfo) => call<string | null>('pic', { info }),
  resizePic: (source: Source, url: string, px = 600) => call<string>('resizePic', { source, url, px }),
  leaderboards: (source: Source) => call<BoardItem[]>('leaderboards', { source }),
  leaderboardList: (source: Source, bangid: string, page = 1) => call<BoardListResult>('leaderboardList', { source, bangid, page }),
  songlistSorts: (source: Source) => call<SongListSort[]>('songlistSorts', { source }),
  songlistTags: (source: Source) => call<TagsResult>('songlistTags', { source }),
  songlistList: (source: Source, sortId: string, tagId: string, page = 1) => call<SongListPage>('songlistList', { source, sortId, tagId, page }),
  songlistDetail: (source: Source, id: string, page = 1) => call<SongListDetail>('songlistDetail', { source, id, page }),
  musicUrl: (info: MusicInfo, quality: Quality) => call<{ url: string; quality: Quality }>('musicUrl', { info, quality }),
  userApiList: () => call<UserApiInfo[]>('userApiList'),
  userApiStatus: () => call<UserApiStatus>('userApiStatus'),
  userApiImport: (script: string) => call<UserApiInfo>('userApiImport', { script }),
  userApiImportUrl: (url: string) => call<UserApiInfo>('userApiImportUrl', { url }),
  userApiRemove: (id: string) => call<UserApiInfo[]>('userApiRemove', { id }),
  userApiActivate: (id: string | null) => call<UserApiStatus>('userApiActivate', { id }),
  storeGet: <T>(key: string) => call<T | null>('storeGet', { key }),
  storeSet: (key: string, value: unknown) => call<boolean>('storeSet', { key, value }),
}

/** Tiny in-memory cache for browse pages so going back is instant. */
const memo = new Map<string, { t: number; v: Promise<unknown> }>()
export function cached<T>(key: string, fn: () => Promise<T>, ttlMs = 10 * 60_000): Promise<T> {
  const hit = memo.get(key)
  if (hit && Date.now() - hit.t < ttlMs) return hit.v as Promise<T>
  const v = fn()
  memo.set(key, { t: Date.now(), v })
  v.catch(() => memo.delete(key))
  return v
}

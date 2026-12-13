import { reactive, watch } from 'vue'
import { api } from '../lib/api'
import type { MusicInfo, UserList } from '../lib/types'
import { debounce, uid } from '../lib/format'

export interface Library {
  liked: UserList
  playlists: UserList[]
  recent: MusicInfo[]
}

export const library = reactive<Library>({
  liked: { id: 'love', name: '我喜欢的音乐', createdAt: Date.now(), list: [] },
  playlists: [],
  recent: [],
})

let loaded = false
export async function loadLibrary() {
  try {
    const saved = await api.storeGet<Library>('library')
    if (saved) Object.assign(library, saved)
    mergeDuplicatePlaylists()
  } catch (e) {
    console.warn('library', e)
  }
  loaded = true
}

/// Earlier builds pushed a fresh playlist on every 收藏 click, so identical names
/// may have piled up in existing data. Fold them into the first copy once, on
/// load, keeping the union of their songs in order.
function mergeDuplicatePlaylists() {
  const merged: UserList[] = []
  for (const list of library.playlists) {
    const first = merged.find(l => l.name === list.name)
    if (!first) {
      merged.push(list)
      continue
    }
    const seen = new Set(first.list.map(s => s.id))
    for (const song of list.list) {
      if (!seen.has(song.id)) {
        seen.add(song.id)
        first.list.push(song)
      }
    }
  }
  if (merged.length !== library.playlists.length) library.playlists = merged
}
const save = debounce(() => {
  if (loaded) api.storeSet('library', library).catch(() => {})
}, 600)
watch(library, save, { deep: true })

const likedIds = () => new Set(library.liked.list.map(s => s.id))
let likedCache: Set<string> | null = null
watch(() => library.liked.list.length, () => (likedCache = null))

export function isLiked(song: MusicInfo | null | undefined): boolean {
  if (!song) return false
  likedCache ??= likedIds()
  return likedCache.has(song.id)
}

export function toggleLike(song: MusicInfo) {
  const i = library.liked.list.findIndex(s => s.id === song.id)
  if (i >= 0) library.liked.list.splice(i, 1)
  else library.liked.list.unshift(song)
  likedCache = null
}

export function addRecent(song: MusicInfo) {
  library.recent = [song, ...library.recent.filter(s => s.id !== song.id)].slice(0, 200)
}

export function createPlaylist(name: string, songs: MusicInfo[] = [], origin?: UserList['origin']): UserList {
  const trimmed = name.trim() || '新建歌单'
  const existing = library.playlists.find(p => p.name === trimmed)
  if (existing) {
    addToList(existing.id, songs)
    if (origin) existing.origin = origin
    return existing
  }
  const l: UserList = { id: 'ul_' + uid(), name: trimmed, createdAt: Date.now(), list: [], origin }
  library.playlists.push(l)
  addToList(l.id, songs)
  return library.playlists[library.playlists.length - 1]
}

export function findList(id: string): UserList | undefined {
  if (id === 'love') return library.liked
  return library.playlists.find(l => l.id === id)
}

export function addToList(id: string, songs: MusicInfo[]): number {
  const l = findList(id)
  if (!l) return 0
  const have = new Set(l.list.map(s => s.id))
  const fresh = songs.filter(s => !have.has(s.id))
  l.list.push(...fresh)
  return fresh.length
}

export function removeFromList(id: string, songIds: string[]) {
  const l = findList(id)
  if (!l) return
  const drop = new Set(songIds)
  l.list = l.list.filter(s => !drop.has(s.id))
}

export function deletePlaylist(id: string) {
  library.playlists = library.playlists.filter(l => l.id !== id)
}

export function renamePlaylist(id: string, name: string) {
  const l = findList(id)
  if (l && name.trim()) l.name = name.trim()
}

/** Reorders a song inside a list; `to` is the insertion slot (0..length). */
export function moveInList(id: string, from: number, to: number) {
  const l = findList(id)
  if (!l || from === to) return
  if (from < 0 || from >= l.list.length) return
  const [song] = l.list.splice(from, 1)
  l.list.splice(to > from ? to - 1 : to, 0, song)
}

/** Reorders the playlist column; `to` is the insertion slot (0..length). */
export function movePlaylist(from: number, to: number) {
  const arr = library.playlists
  if (from === to || from < 0 || from >= arr.length) return
  const [list] = arr.splice(from, 1)
  arr.splice(to > from ? to - 1 : to, 0, list)
}

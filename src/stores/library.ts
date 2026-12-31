import { reactive, watch } from 'vue'
import { api } from '../lib/api'
import type { LxBackup, MusicInfo, UserList } from '../lib/types'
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
  } catch (e) {
    console.warn('library', e)
  }
  loaded = true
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

export function createPlaylist(name: string, songs: MusicInfo[] = []): UserList {
  const l: UserList = { id: 'ul_' + uid(), name: name.trim() || '新建播放列表', createdAt: Date.now(), list: [] }
  library.playlists.push(l)
  addToList(l.id, songs)
  return library.playlists[library.playlists.length - 1]
}

/**
 * Adds the playlists of an LX Music backup; LX's favourites go into 我喜欢的音乐.
 * A list that was imported before gets its new songs instead of a second copy.
 * Returns how many songs were new.
 */
export function importLxLists(lists: LxBackup['lists']): number {
  let added = 0
  for (const l of lists) {
    // LX ids can hold a whole playlist URL; ours end up in a route.
    const id = l.id === 'love' ? 'love' : 'lx_' + l.id.replace(/[^\w-]/g, '_')
    if (!findList(id)) library.playlists.push({ id, name: l.name, createdAt: Date.now(), list: [] })
    added += addToList(id, l.songs)
  }
  return added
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

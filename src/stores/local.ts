import { reactive } from 'vue'
import { api, pickFolder } from '../lib/api'
import type { MusicInfo } from '../lib/types'
import { library } from './library'
import { applyInfo, patchSong } from './player'
import { toast } from './ui'

/** Local music: the added folders and what a scan of them found. */
export const local = reactive({
  dirs: [] as string[],
  songs: [] as MusicInfo[],
  scanning: false,
  scanned: false,
  error: '',
})

export async function scanLocal() {
  if (local.scanning) return
  local.scanning = true
  local.error = ''
  try {
    local.dirs = await api.localDirs()
    local.songs = local.dirs.length ? await api.localScan() : []
    local.scanned = true
  } catch (e) {
    local.error = e instanceof Error ? e.message : String(e)
  } finally {
    local.scanning = false
  }
}

export async function addLocalDir() {
  try {
    const dir = await pickFolder()
    if (!dir) return
    local.dirs = await api.localAddDir(dir)
    await scanLocal()
    toast(`已添加文件夹，共 ${local.songs.length} 首`)
  } catch (e) {
    toast(e instanceof Error ? e.message : String(e), 'error', 4000)
  }
}

export async function removeLocalDir(dir: string) {
  try {
    local.dirs = await api.localRemoveDir(dir)
    await scanLocal()
  } catch (e) {
    toast(e instanceof Error ? e.message : String(e), 'error', 4000)
  }
}

/** Writes new title / artist / album into a local file and updates every copy of the song. */
export async function editLocalSong(song: MusicInfo, name: string, singer: string, album: string): Promise<MusicInfo> {
  const updated = await api.localEditTags(song.meta.songId, name, singer, album)
  const lists = [local.songs, library.liked.list, library.recent, ...library.playlists.map(l => l.list)]
  for (const list of lists) for (const s of list) if (s.id === updated.id) applyInfo(s, updated)
  patchSong(updated)
  return updated
}

/** Moves local files to the recycle bin, then drops them from the scan and every list. */
export async function deleteLocalSongs(songs: MusicInfo[]) {
  if (!songs.length) return
  await api.localDelete(songs.map(s => s.meta.songId))
  const ids = new Set(songs.map(s => s.id))
  local.songs = local.songs.filter(s => !ids.has(s.id))
  const lists = [library.liked.list, library.recent, ...library.playlists.map(l => l.list)]
  for (const list of lists) {
    const keep = list.filter(s => !ids.has(s.id))
    if (keep.length !== list.length) list.splice(0, list.length, ...keep)
  }
  toast(`已删除 ${songs.length} 首本地歌曲（已移到回收站）`)
}

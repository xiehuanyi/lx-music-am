import { api } from './api'
import type { MusicInfo } from './types'
import { addToList, createPlaylist, findList, isLiked, library, toggleLike } from '../stores/library'
import { scanLocal } from '../stores/local'
import { toast } from '../stores/ui'

export const AUDIO_RE = /\.(mp3|m4a|flac|wav|ogg|opus|aac|aiff|aif)$/i

export function isAudioPath(path: string) {
  return AUDIO_RE.test(path)
}

function baseName(path: string) {
  const parts = path.split(/[\\/]/).filter(Boolean)
  return parts.pop() || '导入的音乐'
}

function importedList(): ReturnType<typeof findList> {
  return library.playlists.find(l => l.name === '导入的音乐')
}

/**
 * Imports files or folders dropped on the window. Folders become their own
 * playlists; loose files go into `into` (or the shared 导入的音乐 playlist).
 * The Rust side copies files into the local music folder, so the library keeps
 * working if the original folder is moved or deleted.
 */
export async function importAudioFiles(paths: string[], into?: string | null): Promise<void> {
  if (!paths.length) return
  const dirs = paths.filter(p => !isAudioPath(p))
  const files = paths.filter(isAudioPath)
  let total = 0

  try {
    if (into) {
      const songs = await api.localImport(paths)
      if (!songs.length) {
        toast('没有找到可导入的音频文件', 'error', 4000)
        return
      }
      const liked = into === 'love'
      const n = liked ? songs.filter(s => !isLiked(s)).length : addToList(into, songs)
      const name = liked ? '我喜欢的音乐' : (findList(into)?.name ?? '歌单')
      if (liked) songs.filter(s => !isLiked(s)).forEach(s => toggleLike(s))
      toast(n ? `已添加 ${n} 首到「${name}」` : `「${name}」里已经有这些歌了`)
      total += n
    } else {
      for (const dir of dirs) {
        const songs = await api.localImport([dir])
        if (!songs.length) {
          toast(`「${baseName(dir)}」里没有找到音频文件`, 'error', 4000)
          continue
        }
        createPlaylist(baseName(dir), songs)
        total += songs.length
      }
      if (files.length) {
        const songs = await api.localImport(files)
        if (songs.length) {
          const existing = importedList()
          if (existing) addToList(existing.id, songs)
          else createPlaylist('导入的音乐', songs)
          total += songs.length
        }
      }
      if (dirs.length) toast(`已导入 ${total} 首，文件夹已变成歌单`)
    }
    if (total) await scanLocal()
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 5000)
  }
}

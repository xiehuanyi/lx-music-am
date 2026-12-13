import { reactive } from 'vue'
import { api } from '../lib/api'
import type { DownloadTask, MusicInfo } from '../lib/types'
import { settings } from './settings'
import { toast } from './ui'

export const downloadState = reactive({ tasks: [] as DownloadTask[], loaded: false })

let timer: ReturnType<typeof setInterval> | null = null

export function activeDownloads() {
  return downloadState.tasks.filter(t => t.state === 'waiting' || t.state === 'running').length
}

function stopPolling() {
  if (timer) {
    clearInterval(timer)
    timer = null
  }
}

function ensurePolling() {
  if (timer) return
  timer = setInterval(async () => {
    await refreshDownloads()
    if (!activeDownloads()) stopPolling()
  }, 900)
}

export async function refreshDownloads() {
  try {
    downloadState.tasks = await api.downloadTasks()
    downloadState.loaded = true
  } catch {
    /* bridge preview without Rust */
  }
  if (activeDownloads()) ensurePolling()
}

export async function enqueueDownloads(songs: MusicInfo[]) {
  if (!songs.length) return { enqueued: 0, skipped: 0 }
  try {
    const r = await api.downloadSongs(songs, {
      dir: settings.downloadPath,
      fileName: settings.downloadFileName,
      quality: settings.downloadQuality,
      parallel: settings.downloadParallel,
      skipExisting: settings.downloadSkipExisting,
      useOtherSource: settings.downloadOtherSource,
      saveLyric: settings.downloadSaveLyric,
      embedPic: settings.downloadEmbedPic,
      embedLyric: settings.downloadEmbedLyric,
    })
    await refreshDownloads()
    if (r.enqueued) toast(`已加入下载队列：${r.enqueued} 首${r.skipped ? `，跳过 ${r.skipped} 首已存在` : ''}`)
    else toast(r.skipped ? '这些歌曲已经下载过或在队列中' : '没有可下载的歌曲')
    return r
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
    return { enqueued: 0, skipped: 0 }
  }
}

export async function clearDownloads() {
  try {
    downloadState.tasks = await api.downloadClear()
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
  }
  stopPolling()
}

export async function openDownloadFolder() {
  const dir = settings.downloadPath || (await api.downloadDefaultDir())
  await api.openPath(dir)
}

void refreshDownloads()

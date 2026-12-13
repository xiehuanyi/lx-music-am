import type { Router } from 'vue-router'
import type { MusicInfo } from '../lib/types'
import { api } from '../lib/api'
import { addToList, createPlaylist, isLiked, library, removeFromList, toggleLike } from './library'
import { enqueueDownloads } from './download'
import { addToQueue, playNext, playSong } from './player'
import { confirmDialog, openMenu, promptDialog, toast, ui, type MenuItem } from './ui'
import { deleteLocalSongs } from './local'

/** Right-click / "…" menu for one or more songs. */
export function songMenu(
  e: MouseEvent,
  songs: MusicInfo[],
  opts: { router?: Router; listId?: string; extra?: MenuItem[] } = {},
) {
  if (!songs.length) return
  const one = songs.length === 1 ? songs[0] : null
  const liked = one ? isLiked(one) : false
  const items: MenuItem[] = []
  if (one) {
    items.push({ label: '播放', action: () => playSong(one) })
    items.push({ label: '下一首播放', action: () => playNext(one) })
  }
  items.push({ label: '添加到待播清单', action: () => addToQueue(songs) })
  const online = songs.filter(s => s.source !== 'local')
  if (online.length) items.push({ label: online.length > 1 ? `下载 ${online.length} 首` : '下载', action: () => void enqueueDownloads(online) })
  items.push({ divider: true, label: '' })
  if (one) items.push({ label: liked ? '取消喜欢' : '喜欢', action: () => toggleLike(one) })
  items.push({
    label: '添加到歌单',
    children: [
      {
        label: '新建歌单…',
        action: async () => {
          const fallback = one ? one.name : `新建歌单 ${library.playlists.length + 1}`
          const name = await promptDialog({ title: '新建歌单', value: fallback, placeholder: '给歌单起个名字', okLabel: '创建' })
          if (name === null) return
          const l = createPlaylist(name || fallback, songs)
          toast(`已创建「${l.name}」`)
        },
      },
      ...(library.playlists.length ? [{ divider: true, label: '' }] : []),
      ...library.playlists.map(l => ({
        label: l.name,
        action: () => {
          const n = addToList(l.id, songs)
          toast(n ? `已添加到「${l.name}」` : '歌曲已在歌单里')
        },
      })),
    ],
  })
  if (opts.listId) {
    items.push({ label: '从这个歌单移除', danger: true, action: () => removeFromList(opts.listId!, songs.map(s => s.id)) })
  }
  if (one && opts.router) {
    items.push({ divider: true, label: '' })
    items.push({ label: `搜索「${one.singer.split('、')[0]}」`, action: () => opts.router!.push({ path: '/search', query: { q: one.singer.split('、')[0] } }) })
    if (one.meta.albumName) items.push({ label: `搜索专辑「${one.meta.albumName}」`, action: () => opts.router!.push({ path: '/search', query: { q: one.meta.albumName } }) })
  }
  if (one?.source === 'local') {
    items.push({ divider: true, label: '' })
    items.push({ label: '编辑信息…', action: () => (ui.editSong = one) })
    items.push({
      label: '在文件夹中显示',
      action: () => {
        void api.openPath(one.meta.songId, true).catch(err => toast(err instanceof Error ? err.message : String(err), 'error', 4000))
      },
    })
  }
  const localSongs = songs.filter(s => s.source === 'local')
  if (localSongs.length) {
    if (one?.source !== 'local') items.push({ divider: true, label: '' })
    items.push({
      label: localSongs.length > 1 ? `删除本地文件（${localSongs.length} 首）` : '删除本地文件',
      danger: true,
      action: async () => {
        const ok = await confirmDialog(
          localSongs.length > 1 ? `确定把 ${localSongs.length} 首本地歌曲移到回收站？` : `确定把《${localSongs[0].name}》移到回收站？`,
          { okLabel: '删除', danger: true },
        )
        if (!ok) return
        try {
          await deleteLocalSongs(localSongs)
        } catch (err) {
          toast(err instanceof Error ? err.message : String(err), 'error', 4000)
        }
      },
    })
  }
  if (one) {
    items.push({
      label: '复制歌名',
      action: () => {
        void navigator.clipboard?.writeText(`${one.name} - ${one.singer}`)
        toast('已复制')
      },
    })
  }
  if (opts.extra?.length) items.push({ divider: true, label: '' }, ...opts.extra)
  openMenu(e, items)
}

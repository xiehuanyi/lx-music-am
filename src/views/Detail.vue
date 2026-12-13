<script setup lang="ts">
// One page for charts, online playlists and local lists (liked / recent / user playlists).
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, cached, pickFolder } from '../lib/api'
import { fetchWholeList } from '../lib/importList'
import type { MusicInfo, Source } from '../lib/types'
import { SOURCE_NAMES } from '../lib/types'
import { addToList, createPlaylist, deletePlaylist, findList, library, moveInList, renamePlaylist } from '../stores/library'
import { enqueueDownloads } from '../stores/download'
import { playList, shufflePlay, addToQueue } from '../stores/player'
import { confirmDialog, openMenu, toast } from '../stores/ui'
import Cover from '../components/Cover.vue'
import Icon from '../components/Icon.vue'
import SongTable from '../components/SongTable.vue'

const props = defineProps<{ kind: 'chart' | 'playlist' | 'liked' | 'recent' | 'list'; source?: Source; bangid?: string; id?: string }>()
const route = useRoute()
const router = useRouter()

const online = ref<{ name: string; img: string; author: string; desc: string; meta: string; list: MusicInfo[] }>({
  name: '', img: '', author: '', desc: '', meta: '', list: [],
})
const total = ref(0)
const page = ref(0)
const loading = ref(false)
const error = ref('')
const descOpen = ref(false)
const renaming = ref(false)
const nameInput = ref<HTMLInputElement>()
const newName = ref('')
const sentinel = ref<HTMLElement>()
let seq = 0

const local = computed(() => {
  if (props.kind === 'liked') return library.liked
  if (props.kind === 'list' && props.id) return findList(props.id) ?? null
  if (props.kind === 'recent') return { id: 'recent', name: '最近播放', createdAt: 0, list: library.recent }
  return null
})
const songs = computed(() => (local.value ? local.value.list : online.value.list))
const title = computed(() => (local.value ? local.value.name : online.value.name))
const art = computed(() => {
  if (!local.value) return online.value.img || songs.value.find(s => s.meta.picUrl)?.meta.picUrl || ''
  return ''
})
const mosaic = computed(() => (local.value ? songs.value.filter(s => s.meta.picUrl).slice(0, 4) : []))
const kindLabel = computed(() => ({ chart: '排行榜', playlist: '歌单', liked: '资料库', recent: '资料库', list: '歌单' })[props.kind])
const subtitle = computed(() => {
  if (props.kind === 'chart') return SOURCE_NAMES[props.source!]
  if (props.kind === 'playlist') return online.value.author
  return '我的资料库'
})
const metaLine = computed(() => {
  const parts = [kindLabel.value]
  if (props.source && !local.value) parts.push(SOURCE_NAMES[props.source])
  if (online.value.meta && !local.value) parts.push(online.value.meta)
  parts.push(`${local.value ? songs.value.length : Math.max(total.value, songs.value.length)} 首歌曲`)
  return parts.join(' · ')
})
const canMore = computed(() => !local.value && songs.value.length < total.value && page.value > 0)
// The saved copy of the online playlist currently open, if any.
const saved = computed(() => {
  if (local.value || props.kind !== 'playlist' || !props.source || !props.id) return undefined
  const byOrigin = library.playlists.find(p => (p.origin ? p.origin.source === props.source && p.origin.id === props.id : false))
  if (byOrigin) return byOrigin
  const name = online.value.name
  if (!name) return undefined
  const ids = new Set(online.value.list.map(s => s.id))
  return library.playlists.find(p => p.name === name && (!p.list.length || p.list.some(s => ids.has(s.id))))
})
const listId = computed(() => (props.kind === 'liked' ? 'love' : props.kind === 'list' ? props.id : undefined))
const reorderable = computed(() => !!local.value && props.kind !== 'recent')

function onMove(from: number, to: number) {
  const id = props.kind === 'liked' ? 'love' : props.kind === 'list' ? props.id : undefined
  if (id) moveInList(id, from, to)
}

async function load(reset: boolean) {
  if (local.value || props.kind === 'liked' || props.kind === 'recent' || props.kind === 'list') return
  if (reset) {
    seq++
    online.value = { name: '', img: '', author: '', desc: '', meta: '', list: [] }
    page.value = 0
    total.value = 0
    error.value = ''
  }
  if (loading.value && !reset) return
  const my = seq
  const s = props.source!
  const p = page.value + 1
  loading.value = true
  try {
    if (props.kind === 'chart') {
      const [boards, r] = await Promise.all([
        cached(`boards:${s}`, () => api.leaderboards(s)).catch(() => []),
        cached(`board:${s}:${props.bangid}:${p}`, () => api.leaderboardList(s, props.bangid!, p)),
      ])
      if (my !== seq) return
      const b = boards.find(x => x.bangid === props.bangid)
      online.value.name ||= b?.name ?? '排行榜'
      online.value.img ||= b?.pic ?? ''
      online.value.list = [...online.value.list, ...r.list]
      total.value = r.total
    } else {
      const id = decodeURIComponent(props.id!)
      const r = await cached(`sld:${s}:${id}:${p}`, () => api.songlistDetail(s, id, p))
      if (my !== seq) return
      if (p === 1) {
        online.value.name = r.info.name
        online.value.img = r.info.img
        online.value.author = r.info.author
        online.value.desc = r.info.desc ?? ''
        online.value.meta = r.info.playCount ? `${r.info.playCount} 次播放` : ''
      }
      online.value.list = [...online.value.list, ...r.list]
      total.value = r.total
    }
    page.value = p
  } catch (e) {
    if (my === seq) error.value = e instanceof Error ? e.message : String(e)
  } finally {
    if (my === seq) loading.value = false
  }
}
watch(() => [props.kind, props.source, props.bangid, props.id], () => load(true), { immediate: true })

async function saveToLibrary() {
  const target = saved.value
  let list = online.value.list
  // Only the pages scrolled to are loaded; a saved playlist should have every song.
  if (props.kind === 'playlist' && props.source && props.id && (list.length < total.value || target)) {
    try {
      list = (await fetchWholeList(props.source, props.id)).songs
    } catch {
      /* keep what is loaded */
    }
  }
  // Already in the library: re-sync it with the latest online content.
  if (target) {
    target.list.splice(0, target.list.length, ...list)
    if (props.source && props.id) target.origin = { source: props.source, id: props.id }
    toast(`已更新歌单「${target.name}」，共 ${target.list.length} 首`)
    return
  }
  const name = online.value.name || '收藏的歌单'
  // Saving the same playlist twice should top up the existing copy, not pile up
  // a new playlist with the same name on every click.
  const existing = library.playlists.find(p => p.name === name)
  if (existing) {
    const added = addToList(existing.id, list)
    toast(added ? `已添加到歌单「${name}」，新增 ${added} 首` : `这些歌曲已在歌单「${name}」中`)
    return
  }
  const origin = props.kind === 'playlist' && props.source && props.id ? { source: props.source, id: props.id } : undefined
  const l = createPlaylist(name, list, origin)
  toast(`已收藏为歌单「${l.name}」，共 ${l.list.length} 首`)
}
async function startRename() {
  if (props.kind !== 'list') return
  newName.value = title.value
  renaming.value = true
  await nextTick()
  nameInput.value?.focus()
  nameInput.value?.select()
}
function finishRename() {
  if (props.id) renamePlaylist(props.id, newName.value)
  renaming.value = false
}
function more(e: MouseEvent) {
  const items = [
    { label: '全部添加到待播清单', action: () => addToQueue(songs.value) },
    { label: '下载全部歌曲', action: () => void downloadAll() },
  ]
  if (local.value && !(props.kind === 'recent')) {
    items.push({ label: '导入音乐文件夹到这里', action: () => void importFolder() })
  }
  if (props.kind === 'list') {
    items.push({ label: '重命名歌单', action: () => void startRename() })
    items.push({
      label: '删除歌单',
      action: async () => {
        if (!props.id || !(await confirmDialog(`删除「${title.value}」？`, { okLabel: '删除', danger: true }))) return
        deletePlaylist(props.id)
        router.replace('/')
      },
    })
  }
  if (props.kind === 'recent') items.push({ label: '清空最近播放', action: () => (library.recent = []) })
  openMenu(e, items)
}

async function downloadAll() {
  let list = songs.value
  if (!local.value && props.kind === 'playlist' && props.source && props.id && list.length < total.value) {
    try {
      list = (await fetchWholeList(props.source, props.id)).songs
    } catch {
      /* keep what is loaded */
    }
  }
  await enqueueDownloads(list)
}

async function importFolder() {
  const dir = await pickFolder()
  if (!dir) return
  const target = listId.value
  if (!target) return
  try {
    const songs = await api.localImport([dir])
    if (!songs.length) {
      toast('这个文件夹里没有找到音频文件', 'error', 4000)
      return
    }
    const n = addToList(target, songs)
  toast(`已从文件夹导入 ${n} 首到「${title.value}」`)
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
  }
}

let io: IntersectionObserver | undefined
onMounted(() => {
  if (route.query.rename) void startRename()
  io = new IntersectionObserver(es => es.some(x => x.isIntersecting) && canMore.value && load(false), { rootMargin: '600px' })
  if (sentinel.value) io.observe(sentinel.value)
})
onBeforeUnmount(() => io?.disconnect())
</script>

<template>
  <div class="page" :data-drop-list="listId">
    <header class="hdr">
      <div class="art">
        <Cover v-if="art" :src="art" :source="source" :px="600" :radius="10" eager />
        <div v-else-if="kind === 'liked'" class="special liked"><Icon name="heartFill" :size="96" /></div>
        <div v-else-if="kind === 'recent'" class="special recent"><Icon name="clock" :size="96" :stroke="1.4" /></div>
        <div v-else-if="mosaic.length >= 4" class="mosaic">
          <Cover v-for="s in mosaic" :key="s.id" :src="s.meta.picUrl" :source="s.source" :px="300" :radius="0" />
        </div>
        <Cover v-else-if="mosaic.length" :src="mosaic[0].meta.picUrl" :source="mosaic[0].source" :px="600" :radius="10" />
        <div v-else-if="local" class="special list"><Icon name="playlist" :size="96" :stroke="1.4" /></div>
        <div v-else class="skeleton fill" />
      </div>
      <div class="info">
        <input v-if="renaming" ref="nameInput" v-model="newName" class="title-input" @keydown.enter="finishRename" @blur="finishRename" />
        <h1 v-else class="title" :class="{ editable: kind === 'list' }" @dblclick="startRename">{{ title || '　' }}</h1>
        <div class="sub">{{ subtitle }}</div>
        <div class="meta">{{ metaLine }}</div>
        <p v-if="online.desc && !local" class="desc" :class="{ open: descOpen }" @click="descOpen = !descOpen">{{ online.desc }}</p>
        <div class="btns">
          <button class="pill-btn" :disabled="!songs.length" @click="playList(songs, 0)"><Icon name="play" :size="14" />播放</button>
          <button class="pill-btn" :disabled="!songs.length" @click="shufflePlay(songs)"><Icon name="shuffle" :size="15" />随机播放</button>
          <button v-if="!local" class="pill-btn ghost" :disabled="!songs.length" @click="saveToLibrary"><Icon :name="saved ? 'refresh' : 'plus'" :size="14" :stroke="saved ? 1.8 : 2.2" />{{ saved ? '更新歌单' : '收藏' }}</button>
          <button class="round" title="更多" @click="more"><Icon name="ellipsis" :size="18" /></button>
        </div>
      </div>
    </header>

    <div v-if="reorderable && songs.length > 1" class="drag-tip">按住歌曲拖动可调整顺序</div>
    <SongTable
      v-if="songs.length"
      :songs="songs"
      :list-id="kind === 'liked' ? 'love' : kind === 'list' ? id : undefined"
      :numbered="kind === 'chart'"
      :show-source="!!local"
      :reorderable="reorderable"
      @move="onMove"
    />
    <div v-else-if="loading" class="rows"><div v-for="i in 10" :key="i" class="skeleton row" /></div>
    <div v-else-if="error" class="empty"><b>加载失败</b>{{ error }}</div>
    <div v-else-if="local" class="empty">
      <b>{{ kind === 'liked' ? '还没有喜欢的歌' : kind === 'recent' ? '还没有播放记录' : '这个歌单还是空的' }}</b>
      在歌曲上点 ♡，或右键「添加到歌单」；也可以把音乐文件夹直接拖进来。
    </div>
    <div ref="sentinel" class="foot"><span v-if="loading && songs.length" class="spin" /></div>
  </div>
</template>

<style scoped>
.hdr {
  display: flex;
  gap: 28px;
  align-items: flex-end;
  margin: 10px 0 28px;
}
.art {
  width: 230px;
  flex: none;
  aspect-ratio: 1;
  border-radius: 10px;
  overflow: hidden;
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.18), 0 2px 6px rgba(0, 0, 0, 0.1);
}
.art :deep(.cover) {
  width: 100%;
}
.special {
  width: 100%;
  height: 100%;
  display: grid;
  place-items: center;
  color: #fff;
}
.special.liked {
  background: linear-gradient(140deg, #ff7a8a, #fa2d48 55%, #b9145a);
}
.special.recent {
  background: linear-gradient(140deg, #7aa7ff, #4c5cf0 60%, #3a2fb0);
}
.special.list {
  background: linear-gradient(140deg, #b7b7c2, #6f6f7d);
}
.mosaic {
  display: grid;
  grid-template-columns: 1fr 1fr;
  width: 100%;
  height: 100%;
}
.skeleton.fill {
  width: 100%;
  height: 100%;
}
.info {
  flex: 1;
  min-width: 0;
  padding-bottom: 4px;
}
.title,
.title-input {
  font-family: var(--font-display);
  font-size: 30px;
  font-weight: 700;
  letter-spacing: -0.02em;
  line-height: 1.15;
  margin: 0;
}
.title.editable:hover {
  background: var(--fill);
  border-radius: 6px;
}
.title-input {
  width: 100%;
  border: 0;
  outline: 0;
  padding: 0 4px;
  margin-left: -4px;
  border-radius: 6px;
  background: var(--fill);
  user-select: text;
}
.sub {
  margin-top: 4px;
  font-size: 22px;
  font-weight: 500;
  color: var(--accent);
}
.meta {
  margin-top: 6px;
  font-size: 11.5px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--text-2);
  text-transform: uppercase;
}
.drag-tip {
  margin: 4px 3px 6px;
  font-size: 11px;
  color: var(--text-3);
}
.desc {
  margin: 10px 0 0;
  max-width: 720px;
  color: var(--text-2);
  font-size: 12.5px;
  line-height: 1.5;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  white-space: pre-line;
}
.desc.open {
  -webkit-line-clamp: unset;
}
.btns {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 18px;
}
.pill-btn {
  min-width: 96px;
}
.pill-btn:disabled {
  opacity: 0.5;
}
.round {
  width: 30px;
  height: 30px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--fill);
}
.round:hover {
  background: var(--fill-strong);
}
.rows {
  display: grid;
  gap: 8px;
}
.skeleton.row {
  height: 42px;
}
.foot {
  height: 60px;
  display: grid;
  place-items: center;
}
</style>

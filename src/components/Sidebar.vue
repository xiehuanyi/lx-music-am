<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { nativeLights, platform } from '../lib/api'
import { tipSearchAll } from '../lib/aggregate'
import { debounce } from '../lib/format'
import { createPlaylist, deletePlaylist, library, movePlaylist, renamePlaylist } from '../stores/library'
import { useDragSort } from '../lib/dragSort'
import { activeDownloads, downloadState } from '../stores/download'
import { confirmDialog, openMenu, promptDialog, toast, ui } from '../stores/ui'
import { settings, pushHistory } from '../stores/settings'
import { userApiLabel, userApiState } from '../stores/userapi'
import Icon from './Icon.vue'
import TrafficLights from './TrafficLights.vue'

const router = useRouter()
const route = useRoute()
const q = ref('')
const tips = ref<string[]>([])
const focused = ref(false)
const tipIdx = ref(-1)
const input = ref<HTMLInputElement>()
// macOS draws native lights here; Windows gets a wordmark and caption buttons on the right.
// The "left" window-button style puts macOS-style dots on Windows too.
const showLights = computed(() => !nativeLights && (platform !== 'windows' || settings.windowControls === 'left'))

const loadTips = debounce(async (text: string) => {
  if (!text.trim()) return (tips.value = [])
  try {
    const list = await tipSearchAll(text)
    if (q.value === text) tips.value = list.slice(0, 8)
  } catch {
    tips.value = []
  }
}, 180)

function onInput() {
  tipIdx.value = -1
  loadTips(q.value)
}
function onBlur() {
  setTimeout(() => (focused.value = false), 120)
}
function go(text = q.value) {
  text = text.trim()
  if (!text) return
  q.value = text
  tips.value = []
  pushHistory(text)
  input.value?.blur()
  router.push({ path: '/search', query: { q: text } })
}
function key(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') {
    tipIdx.value = Math.min(tips.value.length - 1, tipIdx.value + 1)
    e.preventDefault()
  } else if (e.key === 'ArrowUp') {
    tipIdx.value = Math.max(-1, tipIdx.value - 1)
    e.preventDefault()
  } else if (e.key === 'Enter') {
    go(tipIdx.value >= 0 ? tips.value[tipIdx.value] : q.value)
  } else if (e.key === 'Escape') {
    input.value?.blur()
  }
}
async function newList() {
  const fallback = `新建歌单 ${library.playlists.length + 1}`
  const name = await promptDialog({ title: '新建歌单', value: '', placeholder: '给歌单起个名字，比如「开车听」', okLabel: '创建' })
  if (name === null) return
  const l = createPlaylist(name || fallback)
  router.push(`/library/list/${l.id}`)
}
function listMenu(e: MouseEvent, l: { id: string; name: string }) {
  openMenu(e, [
    { label: '重命名歌单', action: () => void renameOne(l) },
    { label: '删除歌单', danger: true, action: () => void deleteOne(l) },
  ])
}
async function renameOne(l: { id: string; name: string }) {
  const name = await promptDialog({ title: '重命名歌单', value: l.name, placeholder: '歌单名称', okLabel: '保存' })
  if (name === null) return
  renamePlaylist(l.id, name || l.name)
  toast('已重命名')
}
async function deleteOne(l: { id: string; name: string }) {
  const ok = await confirmDialog(`删除歌单「${l.name}」？歌单里的歌曲文件不会被删除。`, { okLabel: '删除', danger: true })
  if (!ok) return
  deletePlaylist(l.id)
  toast('已删除歌单')
}
// Drag-sort the playlist column (internal drags only; OS file drops are handled in App.vue).
const { from: dragFrom, down: listDragDown } = useDragSort(
  () => true,
  (from, to) => movePlaylist(from, to),
)
const active = (p: string) => computed(() => route.path === p)
const isHome = active('/')
const downloading = computed(() => (downloadState.loaded ? activeDownloads() : 0))

function foldEnter(el: Element) {
  const e = el as HTMLElement
  e.style.height = '0px'
  void e.offsetHeight
  e.style.height = `${e.scrollHeight}px`
}
function foldAfter(el: Element) {
  ;(el as HTMLElement).style.height = ''
}
function foldLeave(el: Element) {
  const e = el as HTMLElement
  e.style.height = `${e.scrollHeight}px`
  void e.offsetHeight
  e.style.height = '0px'
}

onMounted(() => {
  window.addEventListener('keydown', e => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault()
      input.value?.focus()
      input.value?.select()
    }
  })
})
defineExpose({ focus: () => input.value?.focus() })
</script>

<template>
  <aside class="sidebar">
    <div class="top" data-tauri-drag-region>
      <template v-if="showLights">
        <TrafficLights />
        <span class="title">洛雪音乐</span>
      </template>
      <div v-else-if="platform === 'windows'" class="brand" data-tauri-drag-region>
        <img src="/app-icon.png" alt="" data-tauri-drag-region />洛雪音乐
      </div>
    </div>

    <div class="search" :class="{ focused }">
      <Icon name="search" :size="14" :stroke="2" />
      <input
        ref="input"
        v-model="q"
        placeholder="搜索"
        spellcheck="false"
        @input="onInput"
        @keydown="key"
        @focus="focused = true"
        @blur="onBlur"
      />
      <button v-if="q" class="clear" @mousedown.prevent="q = ''; tips = []"><Icon name="x" :size="10" :stroke="2.6" /></button>
      <div v-if="focused && (tips.length || (!q && settings.searchHistory.length))" class="tips">
        <template v-if="tips.length">
          <button v-for="(t, i) in tips" :key="t" :class="{ on: i === tipIdx }" @mousedown.prevent="go(t)">
            <Icon name="search" :size="12" /> <span class="ellipsis">{{ t }}</span>
          </button>
        </template>
        <template v-else>
          <div class="tips-head">最近搜索</div>
          <button v-for="t in settings.searchHistory.slice(0, 6)" :key="t" @mousedown.prevent="go(t)">
            <Icon name="clock" :size="12" /> <span class="ellipsis">{{ t }}</span>
          </button>
        </template>
      </div>
    </div>

    <nav class="nav">
      <RouterLink to="/" class="item" :class="{ on: isHome }"><Icon name="home" />主页</RouterLink>
      <Transition name="item-fade">
        <RouterLink v-if="settings.navBrowse" to="/browse" class="item" active-class="on"><Icon name="grid" />歌单广场</RouterLink>
      </Transition>
      <Transition name="item-fade">
        <RouterLink v-if="settings.navCharts" to="/charts" class="item" active-class="on"><Icon name="chart" />排行榜</RouterLink>
      </Transition>

      <div class="group">资料库</div>
      <RouterLink to="/library/recent" class="item" active-class="on"><Icon name="clock" />最近播放</RouterLink>
      <RouterLink to="/library/liked" class="item" active-class="on"><Icon name="heart" />我喜欢的音乐</RouterLink>
      <RouterLink to="/library/local" class="item" active-class="on"><Icon name="folder" />本地音乐</RouterLink>
      <Transition name="item-fade">
        <RouterLink v-if="settings.navBili" to="/library/bili" class="item" active-class="on"><Icon name="download" />B站下载</RouterLink>
      </Transition>
      <Transition name="item-fade">
        <RouterLink v-if="settings.navDownloads" to="/library/downloads" class="item" active-class="on">
          <Icon name="download" />下载管理
          <span v-if="downloading" class="count">{{ downloading }}</span>
        </RouterLink>
      </Transition>

      <Transition name="list-fade" @enter="foldEnter" @after-enter="foldAfter" @leave="foldLeave">
        <div v-if="settings.navPlaylists" class="list-group">
          <div class="list-inner">
            <div class="group">
              我的歌单
              <span class="adds">
                <button class="add" title="导入歌单（链接）" @click="ui.importList = true"><Icon name="link" :size="13" :stroke="2" /></button>
                <button class="add" title="新建歌单" @click="newList"><Icon name="plus" :size="13" :stroke="2" /></button>
              </span>
            </div>
            <div v-if="library.playlists.length > 1" class="drag-tip">按住歌单拖动可调整顺序</div>
            <RouterLink
              v-for="(l, i) in library.playlists"
              :key="l.id"
              :to="`/library/list/${l.id}`"
              class="item"
              active-class="on"
              draggable="false"
              :data-drag-row="i"
              :class="{ dragging: dragFrom === i }"
              :data-drop-list="l.id"
              @pointerdown="listDragDown($event, i)"
              @contextmenu="listMenu($event, l)"
            >
              <Icon name="playlist" /><span class="ellipsis">{{ l.name }}</span>
            </RouterLink>
            <button v-if="!library.playlists.length" class="item ghost" @click="newList"><Icon name="plus" />新建歌单</button>
            <button v-if="library.playlists.length < 3" class="item ghost" @click="ui.importList = true"><Icon name="link" />导入歌单</button>
          </div>
        </div>
      </Transition>
    </nav>

    <div class="bottom">
      <RouterLink to="/settings" class="item" active-class="on">
        <Icon name="gear" />设置
        <span class="dot" :class="userApiState.status.status" :title="userApiLabel" />
      </RouterLink>
    </div>
  </aside>
</template>

<style scoped>
.sidebar {
  width: var(--sidebar-w);
  flex: none;
  display: flex;
  flex-direction: column;
  background: var(--sidebar);
  border-right: 1px solid var(--sep);
}
.top {
  height: var(--toolbar-h);
  flex: none;
  display: flex;
  align-items: center;
  padding: 0 18px;
}
.title {
  margin-left: 12px;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-2);
}
.brand {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-2);
}
.brand img {
  width: 20px;
  height: 20px;
}
.search {
  position: relative;
  margin: 0 12px 10px;
  height: 30px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
  border-radius: 8px;
  background: var(--fill);
  color: var(--text-2);
  transition: box-shadow 0.15s;
}
.search.focused {
  box-shadow: 0 0 0 3.5px var(--accent-soft), 0 0 0 1px var(--accent);
  background: var(--bg-elev);
}
.search input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: 0;
  background: none;
  font-size: 13px;
  color: var(--text);
  user-select: text;
}
.search input::placeholder {
  color: var(--text-3);
}
.clear {
  width: 15px;
  height: 15px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: var(--text-3);
  color: var(--bg);
}
.tips {
  position: absolute;
  top: 36px;
  left: 0;
  right: 0;
  z-index: 50;
  padding: 5px;
  border-radius: 10px;
  background: var(--bg-elev);
  box-shadow: var(--shadow-pop);
}
.tips-head {
  padding: 4px 8px 2px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-3);
}
.tips button {
  width: 100%;
  height: 28px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 8px;
  border-radius: 6px;
  color: var(--text);
  text-align: left;
}
.tips button :deep(.icon) {
  color: var(--text-3);
}
.tips button:hover,
.tips button.on {
  background: var(--accent);
  color: #fff;
}
.tips button:hover :deep(.icon),
.tips button.on :deep(.icon) {
  color: #fff;
}
.nav {
  flex: 1;
  overflow-y: auto;
  padding: 0 10px 12px;
}
.item {
  height: 30px;
  max-height: 30px;
  width: 100%;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 0 9px;
  border-radius: 7px;
  font-size: 13px;
  color: var(--text);
  text-align: left;
}
.item :deep(.icon) {
  color: var(--accent);
}
.item:hover {
  background: var(--fill);
}
.item.on {
  background: var(--fill-strong);
}
.item[data-drop-active] {
  background: var(--accent-soft);
  box-shadow: inset 0 0 0 1px var(--accent);
}
.count {
  margin-left: auto;
  min-width: 17px;
  height: 17px;
  padding: 0 5px;
  border-radius: 9px;
  background: var(--accent);
  color: #fff;
  font-size: 10.5px;
  font-weight: 700;
  display: grid;
  place-items: center;
}
.item.ghost {
  color: var(--text-2);
}
.item-fade-enter-active,
.item-fade-leave-active {
  overflow: hidden;
  transition: opacity 0.22s ease, filter 0.22s ease, transform 0.22s ease, max-height 0.26s ease;
}
.item-fade-enter-from,
.item-fade-leave-to {
  opacity: 0;
  filter: blur(6px);
  transform: translateY(-3px);
  max-height: 0;
}
.list-group {
  overflow: hidden;
}
.list-inner {
  display: flex;
  flex-direction: column;
}
.list-fade-enter-active,
.list-fade-leave-active {
  overflow: hidden;
  transition: height 0.3s var(--ease-spring), opacity 0.24s ease, filter 0.24s ease;
}
.list-fade-enter-from,
.list-fade-leave-to {
  opacity: 0;
  filter: blur(8px);
}
.group {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin: 18px 0 4px;
  padding: 0 9px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-3);
}
.adds {
  display: flex;
  gap: 2px;
}
.add {
  width: 20px;
  height: 20px;
  border-radius: 5px;
  display: grid;
  place-items: center;
  color: var(--text-2);
  opacity: 0;
}
.group:hover .add {
  opacity: 1;
}
.drag-tip {
  padding: 0 9px 3px;
  font-size: 10.5px;
  line-height: 14px;
  color: var(--text-3);
}
.item.dragging {
  opacity: 0.25;
  pointer-events: none;
}
.add:hover {
  background: var(--fill);
}
.bottom {
  padding: 8px 10px 12px;
  border-top: 1px solid var(--sep);
}
.dot {
  margin-left: auto;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-3);
}
.dot.ok {
  background: #30d158;
}
.dot.loading {
  background: #ffd60a;
}
.dot.error {
  background: #ff453a;
}
</style>

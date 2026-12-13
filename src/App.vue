<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { isTauri } from './lib/api'
import { importAudioFiles } from './lib/importer'
import Sidebar from './components/Sidebar.vue'
import TopBar from './components/TopBar.vue'
import NowPlaying from './components/NowPlaying.vue'
import LyricsView from './components/LyricsView.vue'
import QueuePanel from './components/QueuePanel.vue'
import ContextMenu from './components/ContextMenu.vue'
import Toasts from './components/Toasts.vue'
import ConfirmDialog from './components/ConfirmDialog.vue'
import PromptDialog from './components/PromptDialog.vue'
import ImportPlaylist from './components/ImportPlaylist.vue'
import EditInfo from './components/EditInfo.vue'
import Icon from './components/Icon.vue'
import { next, prev, seek, player, toggle } from './stores/player'
import { settings } from './stores/settings'
import { ui } from './stores/ui'

const route = useRoute()
const content = ref<HTMLElement>()
const scrollMemo = new Map<string, number>()
let lastPath = route.fullPath
const dragActive = ref(false)
const dropList = ref<string | null>(null)
let unlistenDrop: (() => void) | null = null
const sideOpen = computed(() => !!ui.sidePanel && (ui.sidePanel !== 'lyrics' || settings.showLyricPanel))

function dropTargetAt(x: number, y: number): HTMLElement | null {
  const el = document.elementFromPoint(x, y)
  return (el?.closest?.('[data-drop-list]') as HTMLElement | null) ?? null
}
function highlight(target: HTMLElement | null) {
  document.querySelectorAll('[data-drop-active]').forEach(n => n.removeAttribute('data-drop-active'))
  if (target) target.setAttribute('data-drop-active', '')
  dropList.value = target?.dataset.dropList ?? null
}
function resetDrag() {
  dragActive.value = false
  dropList.value = null
  document.querySelectorAll('[data-drop-active]').forEach(n => n.removeAttribute('data-drop-active'))
}
async function setupDragDrop() {
  if (!isTauri) return
  try {
    const { getCurrentWebview } = await import('@tauri-apps/api/webview')
    unlistenDrop = await getCurrentWebview().onDragDropEvent(event => {
      const p = event.payload
      if (p.type === 'leave') {
        resetDrag()
        return
      }
      if (p.type === 'drop') {
        const dpr = window.devicePixelRatio || 1
        const target = dropTargetAt(p.position.x / dpr, p.position.y / dpr)
        const into = target?.dataset.dropList ?? null
        resetDrag()
        void importAudioFiles(p.paths ?? [], into)
        return
      }
      // enter / over
      dragActive.value = true
      const dpr = window.devicePixelRatio || 1
      highlight(dropTargetAt(p.position.x / dpr, p.position.y / dpr))
    })
  } catch (err) {
    console.warn('drag-drop unavailable', err)
  }
}

watch(
  () => route.fullPath,
  async path => {
    if (content.value) scrollMemo.set(lastPath, content.value.scrollTop)
    lastPath = path
    await nextTick()
    requestAnimationFrame(() => {
      if (content.value) content.value.scrollTop = scrollMemo.get(path) ?? 0
    })
  },
)

function typing(e: KeyboardEvent) {
  const t = e.target as HTMLElement
  return t.closest('input, textarea, select, [contenteditable]')
}
onMounted(() => {
  void setupDragDrop()
  window.addEventListener('keydown', e => {
    if (typing(e)) return
    const mod = e.ctrlKey || e.metaKey
    if (e.code === 'Space') {
      e.preventDefault()
      toggle()
    } else if (mod && e.key === 'ArrowRight') next()
    else if (mod && e.key === 'ArrowLeft') prev()
    else if (e.key === 'ArrowRight' && ui.nowPlaying) seek(player.time + 5)
    else if (e.key === 'ArrowLeft' && ui.nowPlaying) seek(player.time - 5)
    else if (mod && e.key === 'ArrowUp') settings.volume = Math.min(1, settings.volume + 0.1)
    else if (mod && e.key === 'ArrowDown') settings.volume = Math.max(0, settings.volume - 0.1)
    else if (e.key === 'Escape' && ui.nowPlaying) ui.nowPlaying = false
  })
  window.addEventListener('blur', () => document.documentElement.classList.add('window-blurred'))
  window.addEventListener('focus', () => document.documentElement.classList.remove('window-blurred'))
})
onUnmounted(() => unlistenDrop?.())
</script>

<template>
  <div class="app">
    <Sidebar />
    <div class="main">
      <TopBar />
      <div class="main-row">
        <main ref="content" class="content">
          <RouterView v-slot="{ Component, route: r }">
            <KeepAlive :max="10">
              <component :is="Component" :key="r.fullPath" />
            </KeepAlive>
          </RouterView>
        </main>
        <Transition name="side">
          <aside v-if="sideOpen" class="side">
            <div class="side-inner">
              <div class="side-head">
                <span>{{ ui.sidePanel === 'lyrics' ? '歌词' : '待播清单' }}</span>
                <button v-if="ui.sidePanel === 'lyrics'" class="expand" title="全屏" @click="ui.nowPlaying = true">
                  <Icon name="maximize" :size="14" />
                </button>
              </div>
              <LyricsView v-if="ui.sidePanel === 'lyrics'" compact />
              <QueuePanel v-else />
            </div>
          </aside>
        </Transition>
      </div>
    </div>
    <NowPlaying />
    <ContextMenu />
    <Toasts />
    <ConfirmDialog />
    <PromptDialog />
    <ImportPlaylist />
    <EditInfo />
    <Transition name="drop">
      <div v-if="dragActive" class="drop-overlay">
        <div class="drop-card">
          <Icon :name="dropList ? 'plus' : 'download'" :size="38" />
          <b>{{ dropList ? '松手添加到这个歌单' : '松手导入音乐' }}</b>
          <span v-if="dropList">文件会复制到本地音乐文件夹，并加入这个歌单</span>
          <span v-else>音频文件加入「导入的音乐」，文件夹会变成一个歌单</span>
        </div>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.app {
  height: 100%;
  display: flex;
  background: var(--bg);
}
.main {
  flex: 1;
  min-width: 0;
  background: var(--bg);
  display: flex;
  flex-direction: column;
}
.main-row {
  flex: 1;
  min-height: 0;
  display: flex;
}
.content {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  overflow-x: hidden;
}
.side {
  width: 320px;
  flex: none;
  overflow: hidden;
  border-left: 1px solid var(--sep);
  background: var(--bg);
}
.side-inner {
  width: 320px;
  height: 100%;
  display: flex;
  flex-direction: column;
}
.side-head {
  height: 44px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 16px 0 20px;
  font-weight: 700;
  font-size: 15px;
}
.side-inner > :last-child {
  flex: 1;
  min-height: 0;
}
.expand {
  width: 26px;
  height: 26px;
  border-radius: 6px;
  display: grid;
  place-items: center;
  color: var(--text-2);
}
.expand:hover {
  background: var(--fill);
}
.side-enter-active,
.side-leave-active {
  transition: width 0.34s var(--ease-spring), opacity 0.26s ease, filter 0.3s ease;
}
.side-enter-from,
.side-leave-to {
  width: 0;
  opacity: 0;
  filter: blur(10px);
}
.drop-overlay {
  position: fixed;
  inset: 0;
  z-index: 90;
  display: grid;
  place-items: center;
  background: color-mix(in srgb, var(--bg) 72%, transparent);
  backdrop-filter: blur(6px);
  pointer-events: none;
}
.drop-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 34px 46px;
  border-radius: 18px;
  background: var(--bg-elev);
  box-shadow: var(--shadow-pop), inset 0 0 0 2px var(--accent);
  color: var(--accent);
  text-align: center;
  max-width: 420px;
}
.drop-card b {
  font-size: 17px;
  color: var(--text);
}
.drop-card span {
  font-size: 12.5px;
  color: var(--text-2);
  line-height: 1.5;
}
.drop-enter-active,
.drop-leave-active {
  transition: opacity 0.18s ease;
}
.drop-enter-from,
.drop-leave-to {
  opacity: 0;
}
</style>

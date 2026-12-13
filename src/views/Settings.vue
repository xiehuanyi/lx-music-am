<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { api, isWebUrl, openExternal, pickFolder } from '../lib/api'
import type { Quality, Source } from '../lib/types'
import { QUALITY_NAMES, SOURCES, SOURCE_NAMES } from '../lib/types'
import { settings } from '../stores/settings'
import { refreshUserApi, userApiLabel, userApiState } from '../stores/userapi'
import { confirmDialog, openMenu, toast } from '../stores/ui'
import Icon from '../components/Icon.vue'
import Segmented from '../components/Segmented.vue'

const appVersion = __APP_VERSION__
const url = ref('')
const busy = ref(false)
const cacheInfo = ref({ bytes: 0, count: 0, label: '0B' })
const fileInput = ref<HTMLInputElement>()
const showLogs = ref(false)
const defaultDir = ref('')
const pane = ref<HTMLElement>()
const st = computed(() => userApiState.status)
const caps = computed(() => st.value.sources?.sources ?? {})
const scriptById = computed(() => Object.fromEntries((st.value.scripts ?? []).map(s => [s.id, s])))

function rateText(id: string) {
  const s = scriptById.value[id]
  if (!s || s.ok + s.fail === 0) return ''
  return `${Math.round((100 * s.ok) / (s.ok + s.fail))}% · ${s.ok}/${s.ok + s.fail}`
}
function rowStatus(id: string) {
  return scriptById.value[id]?.status ?? 'none'
}
function rowMessage(id: string) {
  return scriptById.value[id]?.message ?? ''
}

const themeOpts = [
  { value: 'auto' as const, label: '自动' },
  { value: 'light' as const, label: '浅色' },
  { value: 'dark' as const, label: '深色' },
]
const windowOpts: { value: 'right' | 'left'; label: string }[] = [
  { value: 'right', label: '右侧' },
  { value: 'left', label: '左侧 macOS' },
]
const qualities: Quality[] = ['128k', '320k', 'flac', 'flac24bit']
const fileNames = [
  { value: 'name-singer' as const, label: '歌名 - 歌手' },
  { value: 'singer-name' as const, label: '歌手 - 歌名' },
  { value: 'name' as const, label: '歌名' },
]
const parallelOpts = [1, 2, 3, 4, 5, 6]

/** Native selects are replaced by the app's right-click menu, so every option
 *  list shares the same popup look and keyboard-less interaction. */
function pick<T>(e: MouseEvent, opts: { label: string; value: T }[], current: T, set: (v: T) => void) {
  openMenu(
    e,
    opts.map(o => ({ label: o.label, checked: o.value === current, action: () => set(o.value) })),
  )
}

type Tab = 'source' | 'play' | 'download' | 'look' | 'ui' | 'about'
const tab = ref<Tab>('source')
const cats: { id: Tab; label: string }[] = [
  { id: 'source', label: '自定义源' },
  { id: 'play', label: '播放' },
  { id: 'download', label: '下载' },
  { id: 'look', label: '外观' },
  { id: 'ui', label: '界面' },
  { id: 'about', label: '关于' },
]
watch(tab, () => pane.value?.scrollTo({ top: 0 }))

async function chooseDownloadDir() {
  const dir = await pickFolder()
  if (dir) settings.downloadPath = dir
}
function resetDownloadDir() {
  settings.downloadPath = ''
}
async function openDownloadDir() {
  try {
    await api.openPath(settings.downloadPath || defaultDir.value)
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
  }
}

async function afterImport(id: string, name: string) {
  toast(`已导入「${name}」`)
  if (!st.value.activeId || st.value.status !== 'ok') await activate(id)
  else await refreshUserApi()
}
async function importFile(e: Event) {
  const f = (e.target as HTMLInputElement).files?.[0]
  if (!f) return
  busy.value = true
  try {
    const info = await api.userApiImport(await f.text())
    await afterImport(info.id, info.name)
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
  } finally {
    busy.value = false
    if (fileInput.value) fileInput.value.value = ''
  }
}
async function importUrl() {
  if (!url.value.trim()) return
  busy.value = true
  try {
    const info = await api.userApiImportUrl(url.value.trim())
    url.value = ''
    await afterImport(info.id, info.name)
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
  } finally {
    busy.value = false
  }
}
async function activate(id: string | null) {
  busy.value = true
  userApiState.status = { ...userApiState.status, activeId: id, status: id ? 'loading' : 'none', message: null }
  try {
    userApiState.status = await api.userApiActivate(id)
    await refreshUserApi()
    if (userApiState.status.status === 'error') toast(userApiLabel.value, 'error', 4500)
  } finally {
    busy.value = false
  }
}
async function remove(id: string, name: string) {
  if (!(await confirmDialog(`移除自定义源「${name}」？`, { okLabel: '移除', danger: true }))) return
  await api.userApiRemove(id)
  await refreshUserApi()
}
async function openLink(link: string) {
  try {
    await openExternal(link)
  } catch (err) {
    toast(err instanceof Error ? err.message : String(err), 'error', 4000)
  }
}
async function refreshCache() {
  try {
    cacheInfo.value = await api.audioCacheInfo()
  } catch {
    /* ignore */
  }
}
async function clearCache() {
  if (!(await confirmDialog('清除已缓存的音频？下次播放会重新下载。', { okLabel: '清除' }))) return
  await api.audioCacheClear()
  await refreshCache()
  toast('已清除音频缓存')
}
onMounted(() => {
  void refreshUserApi()
  void refreshCache()
  void api.downloadDefaultDir().then(d => (defaultDir.value = d)).catch(() => {})
})
</script>

<template>
  <div class="page settings">
    <h1 class="page-title">设置</h1>
    <div class="settings-body">
      <nav class="cats">
        <button v-for="c in cats" :key="c.id" class="cat" :class="{ on: tab === c.id }" @click="tab = c.id">{{ c.label }}</button>
      </nav>
      <div ref="pane" class="pane">
        <section v-show="tab === 'source'">
          <h2 class="group-title">自定义源</h2>
    <p class="hint">
      本应用不提供任何音乐资源，播放链接由你导入的洛雪音乐（LX Music）自定义源脚本提供。脚本在 Rust 内置的 QuickJS 沙盒里运行，只能通过受控的网络请求访问外部。导入多个源后，播放先问首选源；拿不到能用的链接时，同时问其余的源，用最先给出能播放链接的那个。都不行时，再换别的平台上的同一首歌。
    </p>
    <div class="card">
      <div v-if="!userApiState.list.length" class="row muted">还没有导入自定义源</div>
      <div v-for="a in userApiState.list" :key="a.id" class="row api" :class="{ active: st.activeId === a.id }">
        <button class="radio" :class="{ on: st.activeId === a.id }" :disabled="busy" @click="activate(st.activeId === a.id ? null : a.id)">
          <span />
        </button>
        <div class="api-info">
          <div class="api-name">
            {{ a.name }} <span v-if="a.version" class="ver">v{{ a.version }}</span>
            <span v-if="st.activeId === a.id" class="status" :class="st.status">
              {{ st.status === 'ok' ? '首选' : st.status === 'loading' ? '加载中' : st.status === 'error' ? '出错' : '' }}
            </span>
            <span v-else-if="rowStatus(a.id) === 'ok'" class="status ok">备用</span>
            <span v-else-if="rowStatus(a.id) === 'error'" class="status error">出错</span>
            <span v-if="rateText(a.id)" class="ver">{{ rateText(a.id) }}</span>
          </div>
          <div class="api-desc">
            {{ a.description || '—' }}<template v-if="a.author"> · {{ a.author }}</template>
          </div>
          <div v-if="st.activeId === a.id && st.status === 'error'" class="api-err">{{ st.message }}</div>
          <div v-else-if="st.activeId !== a.id && rowStatus(a.id) === 'error'" class="api-err">{{ rowMessage(a.id) }}</div>
          <div v-if="st.activeId === a.id && st.status === 'ok'" class="caps">
            <span v-for="s in SOURCES" :key="s" class="cap" :class="{ off: !caps[s] }">
              {{ SOURCE_NAMES[s] }}<template v-if="caps[s]"> · {{ caps[s]!.qualitys.join('/') }}</template>
            </span>
          </div>
        </div>
        <a v-if="isWebUrl(a.homepage)" class="link" :href="a.homepage" :title="a.homepage" @click.prevent="openLink(a.homepage)"><Icon name="link" :size="15" /></a>
        <button class="del" title="移除" @click="remove(a.id, a.name)"><Icon name="trash" :size="15" /></button>
      </div>
      <div class="row import">
        <button class="pill-btn small" :disabled="busy" @click="fileInput?.click()"><Icon name="file" :size="14" />从文件导入</button>
        <input ref="fileInput" type="file" accept=".js,text/javascript" hidden @change="importFile" />
        <input v-model="url" class="text-input" placeholder="或粘贴脚本链接 https://…" @keydown.enter="importUrl" />
        <button class="pill-btn small ghost" :disabled="busy || !url" @click="importUrl">导入</button>
      </div>
    </div>
    <div v-if="st.alert" class="card alert">
      <div class="row"><b>自定义源更新提示</b></div>
      <div class="row pre">{{ st.alert.log }}</div>
      <div v-if="isWebUrl(st.alert.updateUrl)" class="row">
        <a :href="st.alert.updateUrl" class="pill-btn small" @click.prevent="openLink(st.alert.updateUrl)">前往更新</a>
      </div>
    </div>
    <button v-if="st.logs.length" class="logs-toggle" @click="showLogs = !showLogs">{{ showLogs ? '隐藏' : '查看' }}脚本日志（{{ st.logs.length }}）</button>
    <div v-if="showLogs" class="card logs">
      <div v-for="(l, i) in st.logs" :key="i" class="log" :class="l.level">{{ l.message }}</div>
    </div>

        </section>
        <section v-show="tab === 'play'">
          <h2 class="group-title">播放</h2>
    <div class="card">
      <div class="row">
        <span class="label">首选音质</span>
        <button class="select" @click="pick($event, qualities.map(q => ({ label: QUALITY_NAMES[q], value: q })), settings.quality, v => (settings.quality = v))">
          {{ QUALITY_NAMES[settings.quality] }}<Icon name="chevronDown" :size="12" :stroke="2" />
        </button>
      </div>
      <div class="row">
        <span class="label">播放出错时自动播放下一首</span>
        <input v-model="settings.autoSkip" type="checkbox" class="switch" />
      </div>
      <div class="row">
        <span class="label">主页、排行榜和歌单的默认平台</span>
        <button class="select" @click="pick($event, SOURCES.map(s => ({ label: SOURCE_NAMES[s], value: s })), settings.source, v => (settings.source = v as Source))">
          {{ SOURCE_NAMES[settings.source] }}<Icon name="chevronDown" :size="12" :stroke="2" />
        </button>
      </div>
      <div class="row">
        <span class="label">音频缓存<span class="muted"> · 听过的歌下次走本地，最多约 2 GB</span></span>
        <span class="muted">{{ cacheInfo.count ? `${cacheInfo.label} · ${cacheInfo.count} 首` : '空' }}</span>
        <button class="pill-btn small ghost" :disabled="!cacheInfo.count" @click="clearCache">清除</button>
      </div>
    </div>

        </section>
        <section v-show="tab === 'download'">
          <h2 class="group-title">下载</h2>
    <div class="card">
      <div class="row">
        <span class="label">下载文件夹<span class="muted"> · 下载的歌曲保存到这里</span></span>
        <span class="path" :title="settings.downloadPath || defaultDir">{{ settings.downloadPath || defaultDir || '默认位置' }}</span>
        <button class="pill-btn small ghost" @click="chooseDownloadDir">更改</button>
        <button v-if="settings.downloadPath" class="pill-btn small ghost" @click="resetDownloadDir">默认</button>
        <button class="pill-btn small ghost" @click="openDownloadDir"><Icon name="folder" :size="14" /></button>
      </div>
      <div class="row">
        <span class="label">文件命名</span>
        <button class="select" @click="pick($event, fileNames, settings.downloadFileName, v => (settings.downloadFileName = v))">
          {{ fileNames.find(f => f.value === settings.downloadFileName)?.label }}<Icon name="chevronDown" :size="12" :stroke="2" />
        </button>
      </div>
      <div class="row">
        <span class="label">下载音质</span>
        <button class="select" @click="pick($event, qualities.map(q => ({ label: QUALITY_NAMES[q], value: q })), settings.downloadQuality, v => (settings.downloadQuality = v))">
          {{ QUALITY_NAMES[settings.downloadQuality] }}<Icon name="chevronDown" :size="12" :stroke="2" />
        </button>
      </div>
      <div class="row">
        <span class="label">同时下载<span class="muted"> · 一首歌一个任务，数字越大越占带宽</span></span>
        <button class="select" @click="pick($event, parallelOpts.map(n => ({ label: `${n} 首`, value: n })), settings.downloadParallel, v => (settings.downloadParallel = v))">
          {{ settings.downloadParallel }} 首<Icon name="chevronDown" :size="12" :stroke="2" />
        </button>
      </div>
      <div class="row">
        <span class="label">跳过已存在的文件</span>
        <input v-model="settings.downloadSkipExisting" type="checkbox" class="switch" />
      </div>
      <div class="row">
        <span class="label">下载失败时尝试其他音源<span class="muted"> · 包括其他平台的同一首歌</span></span>
        <input v-model="settings.downloadOtherSource" type="checkbox" class="switch" />
      </div>
      <div class="row">
        <span class="label">同时保存歌词</span>
        <input v-model="settings.downloadSaveLyric" type="checkbox" class="switch" />
      </div>
      <div class="row">
        <span class="label">内嵌封面</span>
        <input v-model="settings.downloadEmbedPic" type="checkbox" class="switch" />
      </div>
      <div class="row">
        <span class="label">内嵌歌词</span>
        <input v-model="settings.downloadEmbedLyric" type="checkbox" class="switch" />
      </div>
    </div>

        </section>
        <section v-show="tab === 'look'">
          <h2 class="group-title">外观</h2>
    <div class="card">
      <div class="row">
        <span class="label">外观</span>
        <Segmented v-model="settings.theme" :options="themeOpts" />
      </div>
      <div class="row">
        <span class="label">低性能模式<span class="muted"> · 关闭模糊与动画，适合核显 / 高分屏</span></span>
        <input v-model="settings.perfMode" type="checkbox" class="switch" />
      </div>
      <div class="row">
        <span class="label">播放页动态背景</span>
        <input v-model="settings.animatedBackground" type="checkbox" class="switch" :disabled="settings.perfMode" />
      </div>
      <div class="row">
        <span class="label">窗口按钮<span class="muted"> · 最小化 / 最大化 / 关闭的位置</span></span>
        <Segmented v-model="settings.windowControls" :options="windowOpts" />
      </div>
    </div>
    <h2 class="group-title">歌词</h2>
    <div class="card">
      <div class="row">
        <span class="label">歌词远处行模糊</span>
        <input v-model="settings.lyricBlur" type="checkbox" class="switch" :disabled="settings.perfMode" />
      </div>
      <div class="row">
        <span class="label">显示歌词翻译</span>
        <input v-model="settings.showTranslation" type="checkbox" class="switch" />
      </div>
      <div class="row">
        <span class="label">显示罗马音</span>
        <input v-model="settings.showRoma" type="checkbox" class="switch" />
      </div>
    </div>

        </section>
        <section v-show="tab === 'ui'">
          <h2 class="group-title">面板</h2>
          <div class="card">
            <div class="row">
              <span class="label">显示右侧歌词栏</span>
              <input v-model="settings.showLyricPanel" type="checkbox" class="switch" />
            </div>
            <div class="row">
              <span class="label">显示音源筛选条<span class="muted"> · 主页与搜索页顶部的平台切换</span></span>
              <input v-model="settings.showSourceSwitch" type="checkbox" class="switch" />
            </div>
          </div>
          <h2 class="group-title">侧边栏</h2>
          <div class="card">
            <div class="row">
              <span class="label">歌单广场</span>
              <input v-model="settings.navBrowse" type="checkbox" class="switch" />
            </div>
            <div class="row">
              <span class="label">排行榜</span>
              <input v-model="settings.navCharts" type="checkbox" class="switch" />
            </div>
            <div class="row">
              <span class="label">B站下载</span>
              <input v-model="settings.navBili" type="checkbox" class="switch" />
            </div>
            <div class="row">
              <span class="label">下载管理</span>
              <input v-model="settings.navDownloads" type="checkbox" class="switch" />
            </div>
            <div class="row">
              <span class="label">我的歌单</span>
              <input v-model="settings.navPlaylists" type="checkbox" class="switch" />
            </div>
          </div>

        </section>
        <section v-show="tab === 'about'">
          <h2 class="group-title">关于</h2>
          <div class="card">
            <div class="row about">
              <div>
                <b>洛雪音乐 AM</b> {{ appVersion }} · Rust + Tauri<br />
                <span class="muted">
                  搜索、排行榜、歌单与歌词接口移植自 LX Music（lyswhut/lx-music-desktop，Apache-2.0）。界面风格参考 Apple Music，与 Apple 无关。
                </span>
              </div>
            </div>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.settings {
  height: 100%;
  display: flex;
  flex-direction: column;
  padding-bottom: 0;
}
.settings .page-title {
  flex: none;
}
.settings-body {
  flex: 1;
  min-height: 0;
  display: flex;
  gap: 36px;
}
.cats {
  flex: none;
  width: 132px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 8px 0 24px;
}
.cat {
  height: 34px;
  padding: 0 12px;
  border-radius: 8px;
  text-align: left;
  font-size: 13px;
  font-weight: 600;
  color: var(--text-2);
}
.cat:hover {
  background: var(--fill);
}
.cat.on {
  background: var(--fill-strong);
  color: var(--text);
}
.pane {
  flex: 1;
  min-width: 0;
  max-width: 760px;
  min-height: 0;
  overflow-y: auto;
  padding: 0 10px 40px 0;
}
.pane .group-title:first-child {
  margin-top: 2px;
}
@media (max-width: 760px) {
  .settings {
    height: auto;
  }
  .settings-body {
    flex-direction: column;
    gap: 8px;
  }
  .cats {
    position: static;
    width: 100%;
    flex-direction: row;
    overflow-x: auto;
    padding-top: 0;
  }
  .pane {
    overflow: visible;
    padding: 0;
  }
}
.group-title {
  margin: 28px 0 8px 4px;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-2);
}
.hint {
  margin: 0 4px 10px;
  color: var(--text-2);
  font-size: 12px;
  line-height: 1.55;
}
.card {
  border-radius: 10px;
  background: var(--row-alt);
  box-shadow: inset 0 0 0 1px var(--sep);
  overflow: hidden;
}
.row {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 44px;
  padding: 8px 14px;
}
.row + .row {
  border-top: 1px solid var(--sep);
}
.label {
  flex: 1;
}
.path {
  max-width: 300px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--text-2);
  user-select: text;
}
.muted {
  color: var(--text-2);
}
.api {
  align-items: flex-start;
  padding-top: 12px;
  padding-bottom: 12px;
}
.radio {
  margin-top: 2px;
  width: 18px;
  height: 18px;
  flex: none;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1.5px var(--text-3);
  display: grid;
  place-items: center;
}
.radio.on {
  background: var(--accent);
  box-shadow: none;
}
.radio.on span {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #fff;
}
.api-info {
  flex: 1;
  min-width: 0;
}
.api-name {
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 8px;
}
.ver {
  font-weight: 500;
  font-size: 11px;
  color: var(--text-2);
}
.status {
  font-size: 10.5px;
  font-weight: 700;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--fill);
}
.status.ok {
  color: #1f9d48;
  background: rgba(48, 209, 88, 0.15);
}
.status.error {
  color: #e5383b;
  background: rgba(255, 69, 58, 0.14);
}
.api-desc {
  margin-top: 2px;
  font-size: 12px;
  color: var(--text-2);
}
.api-err {
  margin-top: 6px;
  font-size: 12px;
  color: #e5383b;
  user-select: text;
}
.caps {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}
.cap {
  font-size: 11px;
  padding: 2px 7px;
  border-radius: 5px;
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}
.cap.off {
  background: var(--fill);
  color: var(--text-3);
  text-decoration: line-through;
}
.link,
.del {
  width: 28px;
  height: 28px;
  border-radius: 6px;
  display: grid;
  place-items: center;
  color: var(--text-2);
}
.link:hover,
.del:hover {
  background: var(--fill);
}
.import .text-input {
  flex: 1;
}
.alert .pre {
  white-space: pre-wrap;
  font-size: 12px;
  user-select: text;
}
.logs-toggle {
  margin: 8px 4px;
  font-size: 12px;
  color: var(--accent);
}
.logs {
  max-height: 220px;
  overflow: auto;
  padding: 8px 12px;
  font-family: ui-monospace, 'JetBrains Mono', monospace;
  font-size: 11px;
  user-select: text;
}
.log.error {
  color: #e5383b;
}
.log.warn {
  color: #c98a00;
}
.select {
  height: 28px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border-radius: 6px;
  border: 0;
  padding: 0 8px 0 10px;
  background: var(--fill);
  color: var(--text);
  font-size: 13px;
  cursor: pointer;
  transition: background 0.15s ease;
}
.select:hover {
  background: var(--fill-strong);
}
.select svg {
  opacity: 0.55;
}
.switch {
  appearance: none;
  width: 38px;
  height: 22px;
  border-radius: 11px;
  background: var(--fill-strong);
  position: relative;
  transition: background 0.2s;
  margin: 0;
}
.switch::after {
  content: '';
  position: absolute;
  left: 2px;
  top: 2px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.25);
  transition: transform 0.25s var(--ease-spring);
}
.switch:checked {
  background: #30d158;
}
.switch:checked::after {
  transform: translateX(16px);
}
.switch:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}
.about {
  line-height: 1.6;
}
</style>

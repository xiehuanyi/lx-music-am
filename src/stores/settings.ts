import { reactive, watch } from 'vue'
import { api } from '../lib/api'
import type { DownloadFileName, Quality, Source } from '../lib/types'
import { debounce } from '../lib/format'

export interface Settings {
  source: Source
  quality: Quality
  theme: 'auto' | 'light' | 'dark'
  autoSkip: boolean
  showTranslation: boolean
  showRoma: boolean
  lyricBlur: boolean
  animatedBackground: boolean
  /** 低性能模式：关闭模糊/动画，播放页使用静态封面背景。 */
  perfMode: boolean
  volume: number
  shuffle: boolean
  repeat: 'off' | 'all' | 'one'
  searchHistory: string[]
  downloadPath: string
  downloadFileName: DownloadFileName
  downloadQuality: Quality
  downloadParallel: number
  downloadSkipExisting: boolean
  downloadOtherSource: boolean
  downloadSaveLyric: boolean
  downloadEmbedPic: boolean
  downloadEmbedLyric: boolean
  showLyricPanel: boolean
  showSourceSwitch: boolean
  /** Last platform picked in the source switch, shared by Home and Search. */
  lastSource: Source | 'all'
  navBrowse: boolean
  navCharts: boolean
  navBili: boolean
  navDownloads: boolean
  navPlaylists: boolean
  windowControls: 'right' | 'left'
}

export const settings = reactive<Settings>({
  source: 'tx',
  quality: '320k',
  theme: 'auto',
  autoSkip: true,
  showTranslation: true,
  showRoma: false,
  lyricBlur: true,
  animatedBackground: true,
  perfMode: false,
  volume: 0.8,
  shuffle: false,
  repeat: 'all',
  searchHistory: [],
  downloadPath: '',
  downloadFileName: 'name-singer',
  downloadQuality: '320k',
  downloadParallel: 2,
  downloadSkipExisting: true,
  downloadOtherSource: true,
  downloadSaveLyric: true,
  downloadEmbedPic: true,
  downloadEmbedLyric: true,
  showLyricPanel: true,
  showSourceSwitch: true,
  lastSource: 'all',
  navBrowse: true,
  navCharts: true,
  navBili: true,
  navDownloads: true,
  navPlaylists: true,
  windowControls: 'right',
})

let loaded = false
export async function loadSettings() {
  try {
    const saved = await api.storeGet<Partial<Settings>>('settings')
    if (saved) Object.assign(settings, saved)
  } catch (e) {
    console.warn('settings', e)
  }
  loaded = true
  applyTheme()
}

const save = debounce(() => {
  if (loaded) api.storeSet('settings', settings).catch(() => {})
}, 400)
watch(settings, save, { deep: true })

const media = window.matchMedia('(prefers-color-scheme: dark)')
export function applyTheme() {
  const dark = settings.theme === 'dark' || (settings.theme === 'auto' && media.matches)
  document.documentElement.dataset.theme = dark ? 'dark' : 'light'
}
media.addEventListener('change', applyTheme)
watch(() => settings.theme, applyTheme)

watch(
  () => settings.perfMode,
  v => document.documentElement.classList.toggle('perf', v),
  { immediate: true },
)

export function pushHistory(q: string) {
  q = q.trim()
  if (!q) return
  settings.searchHistory = [q, ...settings.searchHistory.filter(x => x !== q)].slice(0, 12)
}

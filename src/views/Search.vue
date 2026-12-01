<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, cached } from '../lib/api'
import type { MusicInfo, Source } from '../lib/types'
import { SOURCES, SOURCE_NAMES } from '../lib/types'
import { pushHistory, settings } from '../stores/settings'
import { playList, shufflePlay } from '../stores/player'
import Segmented from '../components/Segmented.vue'
import SongTable from '../components/SongTable.vue'
import Icon from '../components/Icon.vue'

const route = useRoute()
const router = useRouter()
const q = computed(() => String(route.query.q ?? '').trim())
const source = ref<Source>((route.query.source as Source) || settings.source)
const songs = ref<MusicInfo[]>([])
const page = ref(0)
const allPage = ref(1)
const total = ref(0)
const loading = ref(false)
const error = ref('')
const hot = ref<string[]>([])
const sentinel = ref<HTMLElement>()
let seq = 0

const options = SOURCES.map(s => ({ value: s, label: SOURCE_NAMES[s] }))

async function more(reset = false) {
  if (!q.value) return
  if (reset) {
    seq++
    songs.value = []
    page.value = 0
    allPage.value = 1
    error.value = ''
  }
  if (loading.value && !reset) return
  if (page.value >= allPage.value) return
  const my = seq
  loading.value = true
  try {
    const r = await api.search(source.value, q.value, page.value + 1, 30)
    if (my !== seq) return
    const have = new Set(songs.value.map(s => s.id))
    songs.value.push(...r.list.filter(s => !have.has(s.id)))
    page.value++
    allPage.value = r.allPage || 1
    total.value = r.total
  } catch (e) {
    if (my === seq) error.value = e instanceof Error ? e.message : String(e)
  } finally {
    if (my === seq) loading.value = false
  }
}

watch([q, source], () => {
  if (q.value) pushHistory(q.value)
  void more(true)
}, { immediate: true })
watch(source, s => router.replace({ query: { ...route.query, source: s } }))
watch(
  () => settings.source,
  async s => {
    hot.value = await cached(`hot:${s}`, () => api.hotSearch(s)).catch(() => [])
  },
  { immediate: true },
)

let io: IntersectionObserver | undefined
onMounted(() => {
  io = new IntersectionObserver(es => es.some(e => e.isIntersecting) && more(), { rootMargin: '600px' })
  if (sentinel.value) io.observe(sentinel.value)
})
onBeforeUnmount(() => io?.disconnect())
const go = (t: string) => router.push({ path: '/search', query: { q: t } })
</script>

<template>
  <div class="page">
    <template v-if="q">
      <div class="head">
        <h1 class="page-title ellipsis">“{{ q }}”</h1>
        <div class="actions" v-if="songs.length">
          <button class="pill-btn" @click="playList(songs, 0)"><Icon name="play" :size="14" />播放</button>
          <button class="pill-btn" @click="shufflePlay(songs)"><Icon name="shuffle" :size="15" />随机播放</button>
        </div>
      </div>
      <div class="bar">
        <Segmented v-model="source" :options="options" />
        <span v-if="total" class="count">{{ total.toLocaleString() }} 个结果</span>
      </div>
      <SongTable v-if="songs.length" :songs="songs" />
      <div v-else-if="!loading && !error" class="empty"><b>没有结果</b>换个关键词，或者换个平台试试。</div>
      <div v-if="error" class="empty"><b>搜索出错了</b>{{ error }}</div>
      <div ref="sentinel" class="foot">
        <span v-if="loading" class="spin" />
        <span v-else-if="songs.length && page >= allPage" class="end">没有更多了</span>
      </div>
    </template>
    <template v-else>
      <h1 class="page-title">搜索</h1>
      <div v-if="settings.searchHistory.length">
        <h2 class="section-title">最近搜索</h2>
        <div class="chips">
          <button v-for="t in settings.searchHistory" :key="t" class="chip" @click="go(t)">{{ t }}</button>
          <button class="chip ghost" @click="settings.searchHistory = []">清除</button>
        </div>
      </div>
      <h2 class="section-title">热门搜索 · {{ SOURCE_NAMES[settings.source] }}</h2>
      <div class="hot">
        <button v-for="(t, i) in hot.slice(0, 30)" :key="t" class="hot-item" @click="go(t)">
          <span class="rank" :class="{ top: i < 3 }">{{ i + 1 }}</span><span class="ellipsis">{{ t }}</span>
        </button>
      </div>
      <div ref="sentinel" />
    </template>
  </div>
</template>

<style scoped>
.head {
  display: flex;
  align-items: center;
  gap: 18px;
}
.head .page-title {
  flex: 1;
  min-width: 0;
}
.actions {
  display: flex;
  gap: 10px;
}
.bar {
  display: flex;
  align-items: center;
  gap: 14px;
  margin-bottom: 14px;
}
.count {
  color: var(--text-2);
  font-size: 12px;
}
.foot {
  height: 70px;
  display: grid;
  place-items: center;
}
.end {
  color: var(--text-3);
  font-size: 12px;
}
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.chip.ghost {
  background: none;
  color: var(--accent);
}
.hot {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 2px 24px;
}
.hot-item {
  display: flex;
  align-items: center;
  gap: 12px;
  height: 40px;
  padding: 0 10px;
  border-radius: 8px;
  text-align: left;
  font-size: 14px;
  border-bottom: 1px solid var(--sep);
}
.hot-item:hover {
  background: var(--fill);
}
.rank {
  width: 20px;
  font-weight: 700;
  color: var(--text-3);
  font-variant-numeric: tabular-nums;
}
.rank.top {
  color: var(--accent);
}
</style>

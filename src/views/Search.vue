<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { cached } from '../lib/api'
import { hotSearchAll, searchAll, searchPlaylistsAll, songKey } from '../lib/aggregate'
import type { MusicInfo, SongListItem, Source } from '../lib/types'
import { SOURCE_NAMES } from '../lib/types'
import { pushHistory, settings } from '../stores/settings'
import { playList, shufflePlay } from '../stores/player'
import SongTable from '../components/SongTable.vue'
import Cover from '../components/Cover.vue'
import Icon from '../components/Icon.vue'
import SourceSwitch from '../components/SourceSwitch.vue'

const route = useRoute()
const router = useRouter()
const q = computed(() => String(route.query.q ?? '').trim())
const songs = ref<MusicInfo[]>([])
const page = ref(0)
const allPage = ref(1)
const loading = ref(false)
const error = ref('')
const hot = ref<string[]>([])
const sentinel = ref<HTMLElement>()
// Remember the platform filter across searches and restarts; "全部" is still
// one of the possible remembered values.
const active = ref<Source | 'all'>(settings.lastSource)
watch(active, v => (settings.lastSource = v))
let seq = 0
const type = ref<'music' | 'songlist'>('music')
const lists = ref<SongListItem[]>([])
const listPage = ref(0)
const listAllPage = ref(1)
const listLoading = ref(false)
const listError = ref('')
let listSeq = 0

const filtered = computed(() => (active.value === 'all' ? songs.value : songs.value.filter(s => s.source === active.value)))
const filteredLists = computed(() => (active.value === 'all' ? lists.value : lists.value.filter(l => l.source === active.value)))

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
    const r = await searchAll(q.value, page.value + 1, 30)
    if (my !== seq) return
    const have = new Set(songs.value.map(songKey))
    const added = r.list.filter(s => !have.has(songKey(s)))
    songs.value.push(...added)
    page.value++
    allPage.value = r.allPage || 1
    if (!added.length) allPage.value = page.value
  } catch (e) {
    if (my === seq) error.value = e instanceof Error ? e.message : String(e)
  } finally {
    if (my === seq) loading.value = false
  }
}

async function moreLists(reset = false) {
  if (!q.value) return
  if (reset) {
    listSeq++
    lists.value = []
    listPage.value = 0
    listAllPage.value = 1
    listError.value = ''
  }
  if (listLoading.value && !reset) return
  if (listPage.value >= listAllPage.value) return
  const my = listSeq
  listLoading.value = true
  try {
    const r = await searchPlaylistsAll(q.value, listPage.value + 1, 24)
    if (my !== listSeq) return
    const have = new Set(lists.value.map(l => `${l.source}:${l.id}`))
    const added = r.list.filter(l => !have.has(`${l.source}:${l.id}`))
    lists.value.push(...added)
    listPage.value++
    listAllPage.value = r.allPage || 1
    if (!added.length) listAllPage.value = listPage.value
  } catch (e) {
    if (my === listSeq) listError.value = e instanceof Error ? e.message : String(e)
  } finally {
    if (my === listSeq) listLoading.value = false
  }
}

function loadMore() {
  if (type.value === 'music') void more()
  else void moreLists()
}

function reload() {
  if (type.value === 'music') void more(true)
  else void moreLists(true)
}

watch(q, () => {
  if (q.value) pushHistory(q.value)
  reload()
}, { immediate: true })
watch(type, reload)

function openList(l: SongListItem) {
  void router.push({ path: `/playlist/${l.source}/${encodeURIComponent(l.id)}` })
}

let io: IntersectionObserver | undefined
onMounted(() => {
  cached('hot:all', hotSearchAll).then(h => (hot.value = h)).catch(() => {})
  io = new IntersectionObserver(es => es.some(e => e.isIntersecting) && loadMore(), { rootMargin: '600px' })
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
        <div class="actions" v-if="filtered.length">
          <button class="pill-btn" @click="playList(filtered, 0)"><Icon name="play" :size="14" />播放</button>
          <button class="pill-btn" @click="shufflePlay(filtered)"><Icon name="shuffle" :size="15" />随机播放</button>
        </div>
      </div>
      <div class="bar">
        <div class="type-tabs">
          <button :class="{ on: type === 'music' }" @click="type = 'music'">单曲</button>
          <button :class="{ on: type === 'songlist' }" @click="type = 'songlist'">歌单</button>
        </div>
        <Transition name="fade-blur">
          <SourceSwitch v-if="settings.showSourceSwitch" v-model="active" all />
        </Transition>
        <span v-if="type === 'music' && filtered.length" class="count">{{ filtered.length.toLocaleString() }} 个结果</span>
        <span v-else-if="type === 'songlist' && filteredLists.length" class="count">{{ filteredLists.length.toLocaleString() }} 个歌单</span>
      </div>
      <template v-if="type === 'music'">
        <div v-if="filtered.length" :key="active" class="results">
          <SongTable :songs="filtered" show-source />
        </div>
        <div v-else-if="songs.length && !loading" class="empty">
          <b>这个来源暂时没有结果</b>已加载 {{ songs.length.toLocaleString() }} 首其他来源的歌。<button class="link" @click="active = 'all'">看全部</button>
        </div>
        <div v-else-if="!loading && !error" class="empty"><b>没有结果</b>换个关键词试试。</div>
        <div v-if="error" class="empty"><b>搜索出错了</b>{{ error }}</div>
      </template>
      <template v-else>
        <div v-if="filteredLists.length" :key="active" class="cards">
          <button v-for="l in filteredLists" :key="`${l.source}:${l.id}`" class="card" @click="openList(l)">
            <Cover :src="l.img" :source="l.source" :px="240" :radius="10" :seed="l.id" icon="playlist" class="c-cover" />
            <div class="c-name">{{ l.name }}</div>
            <div class="c-sub ellipsis">{{ l.author || '未知创建者' }}</div>
            <div class="c-meta">
              <span v-if="l.total">{{ l.total.toLocaleString() }} 首</span>
              <span v-if="l.playCount">{{ l.playCount }} 播放</span>
              <span v-if="active === 'all'" class="c-src">{{ SOURCE_NAMES[l.source] }}</span>
            </div>
          </button>
        </div>
        <div v-else-if="lists.length && !listLoading" class="empty">
          <b>这个来源暂时没有结果</b>已加载 {{ lists.length.toLocaleString() }} 个其他来源的歌单。<button class="link" @click="active = 'all'">看全部</button>
        </div>
        <div v-else-if="!listLoading && !listError" class="empty"><b>没有结果</b>换个关键词试试。</div>
        <div v-if="listError" class="empty"><b>搜索出错了</b>{{ listError }}</div>
      </template>
      <div ref="sentinel" class="foot">
        <span v-if="type === 'music' ? loading : listLoading" class="spin" />
        <span v-else-if="type === 'music' ? songs.length && page >= allPage : lists.length && listPage >= listAllPage" class="end">没有更多了</span>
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
      <h2 class="section-title">热门搜索</h2>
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
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 14px;
  margin-bottom: 14px;
  min-height: 18px;
}
.count {
  color: var(--text-2);
  font-size: 12px;
}
.results {
  animation: fadein 0.24s ease;
}
@keyframes fadein {
  from {
    opacity: 0;
    transform: translateY(4px);
  }
}
.link {
  margin-left: 8px;
  color: var(--accent);
  font-weight: 600;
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
.type-tabs {
  display: flex;
  gap: 6px;
}
.type-tabs button {
  height: 26px;
  padding: 0 14px;
  border-radius: 8px;
  background: var(--fill);
  color: var(--text-2);
  font-size: 13px;
  font-weight: 600;
}
.type-tabs button.on {
  background: var(--accent);
  color: #fff;
}
.cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(172px, 1fr));
  gap: 20px 18px;
  animation: fadein 0.24s ease;
}
.card {
  min-width: 0;
  padding: 0;
  background: none;
  text-align: left;
}
.c-cover {
  width: 100%;
  aspect-ratio: 1;
}
.c-name {
  margin-top: 10px;
  font-size: 13px;
  font-weight: 500;
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  min-height: 38px;
}
.card:hover .c-name {
  color: var(--accent);
}
.c-sub {
  margin-top: 2px;
  font-size: 12px;
  color: var(--text-2);
}
.c-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  margin-top: 4px;
  font-size: 11px;
  color: var(--text-3);
}
.c-src {
  color: var(--accent);
}
</style>

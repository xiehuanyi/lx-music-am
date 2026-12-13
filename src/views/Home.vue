<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { api, cached, img } from '../lib/api'
import type { BoardItem, BoardListResult, SongListItem, Source } from '../lib/types'
import { SOURCE_NAMES } from '../lib/types'
import { settings } from '../stores/settings'
import { library } from '../stores/library'
import { playList, playSong } from '../stores/player'
import { toast } from '../stores/ui'
import Tile from '../components/Tile.vue'
import Icon from '../components/Icon.vue'
import Cover from '../components/Cover.vue'
import SourceSwitch from '../components/SourceSwitch.vue'

const router = useRouter()
const boards = ref<BoardItem[]>([])
const heroes = ref<{ board: BoardItem; data: BoardListResult | null }[]>([])
const lists = ref<SongListItem[]>([])
const loading = ref(true)
const error = ref('')

const greeting = computed(() => {
  const h = new Date().getHours()
  return h < 5 ? '夜深了' : h < 11 ? '早上好' : h < 14 ? '中午好' : h < 18 ? '下午好' : '晚上好'
})

async function load(source: Source) {
  loading.value = true
  error.value = ''
  try {
    const [b, sorts] = await Promise.all([
      cached(`boards:${source}`, () => api.leaderboards(source)),
      cached(`sorts:${source}`, () => api.songlistSorts(source)),
    ])
    boards.value = b
    heroes.value = b.slice(0, 3).map(board => ({ board, data: null }))
    heroes.value.forEach((h, i) => {
      cached(`board:${source}:${h.board.bangid}:1`, () => api.leaderboardList(source, h.board.bangid, 1))
        .then(d => (heroes.value[i] = { board: h.board, data: d }))
        .catch(() => {})
    })
    const page = await cached(`sl:${source}:${sorts[0]?.id ?? ''}::1`, () => api.songlistList(source, sorts[0]?.id ?? '', '', 1))
    lists.value = page.list.slice(0, 12)
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  } finally {
    loading.value = false
  }
}
watch(() => settings.source, load, { immediate: true })
// Picking a platform on Home is also the last source used, so Search opens on it.
watch(() => settings.source, v => (settings.lastSource = v))

function heroCover(h: { board: BoardItem; data: BoardListResult | null }) {
  return h.data?.list.find(s => s.meta.picUrl)?.meta.picUrl || h.board.pic || ''
}
async function playBoard(b: BoardItem) {
  try {
    const d = await cached(`board:${settings.source}:${b.bangid}:1`, () => api.leaderboardList(settings.source, b.bangid, 1))
    playList(d.list, 0)
  } catch (e) {
    toast(String(e), 'error')
  }
}
async function playSongList(l: SongListItem) {
  try {
    const d = await cached(`sld:${l.source}:${l.id}:1`, () => api.songlistDetail(l.source, l.id, 1))
    playList(d.list, 0)
  } catch (e) {
    toast(String(e), 'error')
  }
}
</script>

<template>
  <div class="page">
    <div class="hello">{{ greeting }}</div>
    <h1 class="page-title">主页</h1>
    <div class="src-row">
      <Transition name="fade-blur">
        <SourceSwitch v-if="settings.showSourceSwitch" v-model="settings.source" />
      </Transition>
    </div>

    <div v-if="error" class="empty"><b>暂时连不上{{ SOURCE_NAMES[settings.source] }}</b>{{ error }}</div>

    <section class="heroes">
      <template v-if="heroes.length">
        <div v-for="h in heroes" :key="h.board.id" class="hero" @click="router.push(`/chart/${settings.source}/${h.board.bangid}`)">
          <div class="hero-bg" :style="heroCover(h) ? { backgroundImage: `url(${img(heroCover(h), settings.source, 300)})` } : {}" />
          <div class="hero-in">
            <div class="kicker">排行榜 · {{ SOURCE_NAMES[settings.source] }}</div>
            <div class="hero-title">{{ h.board.name }}</div>
            <ol v-if="h.data" class="top3">
              <li v-for="(s, k) in h.data.list.slice(0, 3)" :key="s.id"><b>{{ k + 1 }}</b><span class="ellipsis">{{ s.name }} <i>— {{ s.singer }}</i></span></li>
            </ol>
            <div v-else class="top3 ph"><span class="skeleton" /><span class="skeleton" /><span class="skeleton" /></div>
          </div>
          <Cover class="hero-art" :src="heroCover(h)" :source="settings.source" :px="300" :radius="8" />
          <button class="hero-play" title="播放" @click.stop="playBoard(h.board)"><Icon name="play" :size="18" /></button>
        </div>
      </template>
      <template v-else-if="loading">
        <div v-for="i in 3" :key="i" class="hero skeleton" />
      </template>
    </section>

    <template v-if="library.recent.length">
      <h2 class="section-title">
        <RouterLink to="/library/recent">最近播放 <span class="more"><Icon name="chevronRight" :size="16" :stroke="2.2" /></span></RouterLink>
      </h2>
      <div class="shelf">
        <Tile
          v-for="s in library.recent.slice(0, 14)"
          :key="s.id"
          :title="s.name"
          :subtitle="s.singer"
          :src="s.meta.picUrl"
          :source="s.source"
          @open="playSong(s)"
          @play="playSong(s)"
        />
      </div>
    </template>

    <h2 class="section-title">
      <RouterLink to="/browse">热门歌单 <span class="more"><Icon name="chevronRight" :size="16" :stroke="2.2" /></span></RouterLink>
    </h2>
    <div class="grid">
      <template v-if="lists.length">
        <Tile
          v-for="l in lists"
          :key="l.id"
          :title="l.name"
          :subtitle="l.author"
          :src="l.img"
          :source="l.source"
          :badge="l.playCount"
          @open="router.push(`/playlist/${l.source}/${encodeURIComponent(l.id)}`)"
          @play="playSongList(l)"
        />
      </template>
      <template v-else-if="loading"><div v-for="i in 12" :key="i" class="skeleton sq" /></template>
    </div>

    <template v-if="boards.length > 3">
      <h2 class="section-title">
        <RouterLink to="/charts">更多榜单 <span class="more"><Icon name="chevronRight" :size="16" :stroke="2.2" /></span></RouterLink>
      </h2>
      <div class="shelf">
        <Tile
          v-for="b in boards.slice(3, 17)"
          :key="b.id"
          :title="b.name"
          :subtitle="SOURCE_NAMES[settings.source]"
          :src="b.pic"
          :source="settings.source"
          :seed="b.pic ? '' : b.name"
          @open="router.push(`/chart/${settings.source}/${b.bangid}`)"
          @play="playBoard(b)"
        />
      </div>
    </template>
  </div>
</template>

<style scoped>
.hello {
  margin-top: 6px;
  font-size: 13px;
  font-weight: 600;
  color: var(--text-2);
}
.page-title {
  margin-top: 0;
}
.src-row {
  margin: 4px 0 18px;
}
.heroes {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 20px;
}
.hero {
  position: relative;
  aspect-ratio: 16 / 10;
  border-radius: 12px;
  overflow: hidden;
  color: #fff;
  box-shadow: var(--shadow-art);
  isolation: isolate;
  transition: transform 0.4s var(--ease-spring);
}
.hero:hover {
  transform: translateY(-2px);
}
.hero-bg {
  position: absolute;
  inset: -40px;
  z-index: -1;
  background: linear-gradient(135deg, #7a3e5a, #2b2d4f) center / cover;
  filter: blur(28px) saturate(1.7) brightness(0.72);
  transform: scale(1.2);
}
.hero-in {
  position: absolute;
  inset: 18px 18px 18px 18px;
  right: 42%;
  display: flex;
  flex-direction: column;
}
.kicker {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  opacity: 0.75;
}
.hero-title {
  font-family: var(--font-display);
  font-size: clamp(18px, 1.8vw, 26px);
  font-weight: 800;
  letter-spacing: -0.02em;
  line-height: 1.12;
  margin: 4px 0 auto;
}
.top3 {
  margin: 0;
  padding: 0;
  list-style: none;
  font-size: 12px;
  line-height: 1.65;
}
.top3 li {
  display: flex;
  gap: 8px;
  min-width: 0;
}
.top3 b {
  width: 10px;
  flex: none;
  font-weight: 800;
  opacity: 0.9;
}
.top3 i {
  font-style: normal;
  opacity: 0.7;
}
.top3.ph {
  display: grid;
  gap: 6px;
  padding: 0;
}
.top3.ph .skeleton {
  height: 10px;
  border-radius: 4px;
  opacity: 0.4;
}
.hero-art {
  position: absolute;
  right: 18px;
  top: 50%;
  width: 34%;
  transform: translateY(-50%) rotate(3deg);
  box-shadow: 0 12px 30px rgba(0, 0, 0, 0.35);
}
.hero-play {
  position: absolute;
  left: 16px;
  bottom: 14px;
  width: 36px;
  height: 36px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: rgba(255, 255, 255, 0.95);
  color: #111;
  opacity: 0;
  transform: scale(0.9);
  transition: all 0.25s var(--ease-spring);
}
.hero:hover .hero-play {
  opacity: 1;
  transform: scale(1);
}
.hero:hover .top3 {
  opacity: 0;
}
.top3 {
  transition: opacity 0.2s;
}
.shelf {
  display: grid;
  grid-auto-flow: column;
  grid-auto-columns: 168px;
  gap: 20px;
  overflow-x: auto;
  padding: 4px 2px 14px;
  margin: 0 -2px;
}
.skeleton.sq {
  aspect-ratio: 1;
}
@media (max-width: 1100px) {
  .heroes {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .heroes > :nth-child(3) {
    display: none;
  }
}
</style>

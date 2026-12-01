<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { api, cached } from '../lib/api'
import type { SongListItem, SongListSort, Source, TagsResult } from '../lib/types'
import { SOURCES, SOURCE_NAMES } from '../lib/types'
import { settings } from '../stores/settings'
import { playList } from '../stores/player'
import { toast } from '../stores/ui'
import Segmented from '../components/Segmented.vue'
import Tile from '../components/Tile.vue'
import Icon from '../components/Icon.vue'

const router = useRouter()
const source = ref<Source>(settings.source)
const sorts = ref<SongListSort[]>([])
const tags = ref<TagsResult | null>(null)
const sort = ref('')
const tag = ref('')
const tagName = ref('')
const showTags = ref(false)
const items = ref<SongListItem[]>([])
const page = ref(0)
const done = ref(false)
const loading = ref(false)
const error = ref('')
const sentinel = ref<HTMLElement>()
let seq = 0

const options = SOURCES.map(s => ({ value: s, label: SOURCE_NAMES[s] }))

async function init() {
  const s = source.value
  sort.value = ''
  tag.value = ''
  tagName.value = ''
  tags.value = null
  try {
    sorts.value = await cached(`sorts:${s}`, () => api.songlistSorts(s))
    sort.value = sorts.value[0]?.id ?? ''
  } catch {
    sorts.value = []
  }
  cached(`tags:${s}`, () => api.songlistTags(s)).then(t => s === source.value && (tags.value = t)).catch(() => {})
  await more(true)
}

async function more(reset = false) {
  if (reset) {
    seq++
    items.value = []
    page.value = 0
    done.value = false
    error.value = ''
  }
  if ((loading.value && !reset) || done.value) return
  const my = seq
  const s = source.value
  loading.value = true
  try {
    const p = page.value + 1
    const r = await cached(`sl:${s}:${sort.value}:${tag.value}:${p}`, () => api.songlistList(s, sort.value, tag.value, p))
    if (my !== seq) return
    const have = new Set(items.value.map(i => i.id))
    const fresh = r.list.filter(i => !have.has(i.id))
    items.value.push(...fresh)
    page.value = p
    if (!fresh.length || items.value.length >= r.total || r.list.length < 1) done.value = true
  } catch (e) {
    if (my === seq) {
      error.value = e instanceof Error ? e.message : String(e)
      done.value = true
    }
  } finally {
    if (my === seq) loading.value = false
  }
}

watch(source, init, { immediate: true })
function pickSort(id: string) {
  sort.value = id
  void more(true)
}
function pickTag(id: string, name: string) {
  tag.value = id
  tagName.value = name
  showTags.value = false
  void more(true)
}
async function play(l: SongListItem) {
  try {
    const d = await cached(`sld:${l.source}:${l.id}:1`, () => api.songlistDetail(l.source, l.id, 1))
    playList(d.list, 0)
  } catch (e) {
    toast(String(e), 'error')
  }
}

let io: IntersectionObserver | undefined
onMounted(() => {
  io = new IntersectionObserver(es => es.some(e => e.isIntersecting) && items.value.length && more(), { rootMargin: '800px' })
  if (sentinel.value) io.observe(sentinel.value)
})
onBeforeUnmount(() => io?.disconnect())
</script>

<template>
  <div class="page">
    <h1 class="page-title">歌单广场</h1>
    <div class="bar">
      <Segmented v-model="source" :options="options" />
    </div>
    <div class="filters">
      <button v-for="s in sorts" :key="s.id" class="chip" :class="{ on: sort === s.id && !tag }" @click="tag = ''; pickSort(s.id)">{{ s.name }}</button>
      <span v-if="tags?.hotTag.length" class="sep" />
      <button v-for="t in tags?.hotTag.slice(0, 10) ?? []" :key="t.id" class="chip" :class="{ on: tag === t.id }" @click="pickTag(t.id, t.name)">
        {{ t.name }}
      </button>
      <button v-if="tagName && !tags?.hotTag.some(t => t.id === tag)" class="chip on">{{ tagName }}</button>
      <button v-if="tags?.tags.length" class="chip more" :class="{ open: showTags }" @click="showTags = !showTags">
        全部分类 <Icon name="chevronDown" :size="12" :stroke="2.2" />
      </button>
    </div>
    <Transition name="drop">
      <div v-if="showTags && tags" class="tag-groups">
        <div v-for="g in tags.tags" :key="g.name" class="tg">
          <div class="tg-name">{{ g.name }}</div>
          <div class="tg-list">
            <button v-for="t in g.list" :key="t.id" class="chip" :class="{ on: tag === t.id }" @click="pickTag(t.id, t.name)">{{ t.name }}</button>
          </div>
        </div>
      </div>
    </Transition>

    <div class="grid">
      <Tile
        v-for="l in items"
        :key="l.id"
        :title="l.name"
        :subtitle="l.author"
        :src="l.img"
        :source="l.source"
        :badge="l.playCount"
        @open="router.push(`/playlist/${l.source}/${encodeURIComponent(l.id)}`)"
        @play="play(l)"
      />
      <template v-if="loading && !items.length"><div v-for="i in 18" :key="i" class="skeleton sq" /></template>
    </div>
    <div v-if="error" class="empty"><b>加载失败</b>{{ error }}</div>
    <div ref="sentinel" class="foot"><span v-if="loading && items.length" class="spin" /></div>
  </div>
</template>

<style scoped>
.bar {
  margin-bottom: 14px;
}
.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  margin-bottom: 22px;
}
.sep {
  width: 1px;
  height: 16px;
  background: var(--sep);
  margin: 0 4px;
}
.chip.more {
  gap: 4px;
}
.chip.more.open :deep(.icon) {
  transform: rotate(180deg);
}
.tag-groups {
  margin: -8px 0 22px;
  padding: 14px 16px;
  border-radius: 12px;
  background: var(--row-alt);
  box-shadow: inset 0 0 0 1px var(--sep);
}
.tg {
  display: flex;
  gap: 14px;
  padding: 6px 0;
}
.tg-name {
  width: 56px;
  flex: none;
  padding-top: 4px;
  font-weight: 700;
  color: var(--text-2);
}
.tg-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.skeleton.sq {
  aspect-ratio: 1;
}
.foot {
  height: 80px;
  display: grid;
  place-items: center;
}
.drop-enter-active,
.drop-leave-active {
  transition: opacity 0.2s, transform 0.25s var(--ease-spring);
}
.drop-enter-from,
.drop-leave-to {
  opacity: 0;
  transform: translateY(-6px);
}
</style>

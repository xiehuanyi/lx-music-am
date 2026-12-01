<script setup lang="ts">
import { ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { api, cached } from '../lib/api'
import type { BoardItem, Source } from '../lib/types'
import { SOURCES, SOURCE_NAMES } from '../lib/types'
import { settings } from '../stores/settings'
import { playList } from '../stores/player'
import { toast } from '../stores/ui'
import Segmented from '../components/Segmented.vue'
import Tile from '../components/Tile.vue'

const router = useRouter()
const source = ref<Source>(settings.source)
const boards = ref<BoardItem[]>([])
const loading = ref(false)
const error = ref('')
const options = SOURCES.map(s => ({ value: s, label: SOURCE_NAMES[s] }))

watch(
  source,
  async s => {
    loading.value = true
    error.value = ''
    boards.value = []
    try {
      const b = await cached(`boards:${s}`, () => api.leaderboards(s))
      if (s === source.value) boards.value = b
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e)
    } finally {
      loading.value = false
    }
  },
  { immediate: true },
)

async function play(b: BoardItem) {
  try {
    const d = await cached(`board:${source.value}:${b.bangid}:1`, () => api.leaderboardList(source.value, b.bangid, 1))
    playList(d.list, 0)
  } catch (e) {
    toast(String(e), 'error')
  }
}
</script>

<template>
  <div class="page">
    <h1 class="page-title">排行榜</h1>
    <div class="bar"><Segmented v-model="source" :options="options" /></div>
    <div class="grid">
      <Tile
        v-for="b in boards"
        :key="b.id"
        :title="b.name"
        :subtitle="SOURCE_NAMES[source]"
        :src="b.pic"
        :source="source"
        :seed="b.pic ? '' : b.name + source"
        @open="router.push(`/chart/${source}/${b.bangid}`)"
        @play="play(b)"
      />
      <template v-if="loading"><div v-for="i in 18" :key="i" class="skeleton sq" /></template>
    </div>
    <div v-if="error" class="empty"><b>加载失败</b>{{ error }}</div>
  </div>
</template>

<style scoped>
.bar {
  margin-bottom: 22px;
}
.skeleton.sq {
  aspect-ratio: 1;
}
</style>

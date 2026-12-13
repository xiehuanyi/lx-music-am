<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import type { MusicInfo } from '../lib/types'
import { SOURCE_NAMES } from '../lib/types'
import { current, player, playList, toggle } from '../stores/player'
import { isLiked, toggleLike } from '../stores/library'
import { songMenu } from '../stores/songMenu'
import { useDragSort } from '../lib/dragSort'
import Cover from './Cover.vue'
import Icon from './Icon.vue'

const props = withDefaults(
  defineProps<{
    songs: MusicInfo[]
    covers?: boolean
    numbered?: boolean
    album?: boolean
    listId?: string
    showSource?: boolean
    reorderable?: boolean
  }>(),
  { covers: true, numbered: false, album: true, showSource: false },
)

const emit = defineEmits<{ move: [from: number, to: number] }>()
const router = useRouter()
const selected = ref<string[]>([])
const anchor = ref(-1)
const playingId = computed(() => current.value?.id)
const { from: dragFrom, down: dragDown, wasDragged } = useDragSort(
  () => props.reorderable,
  (from, to) => emit('move', from, to),
)

watch(
  () => props.songs,
  () => {
    selected.value = []
    anchor.value = -1
  },
)

function play(i: number) {
  const s = props.songs[i]
  if (s.id === playingId.value) return toggle()
  playList(props.songs, i)
}
function click(e: MouseEvent, i: number) {
  if (wasDragged()) return
  pick(e, i)
}
function pick(e: MouseEvent, i: number) {
  const id = props.songs[i].id
  if (e.shiftKey && anchor.value >= 0) {
    const a = Math.min(anchor.value, i)
    const b = Math.max(anchor.value, i)
    selected.value = props.songs.slice(a, b + 1).map(s => s.id)
    return
  }
  if (e.ctrlKey || e.metaKey) {
    const ids = new Set(selected.value)
    if (ids.has(id)) ids.delete(id)
    else ids.add(id)
    selected.value = [...ids]
  } else {
    selected.value = [id]
  }
  anchor.value = i
}

function menu(e: MouseEvent, i: number) {
  if (!selected.value.includes(props.songs[i].id)) {
    selected.value = [props.songs[i].id]
    anchor.value = i
  }
  const picked = props.songs.filter(s => selected.value.includes(s.id))
  songMenu(e, picked.length ? picked : [props.songs[i]], { router, listId: props.listId })
}
</script>

<template>
  <div class="table" :class="{ 'no-album': !album }">
    <div class="row head">
      <div class="c-idx" />
      <div>歌曲</div>
      <div>歌手</div>
      <div v-if="album">专辑</div>
      <div class="c-time">时长</div>
      <div />
    </div>
    <div v-if="reorderable && songs.length > 1" class="drag-tip">按住歌曲拖动可调整顺序</div>
    <div
      v-for="(s, i) in songs"
      :key="s.id + '_' + i"
      class="row"
      :class="{
        sel: selected.includes(s.id),
        now: s.id === playingId,
        dragging: dragFrom === i,
      }"
      :data-drag-row="i"
      @pointerdown="dragDown($event, i)"
      @click="click($event, i)"
      @dblclick="play(i)"
      @contextmenu="menu($event, i)"
    >
      <div class="c-idx">
        <div v-if="covers" class="thumb">
          <Cover :src="s.meta.picUrl" :source="s.source" :px="96" :radius="4" />
          <button class="over" @click.stop="play(i)">
            <Icon :name="s.id === playingId && player.playing ? 'pause' : 'play'" :size="14" />
          </button>
          <div v-if="s.id === playingId && player.playing" class="eq on-art"><i /><i /><i /></div>
        </div>
        <template v-else>
          <span class="num">{{ i + 1 }}</span>
          <button class="over plain" @click.stop="play(i)">
            <Icon :name="s.id === playingId && player.playing ? 'pause' : 'play'" :size="13" />
          </button>
          <div v-if="s.id === playingId" class="eq" :class="{ paused: !player.playing }"><i /><i /><i /></div>
        </template>
      </div>
      <div class="c-name">
        <span v-if="numbered && covers" class="rank">{{ i + 1 }}</span>
        <span class="ellipsis name" :title="s.name">{{ s.name }}</span>
        <span v-if="showSource" class="src" :title="SOURCE_NAMES[s.source]">{{ SOURCE_NAMES[s.source] }}</span>
      </div>
      <div class="ellipsis sub" :title="s.singer">{{ s.singer }}</div>
      <div v-if="album" class="ellipsis sub" :title="s.meta.albumName">{{ s.meta.albumName }}</div>
      <div class="c-time sub">{{ s.interval || '' }}</div>
      <div class="c-act">
        <button class="like" :class="{ on: isLiked(s) }" :title="isLiked(s) ? '取消喜欢' : '喜欢'" @click.stop="toggleLike(s)">
          <Icon :name="isLiked(s) ? 'heartFill' : 'heart'" :size="15" />
        </button>
        <button class="more" title="更多" @click.stop="menu($event, i)"><Icon name="ellipsis" :size="16" /></button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.table {
  --cols: 48px minmax(0, 3.2fr) minmax(0, 2fr) minmax(0, 2fr) 56px 64px;
  font-size: 13px;
}
.table.no-album {
  --cols: 48px minmax(0, 3.2fr) minmax(0, 2fr) 56px 64px;
}
.row {
  display: grid;
  grid-template-columns: var(--cols);
  align-items: center;
  column-gap: 14px;
  height: 50px;
  padding: 0 10px;
  border-radius: 7px;
  content-visibility: auto;
  contain-intrinsic-size: auto 50px;
}
.row:nth-child(odd):not(.head) {
  background: var(--row-alt);
}
.row:not(.head):hover {
  background: var(--row-hover);
}
.row.dragging {
  opacity: 0.25;
  pointer-events: none;
}
.row.sel,
.row.sel:hover,
.row:nth-child(odd):not(.head).sel {
  background: var(--accent);
  color: #fff;
}
.row.sel .sub,
.row.sel .src,
.row.sel .num {
  color: rgba(255, 255, 255, 0.85);
}
.head {
  height: 30px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-3);
  border-bottom: 1px solid var(--sep);
  border-radius: 0;
  margin-bottom: 4px;
}
.drag-tip {
  padding: 2px 10px 6px;
  font-size: 11px;
  line-height: 16px;
  color: var(--text-3);
}
.c-idx {
  position: relative;
  height: 40px;
  display: grid;
  place-items: center;
}
.thumb {
  position: relative;
  width: 40px;
  height: 40px;
}
.thumb :deep(.cover) {
  width: 40px;
}
.over {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  border-radius: 4px;
  color: #fff;
  background: rgba(0, 0, 0, 0.4);
  opacity: 0;
}
.over.plain {
  background: none;
  color: var(--text);
}
.row.sel .over.plain {
  color: #fff;
}
.row:hover .over {
  opacity: 1;
}
.row:hover .num,
.row:hover .eq:not(.on-art) {
  visibility: hidden;
}
.num {
  color: var(--text-2);
  font-variant-numeric: tabular-nums;
}
.row.now .num {
  visibility: hidden;
}
.row.now .name {
  color: var(--accent);
  font-weight: 600;
}
.row.sel.now .name {
  color: #fff;
}
.c-name {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.rank {
  width: 20px;
  flex: none;
  text-align: right;
  font-weight: 600;
  color: var(--text-2);
  font-variant-numeric: tabular-nums;
}
.name {
  min-width: 0;
}
.src {
  flex: none;
  font-size: 10.5px;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--fill);
  color: var(--text-2);
}
.sub {
  color: var(--text-2);
}
.c-time {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.c-act {
  display: flex;
  justify-content: flex-end;
  gap: 4px;
}
.c-act button {
  width: 26px;
  height: 26px;
  display: grid;
  place-items: center;
  border-radius: 6px;
  color: var(--text-2);
  opacity: 0;
}
.row:hover .c-act button,
.c-act .like.on {
  opacity: 1;
}
.c-act .like.on {
  color: var(--accent);
}
.row.sel .c-act button {
  color: #fff;
}
.c-act button:hover {
  background: var(--fill);
}
/* Playing indicator: three bouncing bars. */
.eq {
  position: absolute;
  display: flex;
  gap: 2px;
  align-items: flex-end;
  height: 12px;
}
.eq.on-art {
  inset: 0;
  align-items: center;
  justify-content: center;
  height: auto;
  background: rgba(0, 0, 0, 0.35);
  border-radius: 4px;
}
.eq i {
  width: 3px;
  height: 12px;
  border-radius: 1px;
  background: var(--accent);
  animation: eq 0.9s ease-in-out infinite;
  transform-origin: bottom;
}
.eq.on-art i {
  background: #fff;
  transform-origin: center;
}
.row.sel .eq i {
  background: #fff;
}
.eq i:nth-child(2) {
  animation-delay: -0.3s;
}
.eq i:nth-child(3) {
  animation-delay: -0.6s;
}
.eq.paused i {
  animation-play-state: paused;
}
.row:hover .eq.on-art {
  display: none;
}
@keyframes eq {
  0%,
  100% {
    transform: scaleY(0.3);
  }
  50% {
    transform: scaleY(1);
  }
}
</style>

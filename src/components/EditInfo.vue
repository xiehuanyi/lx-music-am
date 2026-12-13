<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { editLocalSong } from '../stores/local'
import { toast, ui } from '../stores/ui'
import Cover from './Cover.vue'

/** "编辑信息" for a local song: title / artist / album, written into the file's tags. */
const name = ref('')
const singer = ref('')
const album = ref('')
const busy = ref(false)
const error = ref('')
const first = ref<HTMLInputElement>()

watch(
  () => ui.editSong,
  async s => {
    if (!s) return
    name.value = s.name
    singer.value = s.singer
    album.value = s.meta.albumName ?? ''
    error.value = ''
    busy.value = false
    await nextTick()
    first.value?.select()
  },
)

function close() {
  if (!busy.value) ui.editSong = null
}

async function save() {
  const s = ui.editSong
  if (!s || busy.value) return
  if (!name.value.trim()) {
    error.value = '歌名不能为空'
    return
  }
  if (name.value === s.name && singer.value === s.singer && album.value === (s.meta.albumName ?? '')) {
    ui.editSong = null
    return
  }
  busy.value = true
  error.value = ''
  try {
    await editLocalSong(s, name.value, singer.value, album.value)
    ui.editSong = null
    toast('已保存')
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  } finally {
    busy.value = false
  }
}

function onKey(e: KeyboardEvent) {
  if (!ui.editSong) return
  // Keep typing (Space, arrows) away from the player's shortcuts.
  e.stopPropagation()
  if (e.key === 'Escape') close()
}
onMounted(() => window.addEventListener('keydown', onKey, true))
onBeforeUnmount(() => window.removeEventListener('keydown', onKey, true))
</script>

<template>
  <Transition name="dlg">
    <div v-if="ui.editSong" class="overlay" @mousedown.self="close">
      <form class="dialog" role="dialog" aria-modal="true" aria-label="编辑信息" @submit.prevent="save">
        <header>
          <Cover class="art" :src="ui.editSong.meta.picUrl" :source="ui.editSong.source" :px="160" :radius="6" />
          <div class="who">
            <div class="t ellipsis">{{ ui.editSong.name }}</div>
            <div class="s ellipsis">{{ ui.editSong.singer || '未知歌手' }}</div>
          </div>
        </header>
        <div class="grid">
          <label for="ei-name">歌名</label>
          <input id="ei-name" ref="first" v-model="name" class="text-input" spellcheck="false" />
          <label for="ei-singer">歌手</label>
          <input id="ei-singer" v-model="singer" class="text-input" spellcheck="false" />
          <label for="ei-album">专辑</label>
          <input id="ei-album" v-model="album" class="text-input" spellcheck="false" />
        </div>
        <p class="path ellipsis" :title="ui.editSong.meta.songId">{{ ui.editSong.meta.songId }}</p>
        <p class="note">会直接写进这个文件的标签，别的播放器也能看到。</p>
        <div v-if="error" class="err">{{ error }}</div>
        <div class="actions">
          <button type="button" class="btn" :disabled="busy" @click="close">取消</button>
          <button type="submit" class="btn ok" :disabled="busy"><span v-if="busy" class="spin" />保存</button>
        </div>
      </form>
    </div>
  </Transition>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  z-index: 500;
  display: grid;
  place-items: center;
  background: rgba(0, 0, 0, 0.18);
}
.dialog {
  width: min(440px, calc(100vw - 32px));
  padding: 20px;
  border-radius: 14px;
  background: var(--bg-elev);
  box-shadow: var(--shadow-pop);
}
header {
  display: flex;
  align-items: center;
  gap: 14px;
  padding-bottom: 16px;
  margin-bottom: 16px;
  border-bottom: 1px solid var(--sep);
}
.art {
  width: 64px;
  flex: none;
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.14);
  border-radius: 6px;
}
.who {
  min-width: 0;
}
.t {
  font-size: 15px;
  font-weight: 700;
}
.s {
  margin-top: 2px;
  font-size: 13px;
  color: var(--text-2);
}
.grid {
  display: grid;
  grid-template-columns: 44px 1fr;
  align-items: center;
  gap: 10px 12px;
}
label {
  text-align: right;
  font-size: 12.5px;
  color: var(--text-2);
}
.text-input {
  width: 100%;
  box-sizing: border-box;
  font: inherit;
  font-size: 13px;
  color: var(--text);
}
.path {
  margin: 16px 0 0;
  font-size: 11px;
  color: var(--text-3);
}
.note {
  margin: 4px 0 0;
  font-size: 11.5px;
  color: var(--text-3);
}
.err {
  margin-top: 10px;
  font-size: 12px;
  color: #e5383b;
  word-break: break-word;
}
.actions {
  margin-top: 18px;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
.btn {
  min-width: 76px;
  height: 30px;
  padding: 0 14px;
  border-radius: var(--radius-ctl);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  background: var(--fill);
  color: var(--text);
  font-size: 13px;
  font-weight: 500;
}
.btn:hover {
  background: var(--fill-strong);
}
.btn.ok {
  background: var(--accent);
  color: #fff;
  font-weight: 600;
}
.btn.ok:hover {
  background: var(--accent-hover);
}
.btn:disabled {
  opacity: 0.6;
  pointer-events: none;
}
.btn .spin {
  width: 12px;
  height: 12px;
  border-color: rgba(255, 255, 255, 0.35);
  border-top-color: #fff;
}
.dlg-enter-active,
.dlg-leave-active {
  transition: opacity 0.18s;
}
.dlg-enter-active .dialog,
.dlg-leave-active .dialog {
  transition: transform 0.25s var(--ease-spring);
}
.dlg-enter-from,
.dlg-leave-to {
  opacity: 0;
}
.dlg-enter-from .dialog,
.dlg-leave-to .dialog {
  transform: scale(0.94);
}
</style>

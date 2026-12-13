<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { detectSource, extractLink, fetchWholeList } from '../lib/importList'
import type { Source } from '../lib/types'
import { SOURCES, SOURCE_NAMES } from '../lib/types'
import { createPlaylist } from '../stores/library'
import { toast, ui } from '../stores/ui'
import Segmented from './Segmented.vue'

const router = useRouter()
const text = ref('')
const source = ref<Source>('wy')
const busy = ref(false)
const progress = ref('')
const error = ref('')
const input = ref<HTMLTextAreaElement>()
const options = SOURCES.map(s => ({ value: s, label: SOURCE_NAMES[s] }))

const link = computed(() => extractLink(text.value))
const detected = computed(() => detectSource(link.value))
watch(detected, s => s && (source.value = s))

let seq = 0
function close() {
  seq++
  busy.value = false
  progress.value = ''
  ui.importList = false
}

async function run() {
  if (!link.value || busy.value) return
  const my = ++seq
  busy.value = true
  error.value = ''
  progress.value = '正在读取歌单…'
  try {
    const r = await fetchWholeList(source.value, link.value, (have, total) => {
      if (my === seq) progress.value = `已读取 ${have}${total > have ? ` / ${total}` : ''} 首`
    })
    if (my !== seq) return
    if (!r.songs.length) throw new Error('这个歌单里没有歌')
    const l = createPlaylist(r.name, r.songs)
    toast(`已导入「${l.name}」，共 ${l.list.length} 首`)
    close()
    void router.push(`/library/list/${l.id}`)
  } catch (e) {
    if (my === seq) error.value = e instanceof Error ? e.message : String(e)
  } finally {
    if (my === seq) {
      busy.value = false
      progress.value = ''
    }
  }
}

function onKey(e: KeyboardEvent) {
  if (!ui.importList) return
  // Keep Space / Esc from reaching the player's global shortcuts while typing.
  e.stopPropagation()
  if (e.key === 'Escape') close()
}

watch(
  () => ui.importList,
  async open => {
    if (!open) return
    // A successful import closes the dialog and bumps `seq`, which makes the
    // previous run's `finally` skip its cleanup — reset the states here so the
    // next import starts fresh instead of sticking on the old progress text.
    seq++
    busy.value = false
    progress.value = ''
    text.value = ''
    error.value = ''
    await nextTick()
    input.value?.focus()
  },
)
onMounted(() => window.addEventListener('keydown', onKey, true))
onBeforeUnmount(() => window.removeEventListener('keydown', onKey, true))
</script>

<template>
  <Transition name="dlg">
    <div v-if="ui.importList" class="overlay" @mousedown.self="close">
      <div class="dialog" role="dialog" aria-modal="true" aria-label="导入歌单">
        <h2>导入歌单</h2>
        <p class="hint">粘贴网易云、QQ音乐、酷我、咪咕或酷狗的歌单链接（或 App 里「分享」复制的整段文字），会存成你的歌单。</p>
        <textarea
          ref="input"
          v-model="text"
          rows="3"
          spellcheck="false"
          placeholder="https://music.163.com/playlist?id=…"
          @keydown.enter.exact.prevent="run"
        />
        <div class="row">
          <span class="label">{{ detected ? '识别为' : '平台' }}</span>
          <Segmented v-model="source" :options="options" />
        </div>
        <div v-if="error" class="err">{{ error }}</div>
        <div v-else-if="progress" class="progress"><span class="spin" />{{ progress }}</div>
        <div class="actions">
          <button class="btn" @click="close">取消</button>
          <button class="btn ok" :disabled="!link || busy" @click="run">导入</button>
        </div>
      </div>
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
  width: min(460px, calc(100vw - 32px));
  padding: 20px;
  border-radius: 14px;
  background: var(--bg-elev);
  box-shadow: var(--shadow-pop);
}
h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
}
.hint {
  margin: 6px 0 12px;
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-2);
}
textarea {
  width: 100%;
  box-sizing: border-box;
  resize: none;
  padding: 8px 10px;
  border: 1px solid var(--sep);
  border-radius: 8px;
  background: var(--fill);
  color: var(--text);
  font: inherit;
  font-size: 13px;
  outline: none;
  user-select: text;
}
textarea:focus {
  border-color: var(--accent);
}
.row {
  margin-top: 12px;
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.label {
  font-size: 12px;
  color: var(--text-2);
}
.err {
  margin-top: 12px;
  font-size: 12px;
  color: #e5383b;
  word-break: break-word;
}
.progress {
  margin-top: 12px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  color: var(--text-2);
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
  opacity: 0.5;
  pointer-events: none;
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

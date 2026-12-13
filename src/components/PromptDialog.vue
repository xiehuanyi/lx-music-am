<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { ui } from '../stores/ui'

/** One-line naming dialog (playlists). WKWebView never shows window.prompt. */
const text = ref('')
const first = ref<HTMLInputElement>()

watch(
  () => ui.prompt,
  async p => {
    if (!p) return
    text.value = p.value
    await nextTick()
    first.value?.focus()
    first.value?.select()
  },
)

function close() {
  ui.prompt?.resolve(null)
}
function submit() {
  const p = ui.prompt
  if (!p) return
  p.resolve(text.value.trim())
}

function onKey(e: KeyboardEvent) {
  if (!ui.prompt) return
  e.stopPropagation()
  if (e.key === 'Escape') close()
}
onMounted(() => window.addEventListener('keydown', onKey, true))
onBeforeUnmount(() => window.removeEventListener('keydown', onKey, true))
</script>

<template>
  <Transition name="dlg">
    <div v-if="ui.prompt" class="overlay" @mousedown.self="close">
      <form class="dialog" role="dialog" aria-modal="true" :aria-label="ui.prompt.title" @submit.prevent="submit">
        <h3>{{ ui.prompt.title }}</h3>
        <input
          ref="first"
          v-model="text"
          class="text-input"
          spellcheck="false"
          :placeholder="ui.prompt.placeholder"
          @keydown.enter.prevent="submit"
        />
        <div class="actions">
          <button type="button" class="btn" @click="close">取消</button>
          <button type="submit" class="btn ok">{{ ui.prompt.okLabel }}</button>
        </div>
      </form>
    </div>
  </Transition>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  z-index: 520;
  display: grid;
  place-items: center;
  background: rgba(0, 0, 0, 0.18);
}
.dialog {
  width: min(380px, calc(100vw - 32px));
  padding: 20px;
  border-radius: 14px;
  background: var(--bg-elev);
  box-shadow: var(--shadow-pop);
}
h3 {
  margin: 0 0 14px;
  font-size: 15px;
  font-weight: 700;
}
.text-input {
  width: 100%;
  box-sizing: border-box;
  font: inherit;
  font-size: 13px;
  color: var(--text);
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

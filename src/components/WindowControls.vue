<script setup lang="ts">
// Windows-style caption buttons (minimise / maximise / close) for the frameless window.
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { isTauri } from '../lib/api'

withDefaults(defineProps<{ light?: boolean }>(), { light: false })
const maximized = ref(false)
let unlisten: (() => void) | undefined

async function win() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window')
  return getCurrentWindow()
}
async function refresh() {
  if (isTauri) maximized.value = await (await win()).isMaximized()
}
const minimize = async () => isTauri && (await win()).minimize()
const toggle = async () => {
  if (!isTauri) return
  await (await win()).toggleMaximize()
  void refresh()
}
const close = async () => isTauri && (await win()).close()

onMounted(async () => {
  if (!isTauri) return
  void refresh()
  unlisten = await (await win()).onResized(() => void refresh())
})
onBeforeUnmount(() => unlisten?.())
</script>

<template>
  <div class="wc" :class="{ light }">
    <button title="最小化" aria-label="最小化" @click="minimize">
      <svg viewBox="0 0 10 10"><path d="M1 5h8" /></svg>
    </button>
    <button :title="maximized ? '向下还原' : '最大化'" :aria-label="maximized ? '向下还原' : '最大化'" @click="toggle">
      <svg v-if="!maximized" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="8" rx="0.4" /></svg>
      <svg v-else viewBox="0 0 10 10"><path d="M2.8 2.8V1.2h6v6H7.2" /><rect x="1.2" y="2.8" width="6" height="6" rx="0.4" /></svg>
    </button>
    <button class="close" title="关闭到托盘，后台继续播放" aria-label="关闭" @click="close">
      <svg viewBox="0 0 10 10"><path d="m1 1 8 8M9 1 1 9" /></svg>
    </button>
  </div>
</template>

<style scoped>
.wc {
  display: flex;
  height: 100%;
}
button {
  width: 46px;
  height: 100%;
  display: grid;
  place-items: center;
  padding: 0;
  color: var(--text-2);
  transition: background 0.12s ease, color 0.12s ease;
}
button:hover {
  background: var(--fill);
  color: var(--text);
}
button:active {
  background: var(--fill-strong);
}
button.close:hover {
  background: #c42b1c;
  color: #fff;
}
button.close:active {
  background: #b12718;
  color: #fff;
}
.light button {
  color: rgba(255, 255, 255, 0.72);
}
.light button:hover {
  background: rgba(255, 255, 255, 0.14);
  color: #fff;
}
.light button.close:hover {
  background: #c42b1c;
  color: #fff;
}
svg {
  width: 11px;
  height: 11px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.05;
  stroke-linecap: square;
  shape-rendering: geometricPrecision;
}
</style>

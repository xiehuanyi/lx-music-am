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
    <button title="最小化" @click="minimize">
      <svg viewBox="0 0 10 10"><path d="M0 5h10" /></svg>
    </button>
    <button :title="maximized ? '向下还原' : '最大化'" @click="toggle">
      <svg v-if="!maximized" viewBox="0 0 10 10"><rect x="0.5" y="0.5" width="9" height="9" /></svg>
      <svg v-else viewBox="0 0 10 10"><path d="M2.5 2.5V.5h7v7h-2" /><rect x="0.5" y="2.5" width="7" height="7" /></svg>
    </button>
    <button class="close" title="关闭到托盘，后台继续播放" @click="close">
      <svg viewBox="0 0 10 10"><path d="m0 0 10 10M10 0 0 10" /></svg>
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
  color: var(--text);
  transition: background 0.1s;
}
button:hover {
  background: var(--fill);
}
button.close:hover {
  background: #c42b1c;
  color: #fff;
}
.light button {
  color: #fff;
}
.light button:hover {
  background: rgba(255, 255, 255, 0.14);
}
svg {
  width: 10px;
  height: 10px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1;
  shape-rendering: crispEdges;
}
</style>

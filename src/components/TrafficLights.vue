<script setup lang="ts">
import { isTauri } from '../lib/api'

async function win() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window')
  return getCurrentWindow()
}
const close = async () => isTauri && (await win()).close() // Rust intercepts: hide to menu bar, keep playing
const minimize = async () => isTauri && (await win()).minimize()
const zoom = async () => isTauri && (await win()).toggleMaximize()
</script>

<template>
  <div class="lights">
    <button class="l close" title="关闭到菜单栏，后台继续播放" @click="close">
      <svg viewBox="0 0 12 12"><path d="m3.6 3.6 4.8 4.8m0-4.8L3.6 8.4" /></svg>
    </button>
    <button class="l min" title="最小化" @click="minimize">
      <svg viewBox="0 0 12 12"><path d="M3 6h6" /></svg>
    </button>
    <button class="l zoom" title="缩放" @click="zoom">
      <svg viewBox="0 0 12 12"><path class="fill" d="M3.4 3.4h3.8L3.4 7.2zM8.6 8.6H4.8l3.8-3.8z" /></svg>
    </button>
  </div>
</template>

<style scoped>
.lights {
  display: flex;
  gap: 8px;
  padding: 0 2px;
}
.l {
  width: 12px;
  height: 12px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  box-shadow: inset 0 0 0 0.5px rgba(0, 0, 0, 0.18);
}
.close {
  background: #ff5f57;
}
.min {
  background: #febc2e;
}
.zoom {
  background: #28c840;
}
svg {
  width: 10px;
  height: 10px;
  opacity: 0;
  stroke: rgba(0, 0, 0, 0.55);
  stroke-width: 1.3;
  stroke-linecap: round;
  fill: none;
}
svg .fill {
  fill: rgba(0, 0, 0, 0.55);
  stroke: none;
}
.lights:hover svg {
  opacity: 1;
}
:global(.window-blurred) .l:not(:hover) {
  background: var(--fill-strong);
  box-shadow: none;
}
</style>

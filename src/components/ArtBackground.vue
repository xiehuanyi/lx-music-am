<script setup lang="ts">
// Living artwork background: a 6×6 sample of the cover, saturated and upscaled,
// on three slowly drifting layers. Cheap: no live blur filters.
import { ref, watch } from 'vue'
import { settings } from '../stores/settings'

const props = defineProps<{ src: string }>()
const layers = ref<{ key: number; url: string }[]>([])
let seq = 0

function load(src: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const im = new Image()
    im.crossOrigin = 'anonymous'
    im.onload = () => {
      const tiny = document.createElement('canvas')
      tiny.width = tiny.height = 6
      const t = tiny.getContext('2d', { willReadFrequently: true })!
      t.drawImage(im, 0, 0, 6, 6)
      const d = t.getImageData(0, 0, 6, 6)
      for (let i = 0; i < d.data.length; i += 4) {
        // Push saturation up and keep things in a mid brightness band.
        const r = d.data[i], g = d.data[i + 1], b = d.data[i + 2]
        const avg = (r + g + b) / 3
        const k = 1.75
        let nr = avg + (r - avg) * k, ng = avg + (g - avg) * k, nb = avg + (b - avg) * k
        const l = (nr + ng + nb) / 3
        const target = Math.min(150, Math.max(70, l))
        const f = l > 0 ? target / l : 1
        nr *= f; ng *= f; nb *= f
        d.data[i] = Math.max(0, Math.min(255, nr))
        d.data[i + 1] = Math.max(0, Math.min(255, ng))
        d.data[i + 2] = Math.max(0, Math.min(255, nb))
      }
      t.putImageData(d, 0, 0)
      const out = document.createElement('canvas')
      out.width = out.height = 64
      const o = out.getContext('2d')!
      o.imageSmoothingEnabled = true
      o.imageSmoothingQuality = 'high'
      o.drawImage(tiny, 0, 0, 64, 64)
      try {
        resolve(out.toDataURL('image/png'))
      } catch (e) {
        reject(e)
      }
    }
    im.onerror = reject
    im.src = src
  })
}

watch(
  () => props.src,
  async src => {
    if (!src) return
    const key = ++seq
    try {
      const url = await load(src)
      if (key !== seq) return
      layers.value = [...layers.value.slice(-1), { key, url }]
      setTimeout(() => {
        if (layers.value.length > 1) layers.value = layers.value.slice(-1)
      }, 1400)
    } catch {
      /* keep the previous background */
    }
  },
  { immediate: true },
)
</script>

<template>
  <div class="bg" :class="{ still: !settings.animatedBackground }">
    <TransitionGroup name="fade">
      <div v-for="l in layers" :key="l.key" class="set">
        <div class="layer a" :style="{ backgroundImage: `url(${l.url})` }" />
        <div class="layer b" :style="{ backgroundImage: `url(${l.url})` }" />
        <div class="layer c" :style="{ backgroundImage: `url(${l.url})` }" />
      </div>
    </TransitionGroup>
    <div class="shade" />
  </div>
</template>

<style scoped>
.bg {
  position: absolute;
  inset: 0;
  overflow: hidden;
  background: #2b2530;
}
.set {
  position: absolute;
  inset: 0;
}
.layer {
  position: absolute;
  background-size: cover;
  background-position: center;
  will-change: transform;
  /* Soft blobs: fade each layer out toward its edge so no outline shows. */
  -webkit-mask-image: radial-gradient(closest-side, #000 35%, transparent 100%);
  mask-image: radial-gradient(closest-side, #000 35%, transparent 100%);
}
.a {
  width: 150vmax;
  height: 150vmax;
  left: -40vmax;
  top: -55vmax;
  -webkit-mask-image: none;
  mask-image: none;
  animation: spin 70s linear infinite;
}
.b {
  width: 120vmax;
  height: 120vmax;
  right: -50vmax;
  bottom: -55vmax;
  opacity: 0.9;
  background-position: 80% 20%;
  animation: spin 48s linear infinite reverse;
}
.c {
  width: 90vmax;
  height: 90vmax;
  left: -25vmax;
  bottom: -45vmax;
  opacity: 0.8;
  background-position: 20% 80%;
  animation: spin 36s linear infinite;
  animation-delay: -12s;
}
.still .layer {
  animation: none;
}
.shade {
  position: absolute;
  inset: 0;
  background: radial-gradient(ellipse at 30% 40%, rgba(0, 0, 0, 0.05), rgba(0, 0, 0, 0.32));
}
@keyframes spin {
  from {
    transform: rotate(0deg) scale(1.15);
  }
  50% {
    transform: rotate(180deg) scale(1.3);
  }
  to {
    transform: rotate(360deg) scale(1.15);
  }
}
.fade-enter-active {
  transition: opacity 1.2s ease;
}
.fade-enter-from {
  opacity: 0;
}
</style>

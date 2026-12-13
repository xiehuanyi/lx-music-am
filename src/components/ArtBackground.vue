<script setup lang="ts">
// Living artwork background: a 6×6 sample of the cover, saturated and upscaled,
// on three slowly drifting layers. Cheap: no live blur filters.
//
// Memory: WebKit rasterizes a layer with a running transform animation at its
// laid-out size, so 150vmax layers cost ~100 MB each on a Retina screen (about
// 280 MB for the set, double during a cross-fade). Each layer is therefore laid
// out 1/20 of its visual size and blown up by `scale()`; the GPU does the
// upscaling and the whole set costs a few MB. The blob's soft edge is baked into
// the image instead of a CSS mask, which would need its own full-size buffer.
import { ref, watch } from 'vue'
import { settings } from '../stores/settings'

const props = defineProps<{ src: string }>()
const layers = ref<{ key: number; plain: string; soft: string }[]>([])
let seq = 0

function load(src: string): Promise<{ plain: string; soft: string }> {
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
        const plain = out.toDataURL('image/png')
        // Soft blob: the old `radial-gradient(closest-side, #000 35%, transparent)`
        // mask, baked into the pixels so the <img> needs no CSS mask.
        const g = o.createRadialGradient(32, 32, 0, 32, 32, 32)
        g.addColorStop(0.35, '#000')
        g.addColorStop(1, 'rgba(0,0,0,0)')
        o.globalCompositeOperation = 'destination-in'
        o.fillStyle = g
        o.fillRect(0, 0, 64, 64)
        resolve({ plain, soft: out.toDataURL('image/png') })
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
      const imgs = await load(src)
      if (key !== seq) return
      layers.value = [...layers.value.slice(-1), { key, ...imgs }]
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
  <div class="bg" :class="{ still: !settings.animatedBackground || settings.perfMode }">
    <TransitionGroup name="fade">
      <div v-for="l in layers" :key="l.key" class="set">
        <img class="layer a" :src="l.plain" alt="" draggable="false" />
        <img class="layer b" :src="l.soft" alt="" draggable="false" />
        <img class="layer c" :src="l.soft" alt="" draggable="false" />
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
  contain: strict;
}
.set {
  position: absolute;
  inset: 0;
}
/* Visual sizes are 150/120/90vmax; each box is 1/20 of that, centred on the same
   point, and `spin` scales it back up by 20 (see the note at the top). */
.layer {
  position: absolute;
  display: block;
  max-width: none;
  user-select: none;
  pointer-events: none;
}
.bg:not(.still) .layer {
  will-change: transform;
}
.a {
  width: 7.5vmax;
  height: 7.5vmax;
  left: calc(35vmax - 3.75vmax);
  top: calc(20vmax - 3.75vmax);
  animation: spin 70s linear infinite;
}
.b {
  width: 6vmax;
  height: 6vmax;
  left: calc(100vw - 10vmax - 3vmax);
  top: calc(100vh - 5vmax - 3vmax);
  opacity: 0.9;
  animation: spin 48s linear infinite reverse;
}
.c {
  width: 4.5vmax;
  height: 4.5vmax;
  left: calc(20vmax - 2.25vmax);
  top: calc(100vh - 2.25vmax);
  opacity: 0.8;
  animation: spin 36s linear infinite;
  animation-delay: -12s;
}
.still .layer {
  animation: none;
  transform: scale(20);
}
.shade {
  position: absolute;
  inset: 0;
  background: radial-gradient(ellipse at 30% 40%, rgba(0, 0, 0, 0.05), rgba(0, 0, 0, 0.32));
}
/* scale(1.15 → 1.3 → 1.15) on top of the ×20 blow-up. */
@keyframes spin {
  from {
    transform: rotate(0deg) scale(23);
  }
  50% {
    transform: rotate(180deg) scale(26);
  }
  to {
    transform: rotate(360deg) scale(23);
  }
}
.fade-enter-active {
  transition: opacity 1.2s ease;
}
.fade-enter-from {
  opacity: 0;
}
</style>

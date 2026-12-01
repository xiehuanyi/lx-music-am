<script setup lang="ts">
import { computed, ref } from 'vue'

const props = withDefaults(
  defineProps<{ value: number; max?: number; buffered?: number; light?: boolean; thick?: number }>(),
  { max: 1, buffered: 0, light: false, thick: 3 },
)
const emit = defineEmits<{ (e: 'input', v: number): void; (e: 'change', v: number): void }>()

const track = ref<HTMLElement>()
const dragging = ref(false)
const dragValue = ref(0)
const shown = computed(() => (dragging.value ? dragValue.value : props.value))
const pct = computed(() => (props.max > 0 ? Math.min(100, Math.max(0, (shown.value / props.max) * 100)) : 0))
const bufPct = computed(() => (props.max > 0 ? Math.min(100, (props.buffered / props.max) * 100) : 0))

function valueAt(e: PointerEvent): number {
  const r = track.value!.getBoundingClientRect()
  return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * props.max
}
function down(e: PointerEvent) {
  if (props.max <= 0) return
  dragging.value = true
  dragValue.value = valueAt(e)
  emit('input', dragValue.value)
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}
function move(e: PointerEvent) {
  if (!dragging.value) return
  dragValue.value = valueAt(e)
  emit('input', dragValue.value)
}
function up() {
  if (!dragging.value) return
  dragging.value = false
  emit('change', dragValue.value)
}
</script>

<template>
  <div
    class="slider"
    :class="{ light, dragging }"
    :style="{ '--h': thick + 'px' }"
    @pointerdown="down"
    @pointermove="move"
    @pointerup="up"
    @pointercancel="up"
  >
    <div ref="track" class="track">
      <div class="buf" :style="{ width: bufPct + '%' }" />
      <div class="fill" :style="{ width: pct + '%' }" />
      <div class="knob" :style="{ left: pct + '%' }" />
    </div>
  </div>
</template>

<style scoped>
.slider {
  position: relative;
  height: 16px;
  display: flex;
  align-items: center;
  touch-action: none;
}
.track {
  position: relative;
  width: 100%;
  height: var(--h);
  border-radius: 99px;
  background: var(--fill-strong);
  transition: height 0.15s;
}
.slider:hover .track,
.dragging .track {
  height: calc(var(--h) + 2px);
}
.buf {
  position: absolute;
  inset: 0 auto 0 0;
  border-radius: inherit;
  background: var(--fill-strong);
}
.fill {
  position: absolute;
  inset: 0 auto 0 0;
  border-radius: inherit;
  background: var(--text-2);
}
.knob {
  position: absolute;
  top: 50%;
  width: 11px;
  height: 11px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 0.5px 3px rgba(0, 0, 0, 0.35), 0 0 0 0.5px rgba(0, 0, 0, 0.1);
  transform: translate(-50%, -50%) scale(0);
  transition: transform 0.15s;
}
.slider:hover .knob,
.dragging .knob {
  transform: translate(-50%, -50%) scale(1);
}
/* On artwork backgrounds (Now Playing). */
.light .track {
  background: rgba(255, 255, 255, 0.22);
}
.light .buf {
  background: rgba(255, 255, 255, 0.14);
}
.light .fill {
  background: rgba(255, 255, 255, 0.85);
}
.light .knob {
  display: none;
}
.light:hover .fill,
.light.dragging .fill {
  background: #fff;
}
</style>

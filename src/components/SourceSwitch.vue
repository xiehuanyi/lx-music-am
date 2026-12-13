<script setup lang="ts">
import type { Source } from '../lib/types'
import { SOURCES, SOURCE_NAMES } from '../lib/types'

/** Compact platform switcher used on Home and Search. */
withDefaults(defineProps<{ modelValue: Source | 'all'; all?: boolean }>(), { all: false })
const emit = defineEmits<{ 'update:modelValue': [Source | 'all'] }>()
</script>

<template>
  <div class="src-switch" role="tablist" aria-label="音乐来源">
    <button v-if="all" role="tab" :aria-selected="modelValue === 'all'" :class="{ on: modelValue === 'all' }" @click="emit('update:modelValue', 'all')">
      全部
    </button>
    <button
      v-for="s in SOURCES"
      :key="s"
      role="tab"
      :aria-selected="modelValue === s"
      :class="{ on: modelValue === s }"
      @click="emit('update:modelValue', s)"
    >
      {{ SOURCE_NAMES[s] }}
    </button>
  </div>
</template>

<style scoped>
.src-switch {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
button {
  height: 26px;
  padding: 0 12px;
  border-radius: 999px;
  background: var(--fill);
  color: var(--text-2);
  font-size: 12px;
  font-weight: 600;
  transition: background 0.18s, color 0.18s, transform 0.15s var(--ease-spring);
}
button:hover {
  background: var(--fill-strong);
  color: var(--text);
}
button:active {
  transform: scale(0.96);
}
button.on {
  background: var(--accent);
  color: #fff;
}
</style>

<script setup lang="ts" generic="T extends string">
defineProps<{ options: { value: T; label: string }[] }>()
const model = defineModel<T>({ required: true })
</script>

<template>
  <div class="seg" role="tablist">
    <button
      v-for="o in options"
      :key="o.value"
      role="tab"
      :aria-selected="model === o.value"
      :class="{ on: model === o.value }"
      @click="model = o.value"
    >
      {{ o.label }}
    </button>
  </div>
</template>

<style scoped>
.seg {
  display: inline-flex;
  padding: 2px;
  gap: 2px;
  border-radius: 8px;
  background: var(--fill);
}
button {
  height: 24px;
  padding: 0 14px;
  border-radius: 6px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text);
  transition: background 0.15s, box-shadow 0.15s;
}
button:hover:not(.on) {
  background: var(--fill);
}
button.on {
  background: var(--bg-elev);
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.14), 0 0 0 0.5px rgba(0, 0, 0, 0.06);
}
:root[data-theme='dark'] button.on {
  background: rgba(255, 255, 255, 0.18);
}
</style>

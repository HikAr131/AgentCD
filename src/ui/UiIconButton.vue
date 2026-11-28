<script setup lang="ts">
import UiIcon from "./UiIcon.vue";
import type { IconName } from "./icons";

// A square button holding one icon; always named for assistive tech, tooltip repeats the name.
withDefaults(
  defineProps<{ icon: IconName; label: string; spinning?: boolean; disabled?: boolean; tooltip?: string }>(),
  { tooltip: undefined },
);
</script>

<template>
  <button
    type="button"
    class="ui-icon-button"
    :class="{ 'is-spinning': spinning }"
    :aria-label="label"
    :title="tooltip ?? label"
    :disabled="disabled"
  >
    <UiIcon :name="icon" :size="16" class="ui-icon-button__glyph" />
  </button>
</template>

<style scoped>
.ui-icon-button {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: var(--control-height);
  height: var(--control-height);
  border-radius: var(--radius-control);
  color: var(--muted);
  transition:
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out),
    transform var(--duration-press) var(--ease-out);
}
.ui-icon-button:hover:not(:disabled) {
  background: var(--fill-hover);
  color: var(--text);
}
.ui-icon-button:active:not(:disabled) {
  transform: scale(var(--press-scale));
}
.ui-icon-button:disabled {
  opacity: 0.45;
}
.is-spinning .ui-icon-button__glyph {
  animation: ui-icon-spin 0.9s linear infinite;
}
@keyframes ui-icon-spin {
  to {
    transform: rotate(360deg);
  }
}
@keyframes ui-icon-breathe {
  50% {
    opacity: 0.35;
  }
}
@media (prefers-reduced-motion: reduce) {
  .is-spinning .ui-icon-button__glyph {
    animation: ui-icon-breathe 1.6s ease-in-out infinite;
  }
}
</style>

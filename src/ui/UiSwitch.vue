<script setup lang="ts">
// A binary preference that applies at once; the switch itself is the state.
const model = defineModel<boolean>({ required: true });
defineProps<{ label: string; disabled?: boolean }>();
</script>

<template>
  <button
    type="button"
    role="switch"
    class="ui-switch"
    :aria-checked="model ? 'true' : 'false'"
    :aria-label="label"
    :disabled="disabled"
    @click="model = !model"
  >
    <span class="ui-switch__knob" aria-hidden="true" />
  </button>
</template>

<style scoped>
.ui-switch {
  position: relative;
  flex-shrink: 0;
  width: 38px;
  height: 22px;
  border-radius: var(--radius-pill);
  background: var(--fill-press);
  box-shadow: inset 0 0 0 0.5px var(--stroke);
  transition:
    background-color var(--duration-base) var(--ease-out),
    transform var(--duration-press) var(--ease-out);
}
.ui-switch:hover:not(:disabled) {
  background: color-mix(in srgb, var(--text) 14%, transparent);
}
.ui-switch:active:not(:disabled) {
  transform: scale(var(--press-scale));
}
.ui-switch[aria-checked="true"] {
  background: var(--accent-fill);
  box-shadow: none;
}
.ui-switch[aria-checked="true"]:hover:not(:disabled) {
  background: var(--accent-fill-hover);
}
.ui-switch:disabled {
  opacity: 0.45;
}
.ui-switch__knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--knob);
  box-shadow: var(--shadow-knob);
  transition: transform var(--duration-base) var(--ease-out);
}
.ui-switch[aria-checked="true"] .ui-switch__knob {
  transform: translateX(16px);
}
@media (prefers-reduced-motion: reduce) {
  .ui-switch__knob {
    transition: none;
  }
}
</style>

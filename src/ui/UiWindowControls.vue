<script setup lang="ts">
import UiIcon from "./UiIcon.vue";

// Minimize and close for a frameless window, thin 16 px shared icons. Close is the only control
// in the app that turns red on hover.
defineProps<{ minimizeLabel: string; maximizeLabel?: string; closeLabel: string }>();
defineEmits<{ minimize: []; maximize: []; close: [] }>();
</script>

<template>
  <div class="window-controls">
    <button type="button" class="window-controls__button" :aria-label="minimizeLabel" :title="minimizeLabel" @click="$emit('minimize')">
      <UiIcon name="window-minimize" :size="16" />
    </button>
    <button v-if="maximizeLabel" type="button" class="window-controls__button" :aria-label="maximizeLabel" :title="maximizeLabel" @click="$emit('maximize')">
      <UiIcon name="window-maximize" :size="16" />
    </button>
    <button
      type="button"
      class="window-controls__button window-controls__button--close"
      :aria-label="closeLabel"
      :title="closeLabel"
      @click="$emit('close')"
    >
      <UiIcon name="window-close" :size="16" />
    </button>
  </div>
</template>

<style scoped>
.window-controls {
  display: flex;
  gap: var(--space-1);
}
.window-controls__button {
  display: grid;
  place-items: center;
  width: 32px;
  height: var(--control-height);
  border-radius: var(--radius-control);
  color: var(--muted);
  transition:
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out);
}
.window-controls__button:hover {
  background: var(--fill-hover);
  color: var(--text);
}
.window-controls__button:active {
  background: var(--fill-press);
}
.window-controls__button--close:hover,
.window-controls__button--close:active {
  background: var(--danger-fill);
  color: var(--on-danger);
}
</style>

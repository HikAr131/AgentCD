<script setup lang="ts">
import { useId } from "vue";

// One row in a group: title, optional secondary line, control on the right. Separators start at
// the text and are drawn only between rows (macOS System Settings).
defineProps<{ title: string; subtitle?: string; disabled?: boolean }>();
const id = useId();
</script>

<template>
  <div class="ui-row" :class="{ 'is-disabled': disabled }">
    <div class="ui-row__copy">
      <span :id="`${id}-title`" class="ui-row__title">{{ title }}</span>
      <span v-if="subtitle || $slots.subtitle" class="ui-row__subtitle">
        <slot name="subtitle">{{ subtitle }}</slot>
      </span>
    </div>
    <div v-if="$slots.default" class="ui-row__control">
      <slot :labelled-by="`${id}-title`" />
    </div>
  </div>
</template>

<style scoped>
.ui-row {
  position: relative;
  display: flex;
  align-items: center;
  gap: var(--space-4);
  min-height: var(--row-height);
  padding: 7px var(--space-3) 7px var(--space-4);
}
.ui-row + .ui-row::before {
  content: "";
  position: absolute;
  top: 0;
  left: var(--space-4);
  right: var(--space-4);
  height: 1px;
  background: var(--separator);
}
.ui-row__copy {
  display: grid;
  flex: 1;
  min-width: 0;
}
.ui-row__title {
  color: var(--text);
}
.ui-row__subtitle {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.ui-row__control {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  gap: var(--space-2);
}
.is-disabled .ui-row__title {
  color: var(--muted);
}
</style>

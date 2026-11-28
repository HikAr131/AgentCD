<script setup lang="ts" generic="T extends string | number">
import { nextTick, ref } from "vue";

// A few mutually exclusive choices shown at once. No track, no border: the chosen segment sits
// on an accent tint (Hikari Tabs / segmented). Arrow keys move the choice, Tab enters once.
export interface SegmentOption<V> {
  value: V;
  label: string;
}

const model = defineModel<T>({ required: true });
const props = defineProps<{ options: SegmentOption<T>[]; label: string; disabled?: boolean }>();
const buttons = ref<HTMLButtonElement[]>([]);

async function choose(index: number) {
  if (props.disabled) return;
  const count = props.options.length;
  const next = ((index % count) + count) % count;
  model.value = props.options[next].value;
  await nextTick();
  buttons.value[next]?.focus();
}

function onKeydown(event: KeyboardEvent, index: number) {
  const moves: Record<string, number> = {
    ArrowRight: index + 1,
    ArrowDown: index + 1,
    ArrowLeft: index - 1,
    ArrowUp: index - 1,
    Home: 0,
    End: props.options.length - 1,
  };
  if (!(event.key in moves)) return;
  event.preventDefault();
  void choose(moves[event.key]);
}
</script>

<template>
  <div class="ui-segmented" role="radiogroup" :aria-label="label">
    <button
      v-for="(option, index) in options"
      :key="String(option.value)"
      ref="buttons"
      type="button"
      role="radio"
      class="ui-segmented__option"
      :aria-checked="option.value === model ? 'true' : 'false'"
      :tabindex="option.value === model ? 0 : -1"
      :disabled="disabled"
      @click="choose(index)"
      @keydown="onKeydown($event, index)"
    >
      {{ option.label }}
    </button>
  </div>
</template>

<style scoped>
.ui-segmented {
  display: inline-flex;
  gap: 2px;
}
.ui-segmented__option {
  height: var(--control-height);
  padding: 0 10px;
  border-radius: var(--radius-control);
  color: var(--muted);
  white-space: nowrap;
  transition:
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out),
    transform var(--duration-press) var(--ease-out);
}
.ui-segmented__option:hover:not(:disabled, [aria-checked="true"]) {
  background: var(--fill-hover);
  color: var(--text);
}
.ui-segmented__option:active:not(:disabled) {
  transform: scale(var(--press-scale));
}
.ui-segmented__option[aria-checked="true"] {
  background: var(--accent-tint);
  color: var(--accent-text);
}
.ui-segmented__option:disabled {
  opacity: 0.45;
}
</style>

<script setup lang="ts" generic="T extends string | number">
import { computed, nextTick, onBeforeUnmount, ref, useId } from "vue";
import UiIcon from "./UiIcon.vue";

// Pop-up button: one value out of a short list. The menu opens below (or above when the window
// has no room), keyboard follows the listbox pattern, Esc closes only the menu.
export interface SelectOption<V> {
  value: V;
  label: string;
}

const model = defineModel<T>({ required: true });
const props = defineProps<{ options: SelectOption<T>[]; label: string; disabled?: boolean }>();

const id = useId();
const open = ref(false);
const upward = ref(false);
const active = ref(0);
const root = ref<HTMLElement | null>(null);
const trigger = ref<HTMLButtonElement | null>(null);
const list = ref<HTMLElement | null>(null);

const selectedIndex = computed(() => Math.max(0, props.options.findIndex((o) => o.value === model.value)));
const selectedLabel = computed(() => props.options[selectedIndex.value]?.label ?? "");

function onDocumentPointer(event: PointerEvent) {
  if (root.value && !root.value.contains(event.target as Node)) close(false);
}

async function show() {
  if (props.disabled || open.value) return;
  active.value = selectedIndex.value;
  const rect = trigger.value?.getBoundingClientRect();
  const needed = props.options.length * 28 + 16;
  upward.value = !!rect && window.innerHeight - rect.bottom < needed && rect.top > needed;
  open.value = true;
  document.addEventListener("pointerdown", onDocumentPointer, true);
  await nextTick();
  list.value?.focus();
}

function close(returnFocus = true) {
  if (!open.value) return;
  open.value = false;
  document.removeEventListener("pointerdown", onDocumentPointer, true);
  if (returnFocus) trigger.value?.focus();
}

function choose(index: number) {
  const option = props.options[index];
  if (option) model.value = option.value;
  close();
}

function onTriggerKey(event: KeyboardEvent) {
  if (["ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) {
    event.preventDefault();
    void show();
  }
}

function onListKey(event: KeyboardEvent) {
  const last = props.options.length - 1;
  const moves: Record<string, () => void> = {
    ArrowDown: () => (active.value = Math.min(last, active.value + 1)),
    ArrowUp: () => (active.value = Math.max(0, active.value - 1)),
    Home: () => (active.value = 0),
    End: () => (active.value = last),
    Enter: () => choose(active.value),
    " ": () => choose(active.value),
    Escape: () => close(),
    Tab: () => close(),
  };
  const move = moves[event.key];
  if (!move) return;
  if (event.key !== "Tab") event.preventDefault();
  event.stopPropagation();
  move();
}

onBeforeUnmount(() => document.removeEventListener("pointerdown", onDocumentPointer, true));
</script>

<template>
  <div ref="root" class="ui-select">
    <button
      ref="trigger"
      type="button"
      class="ui-select__trigger"
      aria-haspopup="listbox"
      :aria-expanded="open ? 'true' : 'false'"
      :aria-controls="`${id}-list`"
      :disabled="disabled"
      @click="open ? close() : show()"
      @keydown="onTriggerKey"
    >
      <span class="sr-only">{{ label }}</span>
      <span class="ui-select__value">{{ selectedLabel }}</span>
      <UiIcon name="chevron-down" :size="12" class="ui-select__caret" :class="{ 'is-open': open }" />
    </button>
    <ul
      v-if="open"
      :id="`${id}-list`"
      ref="list"
      class="ui-select__menu"
      :class="{ 'is-upward': upward }"
      role="listbox"
      tabindex="-1"
      :aria-label="label"
      :aria-activedescendant="`${id}-option-${active}`"
      @keydown="onListKey"
    >
      <li
        v-for="(option, index) in options"
        :id="`${id}-option-${index}`"
        :key="String(option.value)"
        role="option"
        class="ui-select__option"
        :class="{ 'is-active': index === active, 'is-selected': index === selectedIndex }"
        :aria-selected="index === selectedIndex ? 'true' : 'false'"
        @pointerenter="active = index"
        @click="choose(index)"
      >
        <span>{{ option.label }}</span>
        <UiIcon v-if="index === selectedIndex" name="check" :size="14" />
      </li>
    </ul>
  </div>
</template>

<style scoped>
.ui-select {
  position: relative;
  display: inline-flex;
}
.ui-select__trigger {
  display: inline-flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  min-width: 112px;
  height: var(--control-height);
  padding: 0 10px 0 var(--space-3);
  border-radius: var(--radius-control);
  background: var(--fill-press);
  transition:
    background-color var(--duration-fast) var(--ease-out),
    transform var(--duration-press) var(--ease-out);
}
.ui-select__trigger:hover:not(:disabled),
.ui-select__trigger[aria-expanded="true"] {
  background: color-mix(in srgb, var(--text) 12%, transparent);
}
.ui-select__trigger:active:not(:disabled) {
  transform: scale(var(--press-scale));
}
.ui-select__trigger:disabled {
  opacity: 0.45;
}
.ui-select__value {
  white-space: nowrap;
}
.ui-select__caret {
  color: var(--muted);
  transition: transform var(--duration-base) var(--ease-out);
}
.ui-select__caret.is-open {
  transform: rotate(180deg);
}
.ui-select__menu {
  position: absolute;
  z-index: 40;
  top: calc(100% + 4px);
  right: 0;
  display: grid;
  gap: 2px;
  min-width: 100%;
  width: max-content;
  max-width: 280px;
  padding: var(--space-1);
  border-radius: var(--radius-card);
  background: var(--bg-sheet);
  box-shadow: var(--shadow-float);
  animation: ui-select-in var(--duration-fast) var(--ease-out);
}
.ui-select__menu.is-upward {
  top: auto;
  bottom: calc(100% + 4px);
}
.ui-select__menu:focus-visible {
  outline: none;
}
.ui-select__option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
  height: var(--control-height);
  padding: 0 var(--space-2) 0 10px;
  border-radius: var(--radius-control);
  white-space: nowrap;
  cursor: pointer;
}
.ui-select__option.is-active {
  background: var(--fill-press);
}
.ui-select__option.is-selected {
  color: var(--accent-text);
}
@keyframes ui-select-in {
  from {
    opacity: 0;
    transform: scale(0.98);
  }
}
@keyframes ui-select-fade {
  from {
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .ui-select__menu {
    animation-name: ui-select-fade;
  }
}
</style>

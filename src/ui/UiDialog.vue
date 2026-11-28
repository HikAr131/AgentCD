<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, useId, watch } from "vue";

// A modal sheet (floating layer): title, scrolling body, actions. Native <dialog> keeps focus
// inside and makes the rest of the window inert; Esc closes unless the dialog is busy.
const open = defineModel<boolean>("open", { required: true });
const props = withDefaults(defineProps<{ title: string; width?: number; persistent?: boolean }>(), {
  width: 440,
});

const id = useId();
const dialog = ref<HTMLDialogElement | null>(null);
let returnFocus: HTMLElement | null = null;

watch(
  open,
  async (value) => {
    await nextTick();
    const element = dialog.value;
    if (!element) return;
    if (value && !element.open) {
      returnFocus = document.activeElement as HTMLElement | null;
      element.showModal?.();
      if (!element.open) element.setAttribute("open", "");
      element.querySelector<HTMLElement>("[autofocus]")?.focus();
    } else if (!value && element.open) {
      element.close?.();
      element.removeAttribute("open");
      returnFocus?.focus({ preventScroll: true });
      returnFocus = null;
    }
  },
  { immediate: true },
);

function onCancel() {
  if (props.persistent) return;
  open.value = false;
}

onBeforeUnmount(() => {
  if (dialog.value?.open) dialog.value.close?.();
});
</script>

<template>
  <dialog
    ref="dialog"
    class="ui-sheet"
    :style="{ width: `min(${width}px, calc(100vw - 32px))` }"
    :aria-labelledby="`${id}-title`"
    @cancel.prevent="onCancel"
  >
    <template v-if="open">
      <header class="ui-sheet__head">
        <h2 :id="`${id}-title`" class="ui-sheet__title">{{ title }}</h2>
        <slot name="tools" />
      </header>
      <div class="ui-sheet__body"><slot /></div>
      <footer v-if="$slots.actions" class="ui-sheet__actions">
        <slot name="actions" />
      </footer>
    </template>
  </dialog>
</template>

<style scoped>
.ui-sheet {
  display: none;
  max-height: calc(100vh - 32px);
  margin: auto;
  padding: 0;
  overflow: hidden;
  border: 0;
  border-radius: var(--radius-card);
  background: var(--bg-sheet);
  box-shadow: var(--shadow-float);
  color: var(--text);
}
.ui-sheet[open] {
  display: flex;
  flex-direction: column;
  animation: ui-sheet-in var(--duration-base) var(--ease-out);
}
.ui-sheet::backdrop {
  background: var(--scrim);
  animation: ui-sheet-fade var(--duration-base) var(--ease-out);
}
.ui-sheet__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  flex-shrink: 0;
  padding: var(--space-4) var(--space-4) 0 var(--space-5);
  min-height: 44px;
}
.ui-sheet__title {
  font-size: var(--text-headline);
  line-height: var(--leading-headline);
}
.ui-sheet__body {
  flex: 1;
  min-height: 0;
  padding: var(--space-2) var(--space-5) var(--space-5);
  overflow-y: auto;
  overflow-wrap: anywhere;
  overscroll-behavior: contain;
}
.ui-sheet__actions {
  display: flex;
  flex-shrink: 0;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--space-2);
  padding: 0 var(--space-5) var(--space-5);
}
@keyframes ui-sheet-in {
  from {
    opacity: 0;
    transform: scale(0.98);
  }
}
@keyframes ui-sheet-fade {
  from {
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .ui-sheet[open] {
    animation-name: ui-sheet-fade;
  }
}
</style>

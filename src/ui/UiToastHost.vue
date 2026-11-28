<script setup lang="ts">
import { onBeforeUnmount, watch } from "vue";
import { messages } from "../i18n";
import UiIcon from "./UiIcon.vue";
import { currentToast, dismissToast } from "./toast";

// One short sentence at the bottom of the window that goes away by itself (floating layer L4).
let timer: ReturnType<typeof setTimeout> | undefined;

watch(currentToast, (toast) => {
  clearTimeout(timer);
  if (toast) timer = setTimeout(() => dismissToast(toast.id), toast.duration);
});

function runAction() {
  const toast = currentToast.value;
  if (!toast?.action) return;
  dismissToast(toast.id);
  toast.action.run();
}

onBeforeUnmount(() => clearTimeout(timer));
</script>

<template>
  <div class="ui-toast-host" aria-live="polite" aria-atomic="true">
    <Transition name="ui-toast">
      <div
        v-if="currentToast"
        :key="currentToast.id"
        class="ui-toast"
        :class="`ui-toast--${currentToast.tone}`"
        :role="currentToast.tone === 'danger' ? 'alert' : 'status'"
      >
        <UiIcon v-if="currentToast.tone === 'danger'" name="warning" :size="16" class="ui-toast__icon" />
        <span class="ui-toast__text selectable">{{ currentToast.message }}</span>
        <button v-if="currentToast.action" type="button" class="ui-toast__action" @click="runAction">
          {{ currentToast.action.label }}
        </button>
        <button
          type="button"
          class="ui-toast__close"
          :aria-label="messages.common.close"
          @click="dismissToast(currentToast.id)"
        >
          <UiIcon name="window-close" :size="14" />
        </button>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.ui-toast-host {
  position: fixed;
  z-index: 60;
  left: 50%;
  bottom: var(--space-4);
  transform: translateX(-50%);
  width: max-content;
  max-width: calc(100vw - 32px);
  pointer-events: none;
}
.ui-toast {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-height: 40px;
  padding: 6px 6px 6px var(--space-4);
  border-radius: var(--radius-card);
  background: var(--bg-sheet);
  box-shadow: var(--shadow-float);
  pointer-events: auto;
}
.ui-toast__icon {
  color: var(--danger-text);
}
.ui-toast__text {
  min-width: 0;
  overflow-wrap: anywhere;
}
.ui-toast__action {
  flex-shrink: 0;
  height: var(--control-height);
  padding: 0 var(--space-3);
  border-radius: var(--radius-control);
  background: var(--fill-press);
  white-space: nowrap;
  transition: background-color var(--duration-fast) var(--ease-out);
}
.ui-toast__action:hover {
  background: color-mix(in srgb, var(--text) 12%, transparent);
}
.ui-toast__close {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: var(--control-height);
  height: var(--control-height);
  border-radius: var(--radius-control);
  color: var(--muted);
  transition: background-color var(--duration-fast) var(--ease-out);
}
.ui-toast__close:hover {
  background: var(--fill-hover);
  color: var(--text);
}
.ui-toast-enter-active,
.ui-toast-leave-active {
  transition:
    opacity var(--duration-base) var(--ease-out),
    transform var(--duration-base) var(--ease-out);
}
.ui-toast-enter-from,
.ui-toast-leave-to {
  opacity: 0;
  transform: translateY(4px);
}
@media (prefers-reduced-motion: reduce) {
  .ui-toast-enter-from,
  .ui-toast-leave-to {
    transform: none;
  }
}
</style>

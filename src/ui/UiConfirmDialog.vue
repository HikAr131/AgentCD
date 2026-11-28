<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, useId, watch } from "vue";
import UiButton from "./UiButton.vue";

// Only for actions that cannot be undone. Opens with focus on Cancel; Enter is not bound to the
// destructive action; Esc cancels unless the action is already running.
const open = defineModel<boolean>("open", { required: true });
const props = withDefaults(
  defineProps<{
    title: string;
    message: string;
    confirmLabel: string;
    cancelLabel: string;
    busy?: boolean;
    busyLabel?: string;
  }>(),
  { busyLabel: undefined },
);
const emit = defineEmits<{ confirm: [] }>();

const id = useId();
const dialog = ref<HTMLDialogElement | null>(null);
const cancelButton = ref<InstanceType<typeof UiButton> | null>(null);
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
      (cancelButton.value?.$el as HTMLButtonElement | undefined)?.focus();
    } else if (!value && element.open) {
      element.close?.();
      element.removeAttribute("open");
      returnFocus?.focus({ preventScroll: true });
      returnFocus = null;
    }
  },
  { immediate: true },
);

function cancel() {
  if (!props.busy) open.value = false;
}

onBeforeUnmount(() => {
  if (dialog.value?.open) dialog.value.close?.();
});
</script>

<template>
  <dialog
    ref="dialog"
    class="ui-confirm"
    role="alertdialog"
    :aria-labelledby="`${id}-title`"
    :aria-describedby="`${id}-message`"
    @cancel.prevent="cancel"
  >
    <h2 :id="`${id}-title`" class="ui-confirm__title">{{ title }}</h2>
    <p :id="`${id}-message`" class="ui-confirm__message selectable">{{ message }}</p>
    <slot />
    <div class="ui-confirm__actions">
      <UiButton ref="cancelButton" :disabled="busy" @click="cancel">{{ cancelLabel }}</UiButton>
      <UiButton variant="danger" :busy="busy" :busy-label="busyLabel" @click="emit('confirm')">
        {{ confirmLabel }}
      </UiButton>
    </div>
  </dialog>
</template>

<style scoped>
.ui-confirm {
  width: min(380px, calc(100vw - 32px));
  margin: auto;
  padding: var(--space-5);
  border: 0;
  border-radius: var(--radius-card);
  background: var(--bg-sheet);
  box-shadow: var(--shadow-float);
  color: var(--text);
}
.ui-confirm[open] {
  animation: ui-confirm-in var(--duration-base) var(--ease-out);
}
.ui-confirm::backdrop {
  background: var(--scrim);
  animation: ui-confirm-fade var(--duration-base) var(--ease-out);
}
.ui-confirm__title {
  font-size: var(--text-headline);
  line-height: var(--leading-headline);
}
.ui-confirm__message {
  margin-top: var(--space-2);
  color: var(--muted);
  overflow-wrap: anywhere;
}
.ui-confirm__actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-2);
  margin-top: var(--space-5);
}
@keyframes ui-confirm-in {
  from {
    opacity: 0;
    transform: scale(0.98);
  }
}
@keyframes ui-confirm-fade {
  from {
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .ui-confirm[open] {
    animation-name: ui-confirm-fade;
  }
}
</style>

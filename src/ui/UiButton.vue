<script setup lang="ts">
import UiIcon from "./UiIcon.vue";
import type { IconName } from "./icons";

// Three roles (secondary, primary, danger) plus quiet text buttons. A busy button swaps to its
// in-progress label with a spinner; greying out alone is not feedback.
withDefaults(
  defineProps<{
    variant?: "secondary" | "primary" | "danger" | "plain" | "danger-plain";
    busy?: boolean;
    busyLabel?: string;
    disabled?: boolean;
    iconAfter?: IconName;
    type?: "button" | "submit";
  }>(),
  { variant: "secondary", busyLabel: undefined, iconAfter: undefined, type: "button" },
);
</script>

<template>
  <button
    :type="type"
    class="ui-button"
    :class="`ui-button--${variant}`"
    :disabled="disabled || busy"
    :aria-busy="busy ? 'true' : undefined"
  >
    <span v-if="busy" class="ui-button__spinner" aria-hidden="true" />
    <span class="ui-button__label"><template v-if="busy && busyLabel">{{ busyLabel }}</template><slot v-else /></span>
    <UiIcon v-if="iconAfter && !busy" :name="iconAfter" :size="12" class="ui-button__after" />
  </button>
</template>

<style scoped>
.ui-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  flex-shrink: 0;
  min-width: 0;
  height: var(--control-height);
  padding: 0 var(--space-3);
  border-radius: var(--radius-control);
  font-size: var(--text-body);
  line-height: var(--leading-body);
  white-space: nowrap;
  color: var(--text);
  background: var(--fill-press);
  transition:
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out),
    transform var(--duration-press) var(--ease-out);
}
.ui-button:hover:not(:disabled) {
  background: color-mix(in srgb, var(--text) 12%, transparent);
}
.ui-button:active:not(:disabled) {
  transform: scale(var(--press-scale));
}
.ui-button:disabled {
  opacity: 0.45;
}
.ui-button[aria-busy="true"] {
  opacity: 1;
  cursor: progress;
}
.ui-button--primary {
  color: var(--on-accent);
  background: var(--accent-fill);
}
.ui-button--primary:hover:not(:disabled) {
  background: var(--accent-fill-hover);
}
.ui-button--danger {
  color: var(--on-danger);
  background: var(--danger-fill);
}
.ui-button--danger:hover:not(:disabled) {
  background: var(--danger-fill-hover);
}
.ui-button--plain,
.ui-button--danger-plain {
  padding: 0 var(--space-2);
  background: transparent;
  color: var(--muted);
}
.ui-button--plain:hover:not(:disabled) {
  background: var(--fill-hover);
  color: var(--text);
}
.ui-button--danger-plain {
  color: var(--danger-text);
}
.ui-button--danger-plain:hover:not(:disabled) {
  background: var(--danger-tint);
  color: var(--danger-text);
}
.ui-button__label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ui-button__after {
  opacity: 0.8;
}
.ui-button__spinner {
  flex: none;
  width: 12px;
  height: 12px;
  border-radius: 50%;
  border: 1.5px solid color-mix(in srgb, currentColor 28%, transparent);
  border-top-color: currentColor;
  animation: ui-button-spin 0.75s linear infinite;
}
@keyframes ui-button-spin {
  to {
    transform: rotate(360deg);
  }
}
@media (prefers-reduced-motion: reduce) {
  .ui-button__spinner {
    animation-duration: 2.4s;
  }
}
</style>

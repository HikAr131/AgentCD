<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import type { SourceId } from "../../bridge/contract";
import { fitOrb, orbInteraction, showOrbMenu, showWindow } from "../../bridge/commands";
import { nativeHost, subscribe } from "../../bridge/host";
import { appState, connect, enabledSources, lowThreshold, now, settings } from "../../bridge/store";
import { messages } from "../../i18n";
import OrbGauge from "./OrbGauge.vue";

interface OrbState {
  source: SourceId | null;
  edge: "left" | "right" | "top" | "bottom" | null;
  collapsed: boolean;
}

const MARGIN = 5;
const DRAG_THRESHOLD = 3;
const capsule = ref<HTMLElement | null>(null);
const desktop = ref<OrbState>({ source: null, edge: null, collapsed: false });
const gauges = computed(() => enabledSources.value.filter((source) => {
  if (desktop.value.source !== null) return source.id === desktop.value.source;
  if (nativeHost && settings.value?.orbMode === "foreground") return false;
  return source.windows.length > 0;
}));
const placeholder = computed(() => (appState.value ? messages.value.orb.empty : messages.value.orb.loading));
let observer: ResizeObserver | null = null;
let unsubscribe: (() => void) | undefined;
let disposed = false;
let menuPending = false;
let lastSize = "";
let press: { id: number; x: number; y: number; dragging: boolean } | null = null;

function interact(action: Parameters<typeof orbInteraction>[0]) {
  return orbInteraction(action).catch(() => undefined);
}

function measure() {
  const element = capsule.value;
  if (!element || desktop.value.collapsed || !element.offsetWidth) return;
  const width = Math.ceil(element.offsetWidth + MARGIN * 2);
  const height = Math.ceil(element.offsetHeight + MARGIN * 2);
  const key = `${width}x${height}`;
  if (key === lastSize) return;
  lastSize = key;
  void fitOrb(width, height).catch(() => { lastSize = ""; });
}

function onPointerDown(event: PointerEvent) {
  if (press || (event.button !== 0 && event.button !== 2)) return;
  if (event.button === 2) {
    menuPending = true;
    void interact("press");
    return;
  }
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  press = { id: event.pointerId, x: event.screenX, y: event.screenY, dragging: false };
  void interact("press");
}

function onPointerMove(event: PointerEvent) {
  if (!press || press.id !== event.pointerId || press.dragging) return;
  if (Math.hypot(event.screenX - press.x, event.screenY - press.y) <= DRAG_THRESHOLD) return;
  press.dragging = true;
  void interact("drag");
}

async function onPointerUp(event: PointerEvent) {
  if (!press || event.pointerId !== press.id || event.button !== 0) return;
  const clicked = !press.dragging;
  press = null;
  if (clicked) await openPanel();
  await interact("release");
}

function cancelPress() {
  if (!press && !menuPending) return;
  menuPending = false;
  press = null;
  void interact("cancel");
}

function openPanel() {
  return showWindow("panel").catch(() => undefined);
}

function onContextMenu() {
  menuPending = false;
  press = null;
  void showOrbMenu().catch(() => undefined).finally(() => interact("cancel"));
}

function onFocus(event: FocusEvent) {
  if ((event.target as HTMLElement).matches(":focus-visible")) void interact("focus");
}

function onBlur() {
  cancelPress();
  void interact("blur");
}

onMounted(async () => {
  observer = new ResizeObserver(measure);
  if (capsule.value) observer.observe(capsule.value);
  window.addEventListener("blur", onBlur);
  const stop = await subscribe<OrbState>("agentcd://orb", (state) => {
    desktop.value = state;
    void nextTick(measure);
  });
  if (disposed) return stop();
  unsubscribe = stop;
  await connect();
  await nextTick();
  if (disposed) return;
  measure();
  void interact("ready");
});

onBeforeUnmount(() => {
  disposed = true;
  unsubscribe?.();
  observer?.disconnect();
  window.removeEventListener("blur", onBlur);
});
</script>

<template>
  <div class="orb" :class="{ 'is-folded': desktop.collapsed }" :data-edge="desktop.edge">
    <div
      ref="capsule"
      class="orb__capsule"
      role="button"
      tabindex="0"
      :aria-label="messages.orb.label"
      @pointerdown.prevent="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointercancel="cancelPress"
      @lostpointercapture="cancelPress"
      @focus="onFocus"
      @blur="onBlur"
      @keydown.esc.prevent="cancelPress"
      @contextmenu.prevent="onContextMenu"
      @keydown.enter.prevent="openPanel"
      @keydown.space.prevent="openPanel"
    >
      <i v-if="desktop.collapsed" aria-hidden="true" class="orb__handle"></i>
      <template v-else-if="gauges.length">
        <OrbGauge v-for="source in gauges" :key="source.id" :source="source" :now="now" :low-threshold="lowThreshold" />
      </template>
      <span v-else class="orb__placeholder">{{ placeholder }}</span>
    </div>
  </div>
</template>

<style scoped>
.orb {
  display: inline-block;
  padding: 5px;
  width: max-content;
}
.orb__capsule {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  padding: 12px 15px;
  border-radius: 20px;
  background: var(--orb-surface);
  box-shadow:
    inset 0 0 0 0.5px var(--orb-edge),
    var(--shadow-orb);
  cursor: grab;
  touch-action: none;
  transition: background-color var(--duration-fast) var(--ease-out);
}
.orb__capsule:active {
  cursor: grabbing;
}
.is-folded {
  padding: 0;
}
.is-folded .orb__capsule {
  width: 16px;
  height: 68px;
  padding: 0;
  cursor: pointer;
  box-shadow: inset 0 0 0 1px var(--orb-edge);
}
.orb__handle {
  width: 4px;
  height: 35px;
  background: var(--accent);
  border-radius: 4px;
}
.is-folded:is([data-edge="top"], [data-edge="bottom"]) .orb__capsule {
  width: 68px;
  height: 16px;
}
.is-folded:is([data-edge="top"], [data-edge="bottom"]) .orb__handle {
  width: 35px;
  height: 4px;
}
@media (prefers-reduced-motion: no-preference) {
  .orb__handle, .orb__capsule > :not(.orb__handle) {
    animation: reveal 140ms ease-out;
  }
}
@keyframes reveal {
  from { opacity: 0; }
}
.orb__capsule:hover {
  background: color-mix(in srgb, var(--orb-surface) 92%, var(--text));
}
.orb__capsule:focus-visible {
  outline-offset: 1px;
}
.orb__placeholder {
  padding: 4px 8px;
  color: var(--orb-muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
  white-space: nowrap;
}
</style>

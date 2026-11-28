<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { currentWindow } from "../../app/environment";
import { fitOrb, showOrbMenu, showWindow } from "../../bridge/commands";
import { appState, connect, enabledSources, lowThreshold, now } from "../../bridge/store";
import { messages } from "../../i18n";
import { hasQuota } from "../../logic/windows";
import OrbGauge from "./OrbGauge.vue";

// A small always-on-top capsule on the desktop: one ring per source with quota. Click opens the
// panel, a drag past 3 px moves the window, right-click asks the shell for its native menu.
const MARGIN = 8;
const DRAG_THRESHOLD = 3;

const capsule = ref<HTMLElement | null>(null);
const gauges = computed(() => enabledSources.value.filter(hasQuota));
const placeholder = computed(() => (appState.value ? messages.value.orb.empty : messages.value.orb.loading));
let observer: ResizeObserver | null = null;
let lastSize = "";
let press: { x: number; y: number } | null = null;
let dragging = false;

function measure() {
  const element = capsule.value;
  if (!element) return;
  const width = Math.ceil(element.offsetWidth + MARGIN * 2);
  const height = Math.ceil(element.offsetHeight + MARGIN * 2);
  const key = `${width}x${height}`;
  if (key === lastSize || width <= MARGIN * 2) return;
  lastSize = key;
  void fitOrb(width, height).catch(() => undefined);
}

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0) return;
  press = { x: event.screenX, y: event.screenY };
  dragging = false;
}

function onPointerMove(event: PointerEvent) {
  if (!press || dragging) return;
  if (Math.hypot(event.screenX - press.x, event.screenY - press.y) <= DRAG_THRESHOLD) return;
  dragging = true;
  press = null;
  void currentWindow.startDragging().catch(() => undefined);
}

function onPointerUp(event: PointerEvent) {
  const clicked = press !== null && !dragging && event.button === 0;
  press = null;
  dragging = false;
  if (clicked) openPanel();
}

function cancelPress() {
  press = null;
  dragging = false;
}

function openPanel() {
  void showWindow("panel").catch(() => undefined);
}

function onContextMenu() {
  press = null;
  void showOrbMenu().catch(() => undefined);
}

onMounted(async () => {
  observer = new ResizeObserver(measure);
  if (capsule.value) observer.observe(capsule.value);
  await connect();
});

onBeforeUnmount(() => observer?.disconnect());
</script>

<template>
  <div class="orb">
    <div
      ref="capsule"
      class="orb__capsule"
      role="button"
      tabindex="0"
      :aria-label="messages.orb.label"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointercancel="cancelPress"
      @contextmenu.prevent="onContextMenu"
      @keydown.enter.prevent="openPanel"
      @keydown.space.prevent="openPanel"
    >
      <template v-if="gauges.length">
        <OrbGauge v-for="source in gauges" :key="source.id" :source="source" :now="now" :low-threshold="lowThreshold" />
      </template>
      <span v-else class="orb__placeholder">{{ placeholder }}</span>
    </div>
  </div>
</template>

<style scoped>
.orb {
  display: inline-block;
  padding: 8px;
}
.orb__capsule {
  display: flex;
  align-items: flex-start;
  gap: 2px;
  padding: 10px 8px 8px;
  border-radius: 20px;
  background: var(--orb-surface);
  box-shadow:
    inset 0 0 0 0.5px var(--orb-edge),
    var(--shadow-orb);
  cursor: pointer;
  touch-action: none;
  transition: background-color var(--duration-fast) var(--ease-out);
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

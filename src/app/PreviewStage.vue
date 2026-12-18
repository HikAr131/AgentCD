<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, type Component } from "vue";
import { loadMock } from "../bridge/host";
import type { View } from "./environment";

// Browser-only review stage (never loaded inside Tauri): shows each view at its real window size,
// the panel at the height it reports, and the orb over light, busy and dark wallpapers.
const props = defineProps<{ view: View; component: Component }>();
const panelHeight = ref(480);
let stop: (() => void) | null = null;

onMounted(async () => {
  if (props.view !== "panel") return;
  stop = (await loadMock()).listen("mock://panel-fit", (height) => {
    if (typeof height === "number") panelHeight.value = height;
  });
});
onBeforeUnmount(() => stop?.());
</script>

<template>
  <div class="stage" :class="`stage--${view}`">
    <div v-if="view === 'panel'" class="window window--panel" :style="{ height: `${panelHeight}px` }">
      <component :is="component" />
    </div>
    <div v-else-if="view === 'settings'" class="window window--settings">
      <component :is="component" />
    </div>
    <div v-else class="wallpapers">
      <div v-for="paper in ['light', 'vivid', 'dark']" :key="paper" class="wallpaper" :class="`wallpaper--${paper}`">
        <component :is="component" />
      </div>
    </div>
  </div>
</template>

<style scoped>
/* Stage colours are review scaffolding only, not product UI. */
.stage {
  display: grid;
  place-items: safe center;
  height: 100%;
  padding: 32px 16px;
  overflow: auto;
  background: color-mix(in srgb, var(--bg-window) 82%, var(--text));
}
.window {
  overflow: hidden;
  border-radius: 10px;
  box-shadow: var(--shadow-float);
}
.window--panel {
  width: var(--panel-width);
}
.window--settings {
  width: clamp(960px, calc(100vw - 64px), 1200px);
  height: clamp(600px, calc(100vh - 64px), 800px);
}
.wallpapers {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 16px;
}
.wallpaper {
  display: grid;
  place-items: center;
  width: 320px;
  height: 180px;
  border-radius: 10px;
}
.wallpaper--light {
  background: linear-gradient(135deg, #f4efe6, #dfe8f3 60%, #ffffff);
}
.wallpaper--vivid {
  background: linear-gradient(120deg, #ff6a3d, #ffd23f 35%, #2ec4b6 65%, #7b2ff7);
}
.wallpaper--dark {
  background: linear-gradient(160deg, #0b1020, #1c2541 55%, #3a506b);
}
</style>

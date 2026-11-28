<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, type Component } from "vue";
import { loadMock } from "../../bridge/host";

// Browser-only review stage for ?view=update (never loaded inside Tauri): the window at its real
// width and at the height it reports through update_fit.
defineProps<{ component: Component }>();
const height = ref(240);
let stop: (() => void) | null = null;

onMounted(async () => {
  stop = (await loadMock()).listen("mock://update-fit", (value) => {
    if (typeof value === "number") height.value = value;
  });
});
onBeforeUnmount(() => stop?.());
</script>

<template>
  <div class="stage">
    <div class="window" :style="{ height: `${height}px` }">
      <component :is="component" />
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
  width: 420px;
  overflow: hidden;
  border-radius: 10px;
  box-shadow: var(--shadow-float);
}
</style>

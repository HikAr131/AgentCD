<script setup lang="ts">
import { computed } from "vue";
import { iconGrid, icons, iconStrokeWidth, type IconName } from "./icons";

const props = withDefaults(defineProps<{ name: IconName; size?: number; label?: string }>(), {
  size: 16,
  label: undefined,
});
const shape = computed(() => icons[props.name]);
</script>

<template>
  <svg
    class="ui-icon"
    :width="size"
    :height="size"
    :viewBox="`0 0 ${iconGrid} ${iconGrid}`"
    fill="none"
    stroke="currentColor"
    :stroke-width="iconStrokeWidth"
    stroke-linecap="round"
    stroke-linejoin="round"
    :role="label ? 'img' : undefined"
    :aria-label="label"
    :aria-hidden="label ? undefined : 'true'"
    focusable="false"
  >
    <component :is="tag" v-for="([tag, attributes], index) in shape.nodes" :key="index" v-bind="attributes" />
  </svg>
</template>

<style scoped>
.ui-icon {
  display: block;
  flex-shrink: 0;
}
</style>

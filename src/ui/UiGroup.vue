<script setup lang="ts">
// The page's only card level: a rounded group of rows on the window background, with an optional
// caption above and one low-frequency action below (Hikari SettingGroup).
defineProps<{ title?: string; label?: string }>();
</script>

<template>
  <section class="ui-group" :aria-label="title ? undefined : label">
    <h2 v-if="title" class="ui-group__title">{{ title }}</h2>
    <div class="ui-group__body">
      <slot />
    </div>
    <div v-if="$slots.foot" class="ui-group__foot">
      <slot name="foot" />
    </div>
  </section>
</template>

<style scoped>
.ui-group {
  display: grid;
  min-width: 0;
}
.ui-group__title {
  margin: 0 0 6px var(--space-3);
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.ui-group__body {
  border-radius: var(--radius-card);
  background: var(--bg-group);
  box-shadow: 0 0 0 0.5px var(--separator);
}
.ui-group__foot {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-2);
  margin-top: 6px;
}
</style>

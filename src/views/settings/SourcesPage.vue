<script setup lang="ts">
import { computed } from "vue";
import { attempt } from "../../app/actions";
import { SOURCE_IDS, type SourceId, type SourceOrigin, type SourceState } from "../../bridge/contract";
import { now, setSourceEnabled, settings, sources } from "../../bridge/store";
import { format, messages } from "../../i18n";
import { updatedAgo } from "../../logic/time";
import UiGroup from "../../ui/UiGroup.vue";
import UiRow from "../../ui/UiRow.vue";
import UiSwitch from "../../ui/UiSwitch.vue";

// 额度来源: which agents AgentCD reads, where each number comes from and how fresh it is.
const m = messages;

function readFrom(id: SourceId, state: SourceState | undefined): string {
  const copy = m.value.settings.sources.readFrom;
  const byOrigin: Partial<Record<SourceOrigin, string>> = {
    claudeDesktopCache: copy.claudeDesktopCache,
    claudeCodeCache: copy.claudeCodeCache,
    agyReport: copy.agyReport,
    agyServer: copy.agyServer,
  };
  return (state?.origin && byOrigin[state.origin]) || copy[id];
}

function liveStatus(state: SourceState | undefined): string | null {
  if (!state || !state.enabled) return null;
  const copy = m.value.settings.sources.state;
  switch (state.status) {
    case "ok":
      return updatedAgo(state.observedMs, now.value, m.value);
    case "loading":
      return copy.loading;
    case "notInstalled":
      return copy.notInstalled;
    case "noData":
      return copy.noData;
    case "error":
      return copy.error;
  }
}

const rows = computed(() =>
  SOURCE_IDS.map((id) => {
    const state = sources.value.find((item) => item.id === id);
    return {
      id,
      name: m.value.sources[id],
      detail: readFrom(id, state),
      status: liveStatus(state),
      error: state?.enabled === true && state.status === "error",
      enabled: settings.value?.sources[id] ?? state?.enabled ?? true,
    };
  }),
);

function toggle(id: SourceId, value: boolean) {
  void attempt(m.value.failure.settings, () => setSourceEnabled(id, value));
}
</script>

<template>
  <div class="page">
    <UiGroup :label="m.settings.nav.sources">
      <UiRow v-for="row in rows" :key="row.id" :title="row.name">
        <template #subtitle>
          {{ row.detail
          }}<template v-if="row.status"
            >{{ m.common.listJoiner }}<span class="num" :class="{ 'is-error': row.error }">{{ row.status }}</span></template
          >
        </template>
        <UiSwitch
          :model-value="row.enabled"
          :label="format(m.settings.sources.switchLabel, { name: row.name })"
          :disabled="!settings"
          @update:model-value="toggle(row.id, $event)"
        />
      </UiRow>
    </UiGroup>
    <p class="page__note">{{ m.settings.sources.privacy }}</p>
  </div>
</template>

<style scoped>
.page {
  display: grid;
  gap: var(--space-3);
}
.page__note {
  padding: 0 var(--space-3);
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.is-error {
  color: var(--danger-text);
}
</style>

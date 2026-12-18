<script setup lang="ts">
import { computed, ref } from "vue";
import { attempt } from "../../app/actions";
import { isMac } from "../../app/environment";
import {
  LOW_THRESHOLDS,
  type Appearance,
  type LanguagePreference,
  type LowThreshold,
  type ResetStyle,
  type Settings,
  type SettingsPatch,
} from "../../bridge/contract";
import { settings, updateSettings } from "../../bridge/store";
import { clearHistory } from "../../bridge/commands";
import { SOURCE_IDS, type HistoryDays } from "../../bridge/contract";
import type { ClearTarget } from "../../bridge/analytics";
import { showToast } from "../../ui/toast";
import UiButton from "../../ui/UiButton.vue";
import UiConfirmDialog from "../../ui/UiConfirmDialog.vue";
import { copy as c } from "../../i18n/analysis";
import { format, messages, percentText } from "../../i18n";
import { resetLong } from "../../logic/time";
import UiGroup from "../../ui/UiGroup.vue";
import UiRow from "../../ui/UiRow.vue";
import UiSegmented from "../../ui/UiSegmented.vue";
import UiSelect from "../../ui/UiSelect.vue";
import UiSwitch from "../../ui/UiSwitch.vue";

// 通用: how AgentCD looks and starts, and when it speaks up. Every control applies at once.
const m = messages;
const ready = computed(() => settings.value !== null);

function bind<K extends keyof Omit<Settings, "schemaVersion" | "sources">>(key: K, fallback: Settings[K]) {
  return computed<Settings[K]>({
    get: () => settings.value?.[key] ?? fallback,
    set: (value) => {
      void attempt(m.value.failure.settings, () => updateSettings({ [key]: value } as SettingsPatch));
    },
  });
}

const appearance = bind("appearance", "system");
const language = bind("language", "system");
const launchAtLogin = bind("launchAtLogin", false);
const orbVisible = bind("orbVisible", false);
const taskbarVisible = bind("taskbarVisible", false);
const edge = bind("edgeAutoHide", false);
const mode = bind("orbMode", "always");
const recording = bind("historyEnabled", false);
const target = ref<ClearTarget>("all");
const retention = ref<HistoryDays | null>(null);
const open = ref(false),
  saving = ref(false);
const scope = computed(() => [
  { value: "all" as const, label: c.value.all },
  ...SOURCE_IDS.map((value) => ({ value, label: m.value.sources[value] })),
]);
const range = computed(() =>
  ([7, 14, 30] as const).map((value) => ({ value, label: value + " " + c.value.day })),
);
const confirmMessage = computed(() =>
  retention.value
    ? format(c.value.shortenMessage, { days: retention.value })
    : format(c.value.clearMessage, {
        source: scope.value.find((o) => o.value === target.value)?.label ?? "",
      }),
);
function setDays(days: HistoryDays) {
  if (!settings.value) return;
  if (days < settings.value.historyDays) {
    retention.value = days;
    open.value = true;
  } else void attempt(m.value.failure.settings, () => updateSettings({ historyDays: days }));
}
async function confirm() {
  if (saving.value) return;
  saving.value = true;
  const days = retention.value;
  try {
    if (days) await updateSettings({ historyDays: days });
    else {
      await clearHistory(target.value);
      showToast(c.value.cleared);
    }
    open.value = false;
  } catch {
    showToast(c.value.readFailed, { tone: "danger" });
  } finally {
    saving.value = false;
  }
}
const lowThreshold = bind("lowThreshold", 20);

const appearanceOptions = computed(() =>
  (["system", "light", "dark"] as Appearance[]).map((value) => ({
    value,
    label: m.value.settings.general.appearanceOptions[value],
  })),
);
const languageOptions = computed(() =>
  (["system", "zh-CN", "en"] as LanguagePreference[]).map((value) => ({
    value,
    label: m.value.settings.general.languageOptions[value],
  })),
);
const resetStyleValue = bind("resetStyle", "weekday");
const resetStyleOptions = computed(() =>
  (["weekday", "date"] as ResetStyle[]).map((value) => ({
    value,
    label: m.value.settings.general.resetStyleOptions[value],
  })),
);
// The row's note shows how a reset three days away, at 09:00, reads in the chosen style.
const resetStyleExample = computed(() => {
  const at = new Date();
  at.setDate(at.getDate() + 3);
  at.setHours(9, 0, 0, 0);
  return resetLong(at.getTime(), Date.now(), m.value, resetStyleValue.value) ?? "";
});
const thresholdOptions = computed(() =>
  LOW_THRESHOLDS.map((value: LowThreshold) => ({ value, label: percentText(value, m.value) })),
);
</script>

<template>
  <div class="page">
    <UiGroup :label="m.settings.nav.general">
      <UiRow :title="m.settings.general.appearance">
        <UiSegmented
          v-model="appearance"
          :options="appearanceOptions"
          :label="m.settings.general.appearance"
          :disabled="!ready"
        />
      </UiRow>
      <UiRow :title="m.settings.general.language">
        <UiSelect
          v-model="language"
          :options="languageOptions"
          :label="m.settings.general.language"
          :disabled="!ready"
        />
      </UiRow>
      <UiRow :title="m.settings.general.resetStyle" :subtitle="resetStyleExample">
        <UiSegmented
          v-model="resetStyleValue"
          :options="resetStyleOptions"
          :label="m.settings.general.resetStyle"
          :disabled="!ready"
        />
      </UiRow>
      <UiRow :title="m.settings.general.launchAtLogin">
        <UiSwitch v-model="launchAtLogin" :label="m.settings.general.launchAtLogin" :disabled="!ready" />
      </UiRow>
    </UiGroup>
    <UiGroup :title="c.desk">
      <UiRow :title="m.settings.general.showOrb">
        <UiSwitch v-model="orbVisible" :label="m.settings.general.showOrb" :disabled="!ready" />
      </UiRow>
      <!-- macOS has no taskbar; its menu bar item already shows the tightest quota. -->
      <UiRow v-if="!isMac" :title="m.settings.general.showTaskbar">
        <UiSwitch v-model="taskbarVisible" :label="m.settings.general.showTaskbar" :disabled="!ready" />
      </UiRow>
      <UiRow v-if="orbVisible" :title="c.foreground" :subtitle="c.foregroundTip">
        <UiSwitch
          :model-value="mode === 'foreground'"
          :label="c.foreground"
          :disabled="!ready"
          @update:model-value="mode = $event ? 'foreground' : 'always'"
        />
      </UiRow>
      <UiRow v-if="orbVisible" :title="c.edge" :subtitle="c.edgeTip">
        <UiSwitch v-model="edge" :label="c.edge" :disabled="!ready" />
      </UiRow>
      <UiRow :title="c.visual" :subtitle="c.threshold">
        <UiSelect v-model="lowThreshold" :options="thresholdOptions" :label="c.visual" :disabled="!ready" />
      </UiRow>
    </UiGroup>
    <UiGroup :title="c.manageHistory">
      <UiRow :title="c.recording" :subtitle="c.storageNote">
        <UiSwitch v-model="recording" :disabled="!ready" :label="c.recording" />
      </UiRow>
      <UiRow :title="c.retain">
        <UiSegmented
          :model-value="settings?.historyDays ?? 30"
          :options="range"
          :label="c.retain"
          :disabled="!ready || saving"
          @update:model-value="setDays"
        />
      </UiRow>
      <UiRow :title="c.clear">
        <UiSelect v-model="target" :label="c.source" :options="scope" />
        <UiButton
          variant="danger-plain"
          :disabled="!ready || saving"
          @click="
            retention = null;
            open = true;
          "
          >{{ c.clearOne }}</UiButton
        >
      </UiRow>
    </UiGroup>
    <UiConfirmDialog
      v-model:open="open"
      :title="retention ? c.shortenTitle : c.clearTitle"
      :busy="saving"
      :message="confirmMessage"
      :confirm-label="retention ? c.confirm : c.clearAction"
      :cancel-label="c.cancel"
      @confirm="confirm"
    />
  </div>
</template>

<style scoped>
.page {
  display: grid;
  gap: var(--space-5);
}
</style>

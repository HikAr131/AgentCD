<script setup lang="ts">
import { computed } from "vue";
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
import { messages, percentText } from "../../i18n";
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
const notifyReset = bind("notifyReset", false);
const notifyLow = bind("notifyLow", false);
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
        <UiSegmented v-model="appearance" :options="appearanceOptions" :label="m.settings.general.appearance" :disabled="!ready" />
      </UiRow>
      <UiRow :title="m.settings.general.language">
        <UiSelect v-model="language" :options="languageOptions" :label="m.settings.general.language" :disabled="!ready" />
      </UiRow>
      <UiRow :title="m.settings.general.resetStyle" :subtitle="resetStyleExample">
        <UiSegmented v-model="resetStyleValue" :options="resetStyleOptions" :label="m.settings.general.resetStyle" :disabled="!ready" />
      </UiRow>
      <UiRow :title="m.settings.general.launchAtLogin">
        <UiSwitch v-model="launchAtLogin" :label="m.settings.general.launchAtLogin" :disabled="!ready" />
      </UiRow>
      <UiRow :title="m.settings.general.showOrb">
        <UiSwitch v-model="orbVisible" :label="m.settings.general.showOrb" :disabled="!ready" />
      </UiRow>
      <!-- macOS has no taskbar; its menu bar item already shows the tightest quota. -->
      <UiRow v-if="!isMac" :title="m.settings.general.showTaskbar">
        <UiSwitch v-model="taskbarVisible" :label="m.settings.general.showTaskbar" :disabled="!ready" />
      </UiRow>
    </UiGroup>

    <UiGroup :title="m.settings.general.notifications">
      <UiRow :title="m.settings.general.notifyReset" :subtitle="m.settings.general.notifyResetNote">
        <UiSwitch v-model="notifyReset" :label="m.settings.general.notifyReset" :disabled="!ready" />
      </UiRow>
      <UiRow :title="m.settings.general.notifyLow">
        <UiSwitch v-model="notifyLow" :label="m.settings.general.notifyLow" :disabled="!ready" />
      </UiRow>
      <UiRow :title="m.settings.general.lowThreshold" :disabled="!notifyLow">
        <UiSelect
          v-model="lowThreshold"
          :options="thresholdOptions"
          :label="m.settings.general.lowThreshold"
          :disabled="!ready || !notifyLow"
        />
      </UiRow>
    </UiGroup>
  </div>
</template>

<style scoped>
.page {
  display: grid;
  gap: var(--space-5);
}
</style>

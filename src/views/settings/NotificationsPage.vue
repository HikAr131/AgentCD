<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { attempt } from "../../app/actions";
import type { AlertLead, AlertPause, AlertRule, AlertScope, SettingsPatch } from "../../bridge/contract";
import { now, settings, updateSettings } from "../../bridge/store";
import { format, locale, messages as m } from "../../i18n";
import { showToast } from "../../ui/toast";
import UiButton from "../../ui/UiButton.vue";
import UiGroup from "../../ui/UiGroup.vue";
import UiIcon from "../../ui/UiIcon.vue";
import UiRow from "../../ui/UiRow.vue";
import UiSelect from "../../ui/UiSelect.vue";
import UiSwitch from "../../ui/UiSwitch.vue";
import {
  changeRule, defaultRule, effective, examples, isPaused, sameScope, stillEligible,
} from "./notificationRules";
import { periodLabel, useNotificationScope } from "./notificationScope";

const { t, scope, source, sourceMenu, modelMenu, showModels, period, periodMenu, note, failed,
  reload, selectSource, selectModel, selectPeriod } = useNotificationScope();
const fields = ["low", "before", "reset"] as const;
const leads: AlertLead[] = [30, 15, 5];
const duration = ref("15");
const minutes = ref<number | string>(30);
const minutesInput = ref<HTMLInputElement>();
const level = ref<number | string>("");
const levelInput = ref<HTMLInputElement[]>([]);
const adding = ref(false);
const savedLevels = new Map<string, number[]>();
const scopeId = computed(() => JSON.stringify(scope.value));
const quiet = computed(() => !!settings.value && isPaused(settings.value.pause, now.value));
const quietNote = computed(() => {
  const pause = settings.value?.pause;
  if (!quiet.value) return t.value.quiet;
  if (pause?.mode !== "until") return t.value.paused;
  const time = new Date(pause.untilMs).toLocaleString(locale.value, {
    month: "short", day: "numeric", hour: "2-digit", minute: "2-digit",
  });
  return format(t.value.pausedUntil, { time });
});
const durations = computed(() => [
  { value: "15", label: format(t.value.mins, { n: 15 }) },
  { value: "60", label: t.value.hour },
  { value: "custom", label: t.value.custom },
  { value: "manual", label: t.value.manual },
]);
const alerts = computed(() => settings.value?.alerts ?? { defaults: defaultRule(), overrides: [] });
const current = computed(() => effective(alerts.value, scope.value));
const rule = computed(() => current.value.rule);
const changed = computed(() => scope.value
  ? fields.some(owned)
  : fields.some((field) => JSON.stringify(rule.value[field]) !== JSON.stringify(defaultRule()[field])));
const fieldNote = computed(() => ({ low: t.value.lowNote, before: t.value.beforeNote, reset: t.value.resetNote }));

watch(scope, () => { adding.value = false; });
watch(duration, async () => {
  await nextTick();
  if (duration.value === "custom") minutesInput.value?.focus();
});

function owned(field: keyof AlertRule) {
  const owner = current.value.owners[field];
  return !!scope.value && !!owner && sameScope(owner, scope.value);
}

function ownerLabel(owner: AlertScope | null) {
  if (!owner) return t.value.global;
  if (owner.modelKey !== undefined) return owner.modelKey || t.value.total;
  return m.value.sources[owner.source];
}

function save(patch: SettingsPatch) {
  void attempt(m.value.failure.settings, () => updateSettings(patch));
}

function pause() {
  const value = duration.value === "custom" ? Number(minutes.value) : Number(duration.value);
  if (duration.value !== "manual" && (!Number.isInteger(value) || value < 1 || value > 999999)) {
    minutesInput.value?.focus();
    showToast(t.value.invalidTime, { tone: "danger" });
    return;
  }
  const pause: AlertPause = duration.value === "manual" ? { mode: "manual" } :
    { mode: "until", untilMs: Date.now() + value * 60_000 };
  save({ pause });
}

function setRule(field?: keyof AlertRule, value?: AlertRule[keyof AlertRule]) {
  adding.value = false;
  save({ alerts: changeRule(alerts.value, scope.value, field, value) });
}

function toggleInheritance(field: keyof AlertRule) {
  if (field === "low") savedLevels.delete(scopeId.value);
  setRule(field, owned(field) ? undefined : rule.value[field]);
}

function restore() {
  savedLevels.delete(scopeId.value);
  setRule();
}

function toggleLow() {
  const low = rule.value.low;
  if (low.length) savedLevels.set(scopeId.value, low);
  setRule("low", low.length ? [] : savedLevels.get(scopeId.value) ?? defaultRule().low);
}

function toggleBefore(n: AlertLead) {
  const before = rule.value.before;
  setRule("before", before.includes(n) ? before.filter((x) => x !== n) : [...before, n].sort((a, b) => b - a));
}

const addButton = ref<InstanceType<typeof UiButton>[]>([]);
async function edit(open: boolean) {
  adding.value = open;
  level.value = "";
  await nextTick();
  if (open) levelInput.value[0]?.focus();
  else addButton.value[0]?.$el.focus();
}

function addLevel() {
  const n = Number(level.value);
  const duplicate = rule.value.low.includes(n);
  if (!Number.isInteger(n) || n < 1 || n > 99 || duplicate) {
    levelInput.value[0]?.focus();
    showToast(duplicate ? t.value.duplicate : t.value.invalid, { tone: "danger" });
    return;
  }
  setRule("low", [...rule.value.low, n].sort((a, b) => b - a));
  void edit(false);
}

function removeLevel(n: number) {
  if (rule.value.low.length === 1) savedLevels.set(scopeId.value, rule.value.low);
  setRule("low", rule.value.low.filter((item) => item !== n));
  void edit(false);
}

type Examples = ReturnType<typeof examples>;
const preview = shallowRef<null | "pending" | "muted" | Examples>(null);
const expanded = ref(false);
let timer: ReturnType<typeof setTimeout>;
let pending: Examples = [];
onBeforeUnmount(() => clearTimeout(timer));

watch([settings, quiet], () => {
  if (preview.value !== "pending") {
    preview.value = null;
    return;
  }
  const prefs = settings.value;
  if (quiet.value || !prefs) {
    clearTimeout(timer);
    preview.value = "muted";
    pending = [];
  } else pending = pending.filter((e) => stillEligible(e, prefs));
});

function testAlerts() {
  expanded.value = false;
  if (!settings.value || quiet.value) { preview.value = "muted"; return; }
  pending = examples(settings.value);
  if (!pending.length) { preview.value = []; return; }
  preview.value = "pending";
  timer = setTimeout(() => {
    const prefs = settings.value;
    preview.value = !prefs || isPaused(prefs.pause, Date.now())
      ? "muted" : pending.filter((e) => stillEligible(e, prefs));
    pending = [];
  }, 3000);
}

const result = computed(() => {
  if (!Array.isArray(preview.value)) return t.value.skipped;
  if (!preview.value.length) return t.value.none;
  return preview.value.slice(0, expanded.value ? undefined : 3).map(({ scope, field, left, at }) => {
    const name = [m.value.sources[scope.source], scope.modelKey, scope.period && periodLabel(scope.period)]
      .filter(Boolean).join(" · ");
    const message = field === "reset" ? t.value.sampleReset
      : format(field === "low" ? t.value.sampleLow : t.value.sampleBefore, { left: left ?? 0, at });
    return `${name} — ${message}`;
  }).join("\n");
});
</script>

<template>
  <div v-if="settings" class="notifications">
    <UiGroup :label="t.dnd">
      <UiRow :title="t.dnd" :subtitle="quietNote">
        <UiButton v-if="quiet" variant="primary" @click="save({ pause: { mode: 'off' } })">{{ t.resume }}</UiButton>
        <template v-else>
          <UiSelect v-model="duration" :options="durations" :label="t.duration" />
          <label v-if="duration === 'custom'" class="number">
            <input ref="minutesInput" v-model="minutes" type="number" min="1" max="999999"
              :aria-label="t.duration" @keydown.enter.stop.prevent="pause" />
            {{ t.minutes }}
          </label>
          <UiButton @click="pause">{{ t.pause }}</UiButton>
        </template>
      </UiRow>
    </UiGroup>
    <UiGroup :title="t.rules">
      <UiRow :title="t.scope" :subtitle="note">
        <UiButton v-if="failed" variant="plain" @click="reload">{{ t.retry }}</UiButton>
        <UiSelect :model-value="source ?? 'all'" :options="sourceMenu" :label="t.source"
          @update:model-value="selectSource" />
        <UiSelect v-if="showModels" :model-value="scope?.modelKey ?? 'all'" :options="modelMenu"
          :label="t.model" @update:model-value="selectModel" />
        <UiSelect v-if="periodMenu.length > 1" :model-value="period" :options="periodMenu"
          :label="t.period" @update:model-value="selectPeriod" />
      </UiRow>
      <UiRow v-for="field in fields" :key="field" :title="t[field]">
        <template #subtitle>
          <span v-if="scope" class="origin">
            {{ owned(field) ? t.own : format(t.from, { owner: ownerLabel(current.owners[field]) }) }}
            <UiButton variant="plain" :aria-label="(owned(field) ? t.inherit : t.customize) + ' · ' + t[field]"
              @click="toggleInheritance(field)">
              {{ owned(field) ? t.inherit : t.customize }}
            </UiButton>
          </span>
          <template v-else>{{ fieldNote[field] }}</template>
        </template>
        <template v-if="field === 'low'">
          <div class="levels">
            <UiButton v-for="n in rule.low" :key="n" icon-after="window-close"
              :aria-label="format(t.remove, { n })" @click="removeLevel(n)">{{ n }}%</UiButton>
            <span v-if="adding" class="editor">
              <label class="number">
                <input ref="levelInput" v-model="level" type="number" min="1" max="99"
                  :aria-label="t.level" @keydown.enter.stop.prevent="addLevel"
                  @keydown.esc.stop.prevent="edit(false)" /> %
              </label>
              <UiButton variant="primary" @click="addLevel">{{ t.add }}</UiButton>
              <UiButton variant="plain" @click="edit(false)">{{ m.common.cancel }}</UiButton>
            </span>
            <UiButton v-else ref="addButton" @click="edit(true)">
              <span class="add"><UiIcon name="add" :size="14" />{{ t.add }}</span>
            </UiButton>
          </div>
          <UiSwitch :model-value="!!rule.low.length" :label="t.low" @update:model-value="toggleLow" />
        </template>
        <template v-else-if="field === 'before'">
          <UiButton v-for="n in leads" :key="n" :aria-pressed="rule.before.includes(n)"
            @click="toggleBefore(n)">{{ format(t.mins, { n }) }}</UiButton>
        </template>
        <UiSwitch v-else :model-value="rule.reset" :label="t.reset" @update:model-value="setRule('reset', $event)" />
      </UiRow>
      <template v-if="changed" #foot>
        <UiButton variant="plain" @click="restore">{{ scope ? t.inheritAll : t.restore }}</UiButton>
      </template>
    </UiGroup>
    <UiGroup :title="t.preview">
      <UiRow :title="t.combine" :subtitle="t.testNote">
        <UiButton :busy="preview === 'pending'" :busy-label="t.pending" @click="testAlerts">{{ t.test }}</UiButton>
      </UiRow>
      <UiRow v-if="preview && preview !== 'pending'" role="status" :title="t.result" class="preview" :subtitle="result">
        <UiButton v-if="Array.isArray(preview) && preview.length > 3" variant="plain"
          :aria-expanded="expanded" @click="expanded = !expanded">
          {{ expanded ? t.less : format(t.more, { n: preview.length - 3 }) }}
        </UiButton>
        <UiButton variant="plain" @click="preview = null">{{ m.common.close }}</UiButton>
      </UiRow>
    </UiGroup>
  </div>
</template>

<style scoped>
.notifications {
  display: grid;
  gap: var(--space-5);
  font-variant-numeric: tabular-nums;
}
.notifications :deep(.ui-row__control),
.levels {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  align-items: center;
  max-width: 69%;
  gap: var(--space-2);
  min-width: 0;
}
.notifications :deep(.ui-row__control:has(.levels)) { flex-wrap: nowrap; }
.levels { max-width: none; }
.editor { display: inline-flex; gap: var(--space-2); }
.levels :deep(.ui-button) { padding-inline: var(--space-2); }
.origin, .add, .number {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
}
.origin { flex-wrap: wrap; }
.origin :deep(.ui-button) {
  padding-inline: var(--space-1);
  height: auto;
  font: inherit;
  color: var(--accent-text);
}
.number input {
  height: var(--control-height);
  width: 96px;
  padding-inline: var(--space-2);
  border: 1px solid var(--stroke);
  border-radius: var(--radius-control);
  background: var(--fill);
  color: var(--text);
  font: inherit;
  font-variant-numeric: tabular-nums;
}
.levels input { width: 64px; }
.notifications :deep(.ui-button[aria-pressed="true"]) {
  background: var(--accent-tint);
  color: var(--accent-text);
}
.preview :deep(.ui-row__subtitle) { white-space: pre-line; }
</style>

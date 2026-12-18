<script setup lang="ts">
import "./analytics.css";
import { computed, ref, toRef } from "vue";
import type { SettingsPage } from "../../bridge/contract";
import {
  enabledSources,
  lowThreshold,
  now,
  resetStyle,
  settings,
  connectionFailure,
} from "../../bridge/store";
import { copy as c } from "../../i18n/analysis";
import { format, messages as m } from "../../i18n";
import { statusLine } from "../../logic/sources";
import { isFresh, toneFor, windowLabel } from "../../logic/windows";
import { updatedAgo, windowResetLong } from "../../logic/time";
import { useDashboard, numberText, spanText, when, seriesLabel } from "./dashboard";
import UiButton from "../../ui/UiButton.vue";
import UiGroup from "../../ui/UiGroup.vue";
import UiRow from "../../ui/UiRow.vue";
import UiIcon from "../../ui/UiIcon.vue";
import UiSelect from "../../ui/UiSelect.vue";
import UiSegmented from "../../ui/UiSegmented.vue";
import DailyHistory from "./DailyHistory.vue";
import QuotaPlot from "./QuotaPlot.vue";
import { requestedSource } from "./selection";

const props = defineProps<{ page: SettingsPage }>();
const emit = defineEmits<{ go: [page: SettingsPage] }>();
const {
  selected,
  selectedId,
  records,
  sourceOptions,
  periodOptions,
  choice,
  chooseSource,
  current,
  insight,
  forecast,
  forecastTitle,
  forecastNote,
  history,
  days,
  date,
  failed,
  storageMessage,
  busy,
  fetching,
  invalidate,
} = useDashboard(toRef(props, "page"));
if (requestedSource.value) {
  chooseSource(requestedSource.value);
  requestedSource.value = null;
}
const rows = computed(() =>
  enabledSources.value.map((source) => ({
    source,
    items: records.value.filter((item) => item.source.id === source.id),
    status: statusLine(source.error ? { ...source, status: "error" } : source, m.value),
  })),
);
const dayOptions = computed(() =>
  ([7, 14, 30] as const).map((value) => ({ value, label: value + " " + c.value.day })),
);
const allowance = computed(() => (insight.value?.perDay ? c.value.daily : c.value.budget));
const selectedHour = ref<number | null>(null);
const peak = computed(
  () =>
    (history.value?.habits.hours ?? [])
      .filter((h) => h.ratePerHour != null)
      .sort((a, b) => b.ratePerHour! - a.ratePerHour!)[0],
);
const hour = computed(
  () => history.value?.habits.hours.find((h) => h.hour === selectedHour.value) ?? peak.value,
);
function hourText(h: import("../../bridge/analytics").HabitHour) {
  if (h.ratePerHour != null) return numberText(h.ratePerHour) + " " + c.value.points;
  return h.reason === "insufficientDays" ? c.value.shortDays : c.value.shortHour;
}
const showHistory = computed(() => history.value?.days.some((d) => d.samples > 0));
const expired = computed(() => current.value && !isFresh(current.value.source, now.value));
const noRecord = computed(() =>
  failed.value
    ? storageMessage.value
    : busy.value || fetching.value
      ? m.value.status.loading
      : settings.value?.historyEnabled
        ? c.value.collecting
        : c.value.noHistory,
);
const showGraph = computed(
  () => insight.value?.evenPercent != null && !!insight.value?.key?.minutes && !expired.value,
);
const resetCaption = computed(() =>
  insight.value?.resetsAtMs
    ? windowResetLong(
        { resetsAtMs: insight.value.resetsAtMs, resetEstimated: current.value?.window.resetEstimated },
        now.value,
        m.value,
        resetStyle.value,
      )
    : m.value.panel.noReset,
);
</script>
<template>
  <div class="analytics">
    <section v-if="failed || connectionFailure" class="storage" role="alert">
      <span>{{ failed ? storageMessage : m.failure.connection }}</span>
      <UiButton v-if="!connectionFailure" @click="invalidate">{{ c.refresh }}</UiButton>
    </section>
    <template v-if="page === 'overview'">
      <section v-if="current" class="surface hero">
        <div class="hero-body">
          <div class="dial">
            <svg viewBox="0 0 160 160" aria-hidden="true">
              <path
                v-for="i in 80"
                :key="i"
                :transform="'rotate(' + (i - 0.5) * 4.5 + ' 80 80)'"
                :d="i % 5 === 1 ? 'M80 7V22' : 'M80 7V19'"
                :stroke="
                  i <= Math.round((current.remaining ?? 0) * 0.8) ? 'var(--accent)' : 'var(--ring-track)'
                "
                stroke-width="3.6"
                stroke-linecap="round"
              />
            </svg>
            <div class="num">
              <span>{{ current.percent ?? "—" }}<small v-if="current.percent != null">%</small></span
              >{{ c.remaining }}
            </div>
          </div>
          <div class="hero-intro">
            <span class="muted"
              >{{ m.sources[current.source.id] }} · {{ windowLabel(current.window, m) }}</span
            >
            <h2>{{ forecastTitle }}</h2>
            <p v-if="insight?.evenPercent != null" class="muted compare">
              {{ c.used }} {{ numberText(current.window.usedPercent) }}% · {{ c.normal }}
              {{ numberText(insight.evenPercent) }}%
            </p>
            <p :class="forecast?.status === 'beforeReset' ? 'warning' : 'muted'">{{ forecastNote }}</p>
          </div>
          <QuotaPlot
            v-if="showGraph"
            :insight="insight"
            :history="history"
            :estimated="current?.window.resetEstimated"
          />
          <div v-else class="muted observed">
            {{ updatedAgo(current.source.observedMs, now, m) }}
            <div v-if="current.remaining != null">
              {{ c.used }} {{ numberText(current.window.usedPercent) }}%
            </div>
          </div>
        </div>
        <div class="summary">
          <span :title="c.paceTip"
            >{{ c.pace }} <b>{{ insight?.ratio == null ? "—" : insight.ratio.toFixed(2) + "×" }}</b></span
          >
          <span v-if="forecast?.ratePerHour != null"
            >{{ c.hourly }} <b>{{ numberText(forecast.ratePerHour) }} {{ c.points }}</b></span
          >
          <span v-if="insight?.allowance != null"
            >{{ allowance }} <b>{{ numberText(insight.allowance) }} {{ c.points }}</b></span
          >
          <UiButton
            v-if="insight?.key"
            variant="plain"
            icon-after="arrow-right"
            @click="emit('go', 'history')"
            >{{ c.trend }}</UiButton
          >
        </div>
      </section>
      <div class="section-title">
        <h2>{{ c.total }}</h2>
        <UiButton variant="plain" icon-after="chevron-right" @click="emit('go', 'sources')">{{
          c.manage
        }}</UiButton>
      </div>
      <div v-if="rows.length" class="surface providers">
        <div v-for="{ source, items, status } in rows" :key="source.id" class="provider">
          <div class="brand">
            <strong>{{ m.sources[source.id] }}</strong><small>{{ source.plan }}</small>
          </div>
          <div>
            <p v-if="status || !items.length" class="unavailable">{{ status?.text ?? c.missing }}</p>
            <template v-else>
              <button
                v-for="item in items"
                :key="item.id"
                class="metric"
                :aria-pressed="item.id === selectedId"
                :data-tone="item.remaining != null ? toneFor(item.remaining, lowThreshold) : 'unknown'"
                @click="choice = item.id"
              >
                <span>{{ windowLabel(item.window, m) }}</span>
                <span class="track"
                  ><i v-if="item.percent != null" :style="{ width: item.percent + '%' }"
                /></span>
                <b class="num">{{ item.percent == null ? "—" : item.percent + "%" }}</b>
                <small>{{
                  !isFresh(source, now)
                    ? c.old
                    : item.remaining == null
                      ? m.panel.waiting
                      : (windowResetLong(item.window, now, m, resetStyle) ?? m.panel.noReset)
                }}</small>
                <UiIcon name="chevron-right" :size="14" />
              </button>
            </template>
          </div>
        </div>
      </div>
      <p v-else class="empty">{{ settings ? c.disabledAll : m.status.loading }}</p>
      <div v-if="current" class="bottom-note">
        <UiIcon name="history" :size="14" />{{ c.data }} · {{ m.sources[current.source.id]
        }}<span v-if="current.source.observedMs"> · {{ when(current.source.observedMs) }}</span>
      </div>
    </template>
    <template v-else>
      <div class="filters">
        <template v-if="selected">
          <UiSelect
            :model-value="selected.source"
            :label="c.source"
            :options="sourceOptions"
            @update:model-value="chooseSource"
          />
          <UiSelect
            :model-value="selectedId"
            :label="c.period"
            :options="periodOptions"
            @update:model-value="choice = $event"
          />
        </template>
        <UiSegmented v-if="page === 'history'" v-model="days" :options="dayOptions" :label="c.period" />
      </div>
      <p v-if="!settings?.historyEnabled && showHistory" class="bottom-note">{{ c.off }}</p>
      <div v-if="!showHistory" class="empty surface">
        <p>{{ noRecord }}</p>
        <UiButton v-if="!busy && !fetching" variant="plain" @click="emit('go', 'general')">{{
          c.historySettings
        }}</UiButton>
      </div>
      <DailyHistory
        v-else-if="page === 'history' && history"
        v-model:date="date"
        :data="history"
        :days="days"
      />
      <template v-else-if="history">
        <div class="section-title">
          <h2>{{ c.habits }}</h2>
          <span>{{ format(c.coverage, { n: history.habits.days }) }}</span>
        </div>
        <div class="surface histogram">
          <div class="hour-caption">
            <h2 v-if="peak?.ratePerHour">{{ peak.hour }}:00 – {{ peak.hour + 1 }}:00</h2>
            <h2 v-else>{{ c.insufficientHours }}</h2>
            <span v-if="hour">{{ hour.hour }}:00 · {{ c.hourlyAvg }} {{ hourText(hour) }}</span>
          </div>
          <div class="hours">
            <button
              v-for="h in history.habits.hours"
              :key="h.hour"
              :aria-label="h.hour + ':00 · ' + hourText(h)"
              :aria-pressed="h.hour === hour?.hour"
              :class="{ missing: h.ratePerHour == null }"
              @click="selectedHour = h.hour"
            >
              <i
                :style="{
                  height: ((h.ratePerHour ?? 0) / Math.max(0.001, peak?.ratePerHour ?? 0)) * 82 + '%',
                }"
              />
              <small>{{ h.hour % 3 === 0 ? String(h.hour).padStart(2, "0") : "" }}</small>
            </button>
          </div>
          <small>{{ c.habitInfo }}</small>
        </div>
        <div class="section-title">
          <h2>{{ c.forecast }}</h2>
          <span v-if="selected">{{ seriesLabel(selected) }}</span>
        </div>
        <UiGroup>
          <UiRow :title="forecastTitle" :subtitle="forecastNote"
            ><span v-if="forecast?.ratePerHour != null">{{
              forecast.adjusted ? c.adjusted : c.recent
            }}</span></UiRow
          >
          <UiRow
            :title="c.hourly"
            :subtitle="
              forecast?.spanMs
                ? format(c.based, { count: forecast.samples, span: spanText(forecast.spanMs) })
                : ''
            "
            >{{
              forecast?.ratePerHour != null ? numberText(forecast.ratePerHour) + " " + c.points : "—"
            }}</UiRow
          >
          <UiRow :title="allowance" :subtitle="resetCaption ?? ''">{{
            insight?.allowance != null ? numberText(insight.allowance) + " " + c.points : "—"
          }}</UiRow>
        </UiGroup>
      </template>
    </template>
  </div>
</template>

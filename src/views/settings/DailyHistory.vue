<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import type { HistoryDay, HistoryResult } from "../../bridge/analytics";
import { format, messages } from "../../i18n";
import { copy as c, explain } from "../../i18n/analysis";
import UiIconButton from "../../ui/UiIconButton.vue";
import { numberText, spanText, when } from "./dashboard";
import QuotaPlot from "./QuotaPlot.vue";

const props = defineProps<{ data: HistoryResult; days: number }>();
const date = defineModel<string>("date", { required: true });
const grid = ref<HTMLElement>();
const index = computed(() => props.data.days.findIndex((day) => day.date === date.value));
const day = computed(() => props.data.days[index.value]);
const offset = computed(() => (new Date(props.data.days[0].date + "T00:00:00").getDay() + 6) % 7);
const peak = computed(() => Math.max(1, ...props.data.days.map((d) => d.delta ?? 0)));
const last = computed(() => props.data.points.find((p) => p.observedMs === day.value?.lastMs));
function level(d: HistoryDay) {
  return d.delta === null ? -1 : d.delta === 0 ? 0 : Math.ceil((d.delta / peak.value) * 4);
}
function usage(d: HistoryDay) {
  if (d.delta !== null) return format(c.value.added, { n: numberText(d.delta) });
  if (d.reason === "unknownPeriod" || d.reason === "missingReset") return explain(d.reason);
  if (d.reason === "noIntervals") return c.value.noIntervals;
  return !d.samples ? c.value.missing : d.samples === 1 ? c.value.single : c.value.unknown;
}
function select(i: number, focus = false) {
  const item = props.data.days[i];
  if (!item) return;
  date.value = item.date;
  if (focus) void nextTick(() => grid.value?.querySelectorAll("button")[i]?.focus());
}
function move(event: KeyboardEvent, i: number) {
  const shifts: Record<string, number> = { ArrowUp: -1, ArrowDown: 1, ArrowLeft: -7, ArrowRight: 7 };
  if (Object.hasOwn(shifts, event.key)) {
    event.preventDefault();
    select(i + shifts[event.key], true);
  }
}
</script>
<template>
  <div class="section-title">
    <h2>{{ c.remaining }}</h2>
    <span
      >{{ c.discontinuity
      }}<template v-if="data.retainedDays < days">
        · {{ format(c.keepShort, { days: data.retainedDays }) }}</template
      ></span
    >
  </div>
  <div class="surface chart"><QuotaPlot :history="data" :selected="date" @day="date = $event" /></div>
  <div class="section-title">
    <h2>{{ c.heat }}</h2>
    <div class="legend">
      {{ c.less }}<i v-for="v in 5" :key="v" :data-level="v - 1" />{{ c.more }}<i data-level="-1" />{{
        c.missing
      }}
    </div>
  </div>
  <div class="surface breakdown">
    <div ref="grid" class="calendar" role="group" :aria-label="c.heat">
      <span v-for="(name, i) in c.weekdays" :key="i">{{ name }}</span>
      <i v-for="n in offset" :key="'empty' + n" class="pad" />
      <button
        v-for="(d, i) in data.days"
        :key="d.date"
        :aria-label="d.date + ' · ' + usage(d)"
        :title="d.date + ' · ' + usage(d)"
        :data-level="level(d)"
        :aria-pressed="date === d.date"
        :tabindex="date === d.date ? 0 : -1"
        @click="select(i)"
        @keydown="move($event, i)"
      >
        <span v-if="d.delta === null && d.samples">{{ d.samples === 1 ? "•" : "?" }}</span>
      </button>
    </div>
    <div v-if="day" class="detail">
      <header>
        {{ date }} · {{ c.detail
        }}<UiIconButton
          icon="chevron-left"
          :label="c.prev"
          :disabled="!index"
          @click="select(index - 1)"
        /><UiIconButton
          icon="chevron-right"
          :label="c.next"
          :disabled="index === data.days.length - 1"
          @click="select(index + 1)"
        />
      </header>
      <h3 aria-live="polite">{{ usage(day) }}</h3>
      <p>
        {{ c.partial }}<template v-if="day.lastMs"> · {{ when(day.lastMs) }}</template>
      </p>
      <div class="detail-stats">
        <span v-if="last"
          >{{ c.last }} <b>{{ numberText(last.remaining) }}%</b></span
        >
        <span v-if="day.coveredMs"
          >{{ c.duration }} <b>{{ spanText(day.coveredMs) }}</b></span
        >
        <span
          >{{ c.recorded }} <b>{{ day.samples }}</b></span
        >
        <span v-if="day.gaps"
          >{{ c.gaps }} <b>{{ day.gaps }}</b></span
        >
        <span v-if="day.newPeriods"
          >{{ c.resets }} <b>{{ day.newPeriods }}</b></span
        >
        <span v-if="day.corrections"
          >{{ c.corrections }} <b>{{ day.corrections }}</b></span
        >
      </div>
      <p v-if="last">
        {{ last.resetsAtMs ? c.resetAt + " " + when(last.resetsAtMs) : messages.panel.noReset }}
      </p>
    </div>
  </div>
  <p v-if="data.unassigned" class="bottom-note">
    {{ format(c.unassigned, { n: numberText(data.unassigned) }) }}
  </p>
</template>
<style scoped>
.chart {
  padding: 22px 24px 12px;
}
.legend,
.detail header,
.detail-stats {
  display: flex;
  align-items: center;
  gap: 5px;
}
.legend,
.detail-stats,
.detail p,
.calendar {
  color: var(--muted);
  font-size: var(--text-caption);
}
.legend i {
  width: 13px;
  height: 13px;
  border-radius: 3px;
}
.legend i:last-of-type {
  margin-left: 12px;
}
.breakdown {
  display: grid;
  grid-template-columns: clamp(190px, 26%, 244px) 1fr;
  align-items: center;
  padding: 18px 24px;
}
.calendar {
  display: grid;
  grid-auto-flow: column;
  grid-template-rows: repeat(7, 19px);
  grid-auto-columns: 19px;
  gap: 4px;
  text-align: center;
}
.calendar button {
  border-radius: 4px;
  display: grid;
  place-items: center;
  line-height: 1;
  font-size: 14px;
}
.calendar button:hover,
.calendar button[aria-pressed="true"] {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
[data-level="-1"] {
  background: repeating-linear-gradient(-45deg, var(--track) 0 2px, transparent 2px 4px);
}
.calendar button:has(span) {
  background: var(--fill);
  color: var(--muted);
}
[data-level="0"] {
  background: var(--track);
}
[data-level="1"] {
  background: color-mix(in srgb, var(--accent) 32%, transparent);
}
[data-level="2"] {
  background: color-mix(in srgb, var(--accent) 54%, transparent);
}
[data-level="3"] {
  background: color-mix(in srgb, var(--accent) 78%, transparent);
}
[data-level="4"] {
  background: var(--accent);
}
.detail {
  border-left: 1px solid var(--separator);
  padding-left: clamp(16px, 2.5vw, 36px);
}
.detail header :first-child {
  margin-left: auto;
}
h3 {
  font-size: 20px;
  margin: 7px 0;
}
.detail-stats {
  flex-wrap: wrap;
  gap: 4px 18px;
  border-top: 1px solid var(--separator);
  margin: 12px 0 5px;
  padding-top: 10px;
}
.detail-stats b {
  font-size: 14px;
  font-weight: 500;
  color: var(--text);
  padding-left: 3px;
}
</style>

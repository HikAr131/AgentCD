<script setup lang="ts">
import { computed, ref, useId, watch } from "vue";
import type { HistoryResult, Insight } from "../../bridge/analytics";
import { copy as c } from "../../i18n/analysis";
import { messages } from "../../i18n";
import { now } from "../../bridge/store";
import { clockText, estimatedText, resetShort } from "../../logic/time";
import { numberText, when } from "./dashboard";

const props = defineProps<{
  history: HistoryResult | null;
  insight?: Insight | null;
  selected?: string;
  /** The current reading's reset was projected: points of its period carry the mark too. */
  estimated?: boolean;
}>();
const emit = defineEmits<{ day: [date: string] }>();
const gradient = useId();
const small = computed(() => !!props.insight);
const height = computed(() => (small.value ? 92 : 154));
const width = computed(() => (small.value ? 430 : 740));
const left = computed(() => (small.value ? 10 : 42));
const midnight = (date: string) => new Date(date + "T00:00:00").getTime();
const start = computed(() => {
  const i = props.insight;
  if (i?.resetsAtMs && i.key?.minutes) return i.resetsAtMs - i.key.minutes * 60_000;
  return props.history?.days.length ? midnight(props.history.days[0].date) : 0;
});
const end = computed(
  () =>
    props.insight?.resetsAtMs ||
    (props.history?.days.reduce((sum, d) => sum + d.durationMs, start.value) ?? 0),
);
function x(at: number) {
  return (
    left.value +
    width.value * Math.max(0, Math.min(1, (at - start.value) / Math.max(1, end.value - start.value)))
  );
}
const y = (value: number) => 10 + ((100 - value) * height.value) / 100;
const n = (a: number) => Math.round(a * 10) / 10;
const points = computed(() => {
  const rows = props.history?.points ?? [];
  const current = props.insight;
  if (!current) return rows;
  const anchor = rows.find(
    (p) => p.observedMs === current.observedMs && p.resetsAtMs === current.resetsAtMs,
  )?.periodAnchorMs;
  if (!anchor) return [];
  return rows.filter((p) => p.periodAnchorMs === anchor && p.observedMs <= (current.observedMs ?? 0));
});
const hovered = ref<number | null>(null);
watch(points, () => (hovered.value = null));
const detail = computed(() => (hovered.value === null ? null : points.value[hovered.value]));
const detailReset = computed(() => {
  const at = detail.value?.resetsAtMs;
  if (!at) return messages.value.panel.noReset;
  const text = c.value.resetAt + " " + when(at);
  return props.estimated && at === props.insight?.resetsAtMs ? estimatedText(text, messages.value) : text;
});
function inspect(event: PointerEvent) {
  const rect = (event.currentTarget as SVGSVGElement).getBoundingClientRect();
  const px = ((event.clientX - rect.left) / rect.width) * (small.value ? 450 : 804);
  const py = ((event.clientY - rect.top) / rect.height) * (small.value ? 124 : 196);
  let best = 18;
  hovered.value = null;
  points.value.forEach((p, i) => {
    const distance = Math.hypot(x(p.observedMs) - px, y(p.remaining) - py);
    if (distance < best) {
      best = distance;
      hovered.value = i;
    }
  });
}
const shape = computed(() => {
  let stroke = "",
    fill = "",
    dots = "",
    lastX = 0,
    firstX = 0;
  const bottom = y(0);
  for (const [idx, p] of points.value.entries()) {
    const px = n(x(p.observedMs)),
      py = n(y(p.remaining));
    const split = !idx || p.breakBefore || p.newPeriod || p.correction || !p.resetsAtMs;
    if (split) {
      if (idx) fill += "L" + lastX + "," + bottom + "Z";
      firstX = px;
      fill += "M" + firstX + "," + bottom;
    }
    const coords = px + "," + py;
    stroke += (split ? "M" : "L") + coords;
    fill += "L" + coords;
    if (split || points.value.length < 90 || idx === points.value.length - 1) dots += "M" + coords + "h.01";
    lastX = px;
  }
  return { stroke, fill: fill ? fill + "L" + lastX + "," + bottom + "Z" : "", dots };
});
const projection = computed(() => {
  const i = props.insight;
  if (!i || i.observedMs === null || i.usedPercent === null || !i.resetsAtMs) return null;
  const f = i.forecast;
  const t = f.status === "beforeReset" && f.exhaustedMs && f.exhaustedMs > now.value ? f.exhaustedMs : null;
  return { x: x(i.observedMs), y: y(100 - i.usedPercent), target: t ? x(t) : null };
});
const labels = computed(() => {
  const days = props.history?.days ?? [];
  return days.filter(
    (_, i) =>
      i === days.length - 1 ||
      (i % Math.ceil(days.length / 7) === 0 && i < days.length - 1 - Math.floor(days.length / 12)),
  );
});
const mark = computed(() => props.history?.days.find((d) => d.date === props.selected));
function choose(e: MouseEvent) {
  const b = (e.currentTarget as SVGSVGElement).getBoundingClientRect();
  const at =
    start.value +
    ((((e.clientX - b.left) / b.width) * 804 - left.value) / width.value) * (end.value - start.value);
  const day = props.history?.days.find((d) => midnight(d.date) <= at && at < midnight(d.date) + d.durationMs);
  if (day) emit("day", day.date);
}
</script>

<template>
  <div class="plot" :class="{ small }">
    <svg
      role="img"
      :aria-label="c.remaining"
      :viewBox="small ? '0 0 450 124' : '0 0 804 196'"
      preserveAspectRatio="none"
      @pointermove="inspect"
      @pointerleave="hovered = null"
      @click="!small && choose($event)"
    >
      <defs>
        <linearGradient :id="gradient" x1="0" y1="0" x2="0" y2="1">
          <stop stop-color="var(--accent)" stop-opacity=".18" />
          <stop offset="1" stop-color="var(--accent)" stop-opacity=".015" />
        </linearGradient>
      </defs>
      <g v-for="v in small ? [0, 50, 100] : [0, 25, 50, 75, 100]" :key="v">
        <text v-if="!small" :y="y(v) + 4" x="0">{{ v }}%</text>
        <line :x1="left" :x2="left + width" :y1="y(v)" :y2="y(v)" stroke="var(--separator)" />
      </g>
      <line
        v-if="small"
        x1="10"
        y1="10"
        x2="440"
        y2="102"
        stroke="currentColor"
        stroke-dasharray="2 4"
        opacity=".55"
      />
      <path v-if="shape.fill" :d="shape.fill" :fill="'url(#' + gradient + ')'" />
      <path
        v-if="shape.stroke"
        :d="shape.stroke"
        stroke="var(--accent)"
        fill="none"
        stroke-width="2.2"
        stroke-linejoin="round"
      />
      <path
        v-if="shape.dots"
        :d="shape.dots"
        stroke="var(--accent)"
        stroke-linecap="round"
        stroke-width="5"
      />
      <template v-if="projection">
        <line
          :x1="projection.x"
          :x2="projection.x"
          :y1="projection.y"
          :y2="y(0)"
          stroke="var(--accent)"
          stroke-dasharray="2 3"
        />
        <line
          v-if="projection.target != null"
          :x1="projection.x"
          :x2="projection.target"
          :y1="projection.y"
          :y2="y(0)"
          stroke="var(--accent)"
          stroke-width="2"
          stroke-dasharray="5 5"
        />
        <circle
          :cx="projection.x"
          :cy="projection.y"
          r="4.5"
          fill="var(--accent)"
          stroke="var(--bg-group)"
          stroke-width="1.5"
        />
        <text x="10" y="121">{{ end - start < 86400000 ? clockText(start, messages) : c.start }}</text>
        <text v-if="projection.x > 93 && projection.x < 367" :x="projection.x" y="121" text-anchor="middle">
          {{ c.sampled }}
        </text>
        <text x="440" y="121" text-anchor="end">
          {{ end - start < 86400000 ? clockText(end, messages) : resetShort(end, now, messages) }}
        </text>
      </template>
      <template v-else>
        <line
          v-if="mark"
          :x1="x(mark.lastMs ?? midnight(mark.date))"
          :x2="x(mark.lastMs ?? midnight(mark.date))"
          y1="10"
          :y2="y(0)"
          stroke="currentColor"
          stroke-dasharray="4 4"
        />
        <text
          v-for="d in labels"
          :key="d.date"
          :x="x(midnight(d.date) + d.durationMs / 2)"
          y="191"
          text-anchor="middle"
        >
          {{ d.date.slice(5).replace("-", "/") }}
        </text>
      </template>
      <circle
        v-if="detail"
        :cx="x(detail.observedMs)"
        :cy="y(detail.remaining)"
        r="5"
        fill="var(--accent)"
        stroke="var(--bg-group)"
        stroke-width="2"
      />
    </svg>
    <div v-if="detail" class="caption" :class="{ end: x(detail.observedMs) > width / 2 }">
      {{ when(detail.observedMs) }} · {{ c.remaining }} {{ numberText(detail.remaining) }}% <br />{{
        detailReset
      }}
      <template v-if="detail.newPeriod || detail.correction || detail.breakBefore">
        · {{ detail.newPeriod ? c.resets : detail.correction ? c.corrections : c.sampled }}</template
      >
    </div>
  </div>
</template>
<style scoped>
.caption {
  pointer-events: none;
  position: absolute;
  right: 0;
  top: 4px;
  font-size: var(--text-caption);
  color: var(--text);
  background: var(--bg-sheet);
  padding: 8px 12px;
  border-radius: var(--radius-control);
  box-shadow: var(--shadow-float);
}
.caption.end {
  left: 0;
  right: auto;
}
.plot {
  position: relative;
  color: var(--muted);
  height: 202px;
  min-width: 0;
}
.plot.small {
  height: 124px;
}
.plot svg {
  width: 100%;
  height: 100%;
  display: block;
}
.plot:not(.small) svg {
  cursor: crosshair;
}
text {
  fill: currentColor;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
@media (max-height: 680px) {
  .plot:not(.small) {
    height: 160px;
  }
}
</style>

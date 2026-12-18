<script setup lang="ts">
import { computed } from "vue";
import type { SourceState } from "../../bridge/contract";
import { resetStyle } from "../../bridge/store";
import { format, messages, percentText } from "../../i18n";
import { resetShort, windowResetLong } from "../../logic/time";
import { displayPercent, isFresh, mostConstrained, remainingPercent, toneFor, windowLabel } from "../../logic/windows";

// One ring per source: the remaining share of its tightest window. Used up, the ring is a bare
// track and the countdown moves inside it.
const props = defineProps<{ source: SourceState; now: number; lowThreshold: number }>();

const RADIUS = 21;

const limiting = computed(() => isFresh(props.source, props.now)
  ? mostConstrained(props.source.windows, props.now)
  : null);
const remaining = computed(() => limiting.value ? remainingPercent(limiting.value, props.now) : null);
const percent = computed(() => remaining.value === null ? null : displayPercent(remaining.value));
const tone = computed(() => remaining.value === null ? "unknown" : toneFor(remaining.value, props.lowThreshold));
const name = computed(() => messages.value.sources[props.source.id]);
const short = computed(() =>
  limiting.value ? resetShort(limiting.value.resetsAtMs, props.now, messages.value, resetStyle.value) : null,
);
const centre = computed(() =>
  percent.value === null ? "—" : tone.value === "empty" ? (short.value ?? "0%") : percentText(percent.value, messages.value),
);
const below = computed(() => tone.value === "empty" ? messages.value.orb.depleted : (short.value ?? "—"));
const description = computed(() => {
  const m = messages.value;
  if (!limiting.value || percent.value === null) {
    const waiting = isFresh(props.source,props.now) && props.source.windows.some(
      (item) => item.resetsAtMs !== null && item.resetsAtMs <= props.now,
    );
    return `${name.value} · ${waiting ? m.panel.waiting : m.orb.empty}`;
  }
  const head = format(m.panel.windowSummary, {
    label: `${name.value} · ${windowLabel(limiting.value, m)}`,
    percent: percentText(percent.value, m),
  });
  const reset = windowResetLong(limiting.value, props.now, m, resetStyle.value);
  return reset ? `${head}${m.common.listJoiner}${reset}` : head;
});
</script>

<template>
  <div class="gauge" :class="`is-${tone}`" :title="description">
    <div
      class="gauge__ring"
      :role="percent === null ? 'img' : 'progressbar'"
      :aria-valuemin="percent === null ? undefined : 0"
      :aria-valuemax="percent === null ? undefined : 100"
      :aria-valuenow="percent ?? undefined"
      :aria-valuetext="percent === null ? undefined : description"
      :aria-label="percent === null ? description : name"
    >
      <svg viewBox="0 0 46 46" width="46" height="46" aria-hidden="true">
        <circle class="gauge__track" cx="23" cy="23" :r="RADIUS" />
        <circle
          v-if="percent !== null && percent > 0"
          class="gauge__arc"
          cx="23"
          cy="23"
          :r="RADIUS"
          pathLength="100"
          :stroke-dasharray="`${percent} 100`"
        />
      </svg>
      <span class="gauge__centre num">{{ centre }}</span>
    </div>
    <span class="gauge__name">{{ name }}</span>
    <span class="gauge__reset num">{{ below }}</span>
  </div>
</template>

<style scoped>
.gauge {
  display: grid;
  justify-items: center;
  min-width: 56px;
  gap: 2px;
}
.gauge__ring {
  position: relative;
  display: grid;
  place-items: center;
  width: 46px;
  height: 46px;
  margin-bottom: 3px;
}
.gauge__ring svg {
  position: absolute;
  inset: 0;
  transform: rotate(-90deg);
}
.gauge__track,
.gauge__arc {
  fill: none;
  stroke-width: 4;
}
.gauge__track {
  stroke: var(--ring-track);
}
.gauge__arc {
  stroke: var(--accent);
  stroke-linecap: round;
}
.is-low .gauge__arc {
  stroke: var(--warning);
}
.gauge__centre {
  position: relative;
  font-size: 12px;
  line-height: 1;
  letter-spacing: -0.02em;
  color: var(--text);
}
.is-low .gauge__centre {
  color: var(--warning-text);
}
.gauge__name,
.gauge__reset {
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  line-height: 14px;
  min-height: 14px;
}
.gauge__name {
  color: var(--text);
  font-size: 12px;
  line-height: 16px;
}
.gauge__reset {
  color: var(--orb-muted);
}
</style>

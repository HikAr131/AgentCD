<script setup lang="ts">
import { computed } from "vue";
import type { SourceState } from "../../bridge/contract";
import { resetStyle } from "../../bridge/store";
import { format, messages, percentText } from "../../i18n";
import { resetLong, resetShort } from "../../logic/time";
import { displayPercent, mostConstrained, remainingPercent, toneFor, windowLabel } from "../../logic/windows";

// One ring per source: the remaining share of its tightest window. Used up, the ring is a bare
// track and the countdown moves inside it.
const props = defineProps<{ source: SourceState; now: number; lowThreshold: number }>();

const RADIUS = 21;

const limiting = computed(() => mostConstrained(props.source.windows, props.now));
const remaining = computed(() => (limiting.value ? remainingPercent(limiting.value, props.now) : 0));
const percent = computed(() => displayPercent(remaining.value));
const tone = computed(() => toneFor(remaining.value, props.lowThreshold));
const name = computed(() => messages.value.sources[props.source.id]);
const short = computed(() =>
  limiting.value ? resetShort(limiting.value.resetsAtMs, props.now, messages.value, resetStyle.value) : null,
);
const centre = computed(() =>
  tone.value === "empty" ? (short.value ?? "0%") : percentText(percent.value, messages.value),
);
const below = computed(() => (tone.value === "empty" ? messages.value.orb.depleted : (short.value ?? "")));
const description = computed(() => {
  if (!limiting.value) return name.value;
  const m = messages.value;
  const head = format(m.panel.windowSummary, {
    label: `${name.value} · ${windowLabel(limiting.value, m)}`,
    percent: percentText(percent.value, m),
  });
  const reset = resetLong(limiting.value.resetsAtMs, props.now, m, resetStyle.value);
  return reset ? `${head}${m.common.listJoiner}${reset}` : head;
});
</script>

<template>
  <div class="gauge" :class="`is-${tone}`" :title="description">
    <div
      class="gauge__ring"
      role="progressbar"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-valuenow="percent"
      :aria-valuetext="description"
      :aria-label="name"
    >
      <svg viewBox="0 0 46 46" width="46" height="46" aria-hidden="true">
        <circle class="gauge__track" cx="23" cy="23" :r="RADIUS" />
        <circle
          v-if="percent > 0"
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
  width: 64px;
  min-width: 0;
}
.gauge__ring {
  position: relative;
  display: grid;
  place-items: center;
  width: 46px;
  height: 46px;
  margin-bottom: 5px;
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
}
.gauge__reset {
  color: var(--orb-muted);
}
</style>

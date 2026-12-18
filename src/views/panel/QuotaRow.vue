<script setup lang="ts">
import { computed } from "vue";
import type { QuotaWindow } from "../../bridge/contract";
import { resetStyle } from "../../bridge/store";
import { format, messages, percentText } from "../../i18n";
import { windowResetLong } from "../../logic/time";
import { displayPercent, remainingPercent, toneFor, windowLabel } from "../../logic/windows";

// One quota window: label and reset time on the first line, the remaining bar under it, and the
// remaining percent as the row's figure on the right. Low turns amber; used up leaves a bare
// track and lets the countdown speak.
const props = defineProps<{ window: QuotaWindow; now: number; lowThreshold: number }>();

const remaining = computed(() => remainingPercent(props.window, props.now));
const percent = computed(() => (remaining.value === null ? undefined : displayPercent(remaining.value)));
const tone = computed(() =>
  remaining.value === null ? "waiting" : toneFor(remaining.value, props.lowThreshold),
);
const label = computed(() => windowLabel(props.window, messages.value));
const reset = computed(() =>
  remaining.value === null
    ? messages.value.panel.waiting
    : (windowResetLong(props.window, props.now, messages.value, resetStyle.value) ??
      messages.value.panel.noReset),
);
const figure = computed(() => (percent.value == null ? "—" : percentText(percent.value, messages.value)));
const summary = computed(() => {
  const head = format(messages.value.panel.windowSummary, { label: label.value, percent: figure.value });
  return reset.value ? `${head}${messages.value.common.listJoiner}${reset.value}` : head;
});
</script>

<template>
  <div class="quota" :class="`is-${tone}`">
    <div class="quota__line">
      <span class="quota__label">{{ label }}</span>
      <span v-if="reset" class="quota__reset num">{{ reset }}</span>
    </div>
    <div
      class="quota__bar"
      role="progressbar"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-valuenow="percent"
      :aria-valuetext="summary"
      :aria-label="label"
    >
      <span v-if="percent && percent > 0" class="quota__fill" :style="{ width: `${percent}%` }" />
    </div>
    <span class="quota__figure num" aria-hidden="true">{{ figure }}</span>
  </div>
</template>

<style scoped>
.quota {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  grid-template-areas:
    "line figure"
    "bar bar";
  column-gap: var(--space-4);
  row-gap: 6px;
  align-items: center;
}
.quota__line {
  grid-area: line;
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
  min-width: 0;
  white-space: nowrap;
}
.quota__label {
  flex-shrink: 0;
  color: var(--text);
}
.quota__reset {
  margin-left: auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.quota__bar {
  grid-area: bar;
  position: relative;
  height: 5px;
  overflow: hidden;
  border-radius: var(--radius-pill);
  background: var(--track);
}
.quota__fill {
  display: block;
  height: 100%;
  min-width: 6px;
  border-radius: inherit;
  background: var(--accent);
}
.is-low .quota__fill {
  background: var(--warning);
}
.quota__figure {
  grid-area: figure;
  /* Wide enough for "100%", so every bar in the panel ends on the same line. */
  min-width: 36px;
  text-align: right;
  font-size: var(--text-body);
  line-height: var(--leading-figure);
  color: var(--accent-text);
}
.is-low .quota__figure {
  color: var(--warning-text);
}
.is-empty .quota__figure {
  color: var(--muted);
}
.is-empty .quota__reset {
  color: var(--text);
}
</style>

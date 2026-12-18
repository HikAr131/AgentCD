<script setup lang="ts">
import { computed } from "vue";
import type { SourceState } from "../../bridge/contract";
import { format, messages } from "../../i18n";
import { statusLine } from "../../logic/sources";
import { dataAge, clockText } from "../../logic/time";
import { copy } from "../../i18n/analysis";
import { displayPercent, isFresh, readableWindows, remainingPercent, windowLabel } from "../../logic/windows";
import UiButton from "../../ui/UiButton.vue";
import UiIcon from "../../ui/UiIcon.vue";
import QuotaRow from "./QuotaRow.vue";

// One source: its name with the plan as a quiet label, how old the data is when that matters,
// then one row per quota window, or one calm sentence saying what to do next.
const props = defineProps<{ source: SourceState; now: number; lowThreshold: number }>();
const emit = defineEmits<{ report: [context: string] }>();

const name = computed(() => messages.value.sources[props.source.id]);
const windows = computed(() =>
  isFresh(props.source, props.now) ? readableWindows(props.source.windows) : [],
);
const status = computed(() => {
  if (props.source.error) return statusLine({ ...props.source, status: "error" }, messages.value);
  if (props.source.status === "ok" && props.source.windows.length && !isFresh(props.source, props.now))
    return { tone: "warning", text: copy.value.old, reportable: false };
  if (props.source.status === "ok" && windows.value.length === 0)
    return statusLine({ ...props.source, status: "noData" }, messages.value);
  return statusLine(props.source, messages.value);
});
const age = computed(() =>
  props.source.status === "ok" ? dataAge(props.source.observedMs, props.now, messages.value) : null,
);

const lastRead = computed(() => {
  const source = props.source;
  if (!source.error || !source.observedMs || !isFresh({ ...source, error: null }, props.now)) return "";
  const entries = readableWindows(source.windows).flatMap((w) => {
    const remaining = remainingPercent(w, props.now);
    return remaining === null ? [] : [windowLabel(w, messages.value) + " " + displayPercent(remaining) + "%"];
  });
  return entries.length
    ? copy.value.previous + " " + clockText(source.observedMs, messages.value) + " · " + entries.join(" · ")
    : "";
});
function report() {
  const error = props.source.error;
  emit(
    "report",
    format(messages.value.feedback.prefill, {
      name: name.value,
      message: status.value?.text ?? "",
      code: error?.code ?? "unspecified",
    }),
  );
}
</script>

<template>
  <section class="source" :aria-labelledby="`source-${source.id}`">
    <header class="source__head">
      <h2 :id="`source-${source.id}`" class="source__name">{{ name }}</h2>
      <span v-if="source.plan" class="source__plan">{{ source.plan }}</span>
      <span v-if="age" class="source__age num">{{ age }}</span>
    </header>
    <div v-if="windows.length" class="source__windows">
      <QuotaRow
        v-for="(window, index) in windows"
        :key="index"
        :window="window"
        :now="now"
        :low-threshold="lowThreshold"
      />
    </div>
    <div v-else-if="status" class="source__status" :class="`is-${status.tone}`">
      <UiIcon v-if="status.tone === 'error'" name="warning" :size="14" class="source__status-icon" />
      <p class="source__status-text">{{ status.text }}</p>
      <UiButton v-if="status.reportable" variant="plain" class="source__report" @click="report">
        {{ messages.common.reportProblem }}
      </UiButton>
    </div>
    <p v-if="lastRead" class="source__age num">{{ lastRead }}</p>
  </section>
</template>

<style scoped>
.source {
  display: grid;
  gap: 10px;
  padding: 10px var(--space-4) 12px;
}
.source__head {
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
  min-width: 0;
  white-space: nowrap;
}
.source__name {
  font-size: var(--text-headline);
  line-height: var(--leading-headline);
  color: var(--text);
}
.source__plan {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.source__age {
  margin-left: auto;
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.source__windows {
  display: grid;
  gap: var(--space-3);
}
.source__status {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  column-gap: 6px;
  align-items: start;
  color: var(--muted);
}
.source__status.is-quiet {
  grid-template-columns: minmax(0, 1fr);
}
.source__status-icon {
  margin-top: 3px;
  color: var(--danger-text);
}
.source__status-text {
  min-width: 0;
}
.source__report {
  grid-column: 2;
  justify-self: start;
  margin: var(--space-1) 0 0 calc(-1 * var(--space-2));
  color: var(--accent-text);
}
</style>

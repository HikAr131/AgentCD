<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch, watchEffect } from "vue";
import { call, nativeHost } from "../../bridge/host";
import { Channel } from "@tauri-apps/api/core";
import { settings } from "../../bridge/store";
import { artwork, type Artwork } from "./artwork";
import { locale } from "../../i18n";
import { shareText as m } from "../../i18n/share";
import UiButton from "../../ui/UiButton.vue";
import UiIconButton from "../../ui/UiIconButton.vue";
import UiDialog from "../../ui/UiDialog.vue";
import UiSelect from "../../ui/UiSelect.vue";
import UiSegmented from "../../ui/UiSegmented.vue";
import UiSwitch from "../../ui/UiSwitch.vue";
import { draw, resources } from "./card";
import { exportCard } from "./export";
import { kinds, localDate, names, period, rangeText, setting, sources as agents, summarize, type Action, type Kind, type Filter, type Report, type Vendor } from "./report";
import pool from "./titles.json";

const kind = defineModel<Kind>("kind", { required: true });
const emit = defineEmits<{ close: []; picked: [Kind] }>();
const offset = ref(0);
const filter = ref<Filter>("all");
const today = ref(localDate());
const result = shallowRef<Report>();
const loading = ref(false);
const files = ref(0);
const failed = ref(false);
const busy = ref<Action>();
const notice = ref("");
const canvas = ref<HTMLCanvasElement>();
const ready = ref(false);
const logo = shallowRef<HTMLImageElement>();
const pictures = new Map<Vendor, Promise<Artwork>>();
const picture = shallowRef<Artwork>();
const showCost = ref(localStorage.getItem("share.cost") !== "hide");
const titles = computed(() => pool[locale.value === "en" ? "en" : "zh-Hans"]);
const draws = new Map<string, string[]>();
const recent: string[] = [];
const title = ref<string[]>([]);
const kindOptions = computed(() => kinds.map(value => ({ value, label: m.value.kinds[value] })));
const range = computed(() => period(kind.value, today.value, offset.value));
const summary = computed(() => summarize(result.value?.rows ?? [], range.value, filter.value, m.value.unknown, m.value.others));
const label = computed(() => rangeText(range.value.start ?? summary.value?.start ?? today.value, range.value.end, locale.value));
const canBack = computed(() => Boolean(range.value.start && result.value &&
  (result.value.older || result.value.rows.some(row => row.date < range.value.start!))));
const sources = computed(() => {
  const ids = agents.filter(id => settings.value?.sources[setting[id]]);
  if (kind.value === "career" && result.value) {
    const totals = (id: Filter) => result.value!.rows.reduce((n, r) => n + (r.source === id ? r.input + r.output : 0), 0);
    ids.sort((a, b) => totals(b) - totals(a));
  }
  return [{ value: "all" as const, label: m.value.all }, ...ids.map(value => ({ value, label: names[value] }))];
});
const key = computed(() => [locale.value, kind.value, range.value.start, filter.value].join("/"));
const status = computed(() => failed.value ? m.value.failed : loading.value ? m.value.loading
  : result.value?.older || result.value?.rows.length ? m.value.empty : m.value.missing);
const canExport = computed(() => !!summary.value && ready.value && !loading.value && !failed.value && !busy.value);
let generation = 0;
let loadedFrom: string | null | undefined;

function chooseTitle(shuffle = true) {
  const cached = draws.get(key.value);
  if (!shuffle && cached) { title.value = cached; return; }
  const available = titles.value.filter(([name]) => !recent.includes(name) && name !== title.value[0]);
  title.value = available[Math.floor(Math.random() * available.length)];
  recent.push(title.value[0]);
  if (recent.length > titles.value.length / 2) recent.shift();
  draws.set(key.value, title.value);
  notice.value = "";
}

async function read(force = false) {
  const since = range.value.start;
  if (!force && result.value && (loadedFrom === null || (since && loadedFrom && loadedFrom <= since))) return;
  const id = ++generation;
  files.value = 0;
  const progress = nativeHost ? new Channel<number>(n => { if (id === generation) files.value = n; }) : undefined;
  loading.value = true;
  failed.value = false;
  notice.value = "";
  result.value = undefined;
  try {
    const [data, image] = await Promise.all([
      call<Report>("share_usage", { since, progress }),
      logo.value ?? resources(),
    ]);
    if (id !== generation) return;
    logo.value = image;
    loadedFrom = data.older ? since : null;
    result.value = data;
  } catch {
    if (id === generation) failed.value = true;
  } finally {
    if (id === generation) loading.value = false;
  }
}

function reload() {
  pictures.clear();
  today.value = localDate();
  void read(true);
}

watch(kind, value => {
  offset.value = 0;
  emit("picked", value);
  localStorage.setItem("share.kind", value);
}, { immediate: true, flush: "sync" });
watch(showCost, value => {
  localStorage.setItem("share.cost", value ? "show" : "hide");
  notice.value = "";
});
watch(key, () => { chooseTitle(false); notice.value = ""; }, { immediate: true });
watch(range, () => void read(), { immediate: true });
watch(() => JSON.stringify(settings.value?.sources), (_, previous) => {
  if (previous) { filter.value = "all"; reload(); }
});
watch(() => summary.value?.vendor, async (vendor, _, onCleanup) => {
  picture.value = undefined;
  ready.value = false;
  if (!vendor) return;
  let current = true;
  onCleanup(() => { current = false; });
  if (!pictures.has(vendor)) pictures.set(vendor, artwork(vendor));
  try {
    const image = await pictures.get(vendor);
    if (current) picture.value = image;
  } catch {
    pictures.delete(vendor);
    if (current) failed.value = true;
  }
}, { immediate: true });
watchEffect(() => {
  ready.value = false;
  if (!summary.value || !canvas.value || !logo.value || !picture.value || failed.value) return;
  try {
    draw(canvas.value, { report: summary.value, lang: locale.value, text: m.value,
      kind: kind.value, filter: filter.value, showCost: showCost.value, title: title.value }, logo.value, picture.value);
    ready.value = true;
  } catch { failed.value = true; }
}, { flush: "post" });

async function output(action: Action) {
  if (!canExport.value || !canvas.value) return;
  busy.value = action;
  notice.value = "";
  const name = ["AgentCD", kind.value, filter.value, range.value.start ?? today.value].join("-");
  try {
    if (await exportCard(action, canvas.value, name)) {
      notice.value = action === "copy" ? m.value.copied : action === "save" ? m.value.saved : "";
    }
  } catch (error) {
    if (!(error instanceof DOMException && error.name === "AbortError")) notice.value = m.value.exportError;
  } finally { busy.value = undefined; }
}

function shortcut(event: KeyboardEvent) {
  if (!canvas.value?.closest("dialog")?.open || busy.value) return;
  const key = event.key.toLowerCase();
  if ((event.ctrlKey || event.metaKey) && ["c", "s", "r"].includes(key)) {
    event.preventDefault();
    event.stopPropagation();
    if (canExport.value && !event.repeat) {
      if (key === "r") chooseTitle();
      else void output(key === "c" ? "copy" : "save");
    }
  } else if (event.target instanceof HTMLElement && !event.target.closest('[role="radiogroup"], .ui-select') && !loading.value) {
    if (key === "arrowleft" && canBack.value) offset.value--;
    if (key === "arrowright" && offset.value < 0) offset.value++;
  }
}
onMounted(() => {
  window.addEventListener("keydown", shortcut, true);
  if (nativeHost) void call("share_preview", { open: true }).catch(() => undefined);
  void nextTick(() => canvas.value?.closest("dialog")?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"]')?.focus());
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", shortcut, true);
  generation++;
  if (nativeHost) void call("share_preview", { open: false }).catch(() => undefined);
});
</script>

<template>
  <UiDialog :open="true" :title="m.title" :width="838" :persistent="!!busy" @update:open="emit('close')">
    <template #tools>
      <UiSegmented v-model="kind" :options="kindOptions" :label="m.period" :disabled="!!busy" />
      <UiIconButton icon="window-close" :label="m.close" :disabled="!!busy" @click="emit('close')" />
    </template>
    <div class="report-layout">
      <div class="artwork" :aria-busy="loading">
        <canvas ref="canvas" width="1080" height="1350" v-show="ready && summary && !loading && !failed"
          role="img" :aria-label="summary ? [label, summary.total + ' Tokens', summary.champion, title[0], summary.model].join(' · ') : m.preview" />
        <div v-if="!summary || failed || loading || !picture" class="empty" role="status">
          <p>{{ summary && !failed && !picture ? m.preparing : status }}</p>
          <small v-if="loading && files">{{ locale === "en" ? files + " files read" : "已读取 " + files + " 个文件" }}</small>
          <UiButton v-if="failed" @click="reload">{{ m.retry }}</UiButton>
          <small v-else-if="!loading && (result?.rows.length || result?.older)">{{ m.tryEarlier }}</small>
        </div>
      </div>
      <div class="options">
        <div class="line">
          <span class="caption">{{ m.period }}</span>
          <UiButton v-if="offset < 0" variant="plain" @click="offset = 0">{{ m.today }}</UiButton>
          <UiIconButton icon="refresh" :label="m.refresh" :spinning="loading" :disabled="loading || !!busy" @click="reload" />
        </div>
        <div v-if="kind !== 'career'" class="line date">
          <UiIconButton icon="chevron-left" :label="m.prev" :disabled="!canBack || loading || !!busy" @click="offset--" />
          <span>{{ label }}</span>
          <UiIconButton icon="chevron-right" :label="m.next" :disabled="offset === 0 || loading || !!busy" @click="offset++" />
        </div>
        <div v-else class="date career">{{ summary ? label : m.kinds.career }}</div>
        <div class="line source">
          {{ m.source }}
          <UiSelect v-model="filter" :options="sources" :label="m.source" :disabled="!!busy" />
        </div>
        <div class="line">
          <span class="award">{{ summary ? title[0] : "—" }}</span>
          <UiButton variant="plain" :disabled="!canExport" @click="chooseTitle()">{{ m.shuffle }}</UiButton>
        </div>
        <div class="line">
          {{ m.cost }}
          <UiSwitch :model-value="showCost" :disabled="!summary || !!busy"
            :label="m.cost" @update:model-value="showCost = $event" />
        </div>
        <div class="notes">
          <p v-if="summary?.missingTokens.size" class="partial">{{ m.requestsOnly }}</p>
          <template v-if="showCost && summary">
            <p v-if="summary.cost === null">{{ m.unavailable }}</p>
            <p v-else>{{ summary.partialCost ? m.partialPricing : m.pricing }}</p>
          </template>
          <p>{{ m.private }}</p>
          <p v-if="result?.partial" class="partial">{{ m.partial }}</p>
        </div>
        <div class="actions">
          <p role="status" class="notice">{{ notice }}</p>
          <UiButton variant="primary" class="primary" :disabled="!canExport" :busy="busy === 'copy'" autofocus @click="output('copy')">{{ m.copy }}</UiButton>
          <UiButton :disabled="!canExport" :busy="busy === 'save'" @click="output('save')">{{ m.save }}</UiButton>
          <UiButton :disabled="!canExport" :busy="busy === 'share'" @click="output('share')">{{ m.share }}</UiButton>
        </div>
      </div>
    </div>
  </UiDialog>
</template>

<style scoped>
.report-layout {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 312px;
  gap: var(--space-5);
  padding-top: var(--space-3);
}
.artwork {
  position: relative;
  display: grid;
  place-items: center;
  min-height: 410px;
  height: min(566px, calc(100vh - 128px));
  border-radius: var(--radius-card);
  background: var(--fill);
}
canvas {
  position: absolute;
  max-width: 100%;
  max-height: 100%;
  aspect-ratio: 4 / 5;
  width: auto;
  height: auto;
  border-radius: var(--radius-card);
}
.empty { text-align: center; padding: var(--space-4); }
.empty small, .caption, .notes { color: var(--muted); font-size: var(--text-caption); line-height: var(--leading-caption); }
.empty p { margin-bottom: var(--space-2); font-size: var(--text-headline); }
.options { display: flex; flex-direction: column; gap: var(--space-2); }
.line { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); min-height: 32px; }
.caption { margin-right: auto; }
.date { background: var(--fill); border-radius: var(--radius-control); min-height: 36px; text-align: center; }
.career { display: grid; place-items: center; }
.source { margin: var(--space-2) 0; }
.award { color: var(--accent-text); }
.line :deep(.ui-button) { flex-shrink: 0; }
.notes { margin-top: var(--space-2); display: grid; gap: var(--space-1); }
.partial { color: var(--warning-text); }
.actions { display: grid; margin-top: auto; grid-template-columns: 1fr 1fr; gap: var(--space-2); }
.actions :deep(button) { min-height: 35px; }
.primary, .notice { grid-column: span 2; }
.notice { text-align: center; color: var(--accent-text); }
@media (max-height: 680px) {
  .options { gap: var(--space-1); }
}
</style>

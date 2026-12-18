import timing from "../../logic/timing.json";
import { computed, onScopeDispose, ref, shallowRef, watch, type Ref } from "vue";
import type { HistoryDays, HistoryResult, Insights, SeriesKey } from "../../bridge/analytics";
import type { QuotaWindow, SettingsPage, SourceId } from "../../bridge/contract";
import { SOURCE_IDS } from "../../bridge/contract";
import { getInsights, onHistoryChanged, queryHistory } from "../../bridge/commands";
import { appState, enabledSources, now, settings } from "../../bridge/store";
import { format, locale, messages } from "../../i18n";
import { copy, explain } from "../../i18n/analysis";
import { clockText, estimatedText } from "../../logic/time";
import { displayPercent, isFresh, remainingPercent, windowLabel } from "../../logic/windows";

export const numberText = (value: number) => String(Number(value.toFixed(2)));
export function spanText(ms: number) {
  const minutes = Math.max(1, Math.round(ms / 60_000));
  const h = Math.floor(minutes / 60),
    m = minutes % 60;
  return [h && h + " " + copy.value.hr, m && m + " " + copy.value.minute].filter(Boolean).join(" ");
}
export function when(ms: number) {
  const day = new Date(ms);
  const date =
    day.toDateString() === new Date(now.value).toDateString()
      ? ""
      : day.toLocaleDateString(locale.value, { month: "short", day: "numeric" }) + " ";
  return date + clockText(ms, messages.value);
}
export function identity(key: SeriesKey) {
  return JSON.stringify([key.source, key.modelKey, key.kind, key.minutes]);
}
export function keyFor(source: SourceId, w: QuotaWindow): SeriesKey {
  return { source, modelKey: w.name ?? "", kind: w.kind, minutes: w.minutes ?? 0 };
}
export function seriesLabel(key: SeriesKey) {
  return windowLabel(
    { name: key.modelKey || null, kind: key.kind, minutes: key.minutes, usedPercent: 0, resetsAtMs: null },
    messages.value,
  );
}
export const invalidation = ref(0);

export function useDashboard(page: Ref<SettingsPage>) {
  const results = shallowRef<Partial<Record<SourceId, Insights>>>({});
  const error = ref(false),
    busy = ref(false),
    visible = ref(!document.hidden);
  const choice = ref(""),
    days = ref<HistoryDays>(30);
  const date = ref("");
  const history = shallowRef<HistoryResult | null>(null);
  const historical = computed(() => page.value !== "overview");
  const records = computed(() =>
    enabledSources.value.flatMap((source) =>
      source.windows.map((window, index) => {
        const entry = results.value[source.id]?.items.find((x) => x.index === index);
        const current = isFresh(source, now.value);
        const remaining = current ? remainingPercent(window, now.value) : null;
        const insight =
          entry &&
          entry.observedMs === source.observedMs &&
          entry.usedPercent === window.usedPercent &&
          entry.resetsAtMs === window.resetsAtMs &&
          remaining !== null
            ? entry
            : null;
        const key = insight?.key ?? keyFor(source.id, window);
        return {
          source,
          window,
          key,
          id: identity(key),
          index,
          insight,
          remaining,
          percent: remaining === null ? null : displayPercent(remaining),
        };
      }),
    ),
  );
  const series = computed(() => {
    const items = new Map<string, SeriesKey>();
    if (!historical.value) for (const item of records.value) items.set(item.id, item.key);
    if (historical.value)
      for (const result of Object.values(results.value)) {
        for (const key of result.series) items.set(identity(key), key);
      }
    return Array.from(items.values());
  });
  const selected = computed(
    () =>
      series.value.find((k) => identity(k) === choice.value) ??
      records.value.find((r) => r.remaining !== null && series.value.some((k) => identity(k) === r.id))
        ?.key ??
      series.value[0],
  );
  const selectedId = computed(() => (selected.value ? identity(selected.value) : ""));
  const current = computed(() => records.value.find((r) => r.id === selectedId.value));
  const currentResult = computed(() => selected.value && results.value[selected.value.source]);
  const sourceOptions = computed(() =>
    SOURCE_IDS.filter((id) => series.value.some((k) => k.source === id)).map((value) => ({
      value,
      label: messages.value.sources[value],
    })),
  );
  const periodOptions = computed(() =>
    series.value
      .filter((k) => k.source === selected.value?.source)
      .map((k) => ({ value: identity(k), label: seriesLabel(k) })),
  );
  const insight = computed(() => current.value?.insight);
  const forecast = computed(() => {
    const f = insight.value?.forecast;
    if (
      f?.ratePerHour != null &&
      insight.value?.observedMs &&
      now.value - insight.value.observedMs > timing.forecastMs
    )
      return { ...f, status: "unknown" as const, reason: "needsUpdate" as const, ratePerHour: null };
    return f;
  });
  const forecastTitle = computed(() => {
    const f = forecast.value,
      item = current.value;
    if (!item) return copy.value.unknown;
    if (!isFresh(item.source, now.value)) return item.source.error ? copy.value.check : copy.value.old;
    if (item.remaining === null) return messages.value.panel.waiting;
    if (item.remaining === 0) return copy.value.depleted;
    if (f?.status === "beforeReset" && f.exhaustedMs && f.exhaustedMs > now.value)
      return format(copy.value.runOut, { time: when(f.exhaustedMs) });
    if (f?.status === "untilReset") return copy.value.until;
    return item.percent + "% " + copy.value.left;
  });
  const storageMessage = computed(() =>
    Object.values(results.value).some((result) => result.incompatible)
      ? copy.value.incompatible
      : copy.value.readFailed,
  );
  const forecastNote = computed(() => {
    const f = forecast.value,
      entry = insight.value;
    if (currentResult.value?.available === false) return storageMessage.value;
    if (current.value?.remaining == null)
      return current.value?.source.observedMs ? when(current.value.source.observedMs) : copy.value.missing;
    if (!entry || !f) return busy.value ? messages.value.status.loading : copy.value.unknown;
    if (f.status === "beforeReset" && entry.resetsAtMs && f.exhaustedMs)
      return f.exhaustedMs <= now.value
        ? explain("needsUpdate")
        : format(copy.value.early, { span: spanText(entry.resetsAtMs - f.exhaustedMs) });
    if (f.status === "depleted") {
      if (!entry.resetsAtMs) return messages.value.panel.noReset;
      const text = copy.value.resetAt + " " + when(entry.resetsAtMs);
      return current.value?.window.resetEstimated ? estimatedText(text, messages.value) : text;
    }
    if (f.status === "untilReset") return f.adjusted ? copy.value.adjusted : copy.value.recent;
    return explain(entry.reason ?? f.reason);
  });
  let disposed = false,
    version = 0,
    serial = 0,
    querySerial = 0;
  let release: (() => void) | undefined;
  const invalidate = () => {
    history.value = null;
    results.value = {};
    invalidation.value++;
  };
  const handleVisible = () => {
    visible.value = !document.hidden;
    if (visible.value) invalidation.value++;
  };
  document.addEventListener("visibilitychange", handleVisible);
  void onHistoryChanged((event) => {
    if (event.version <= version) return;
    version = event.version;
    invalidation.value++;
  })
    .then((stop) => {
      if (disposed) stop();
      else release = stop;
    })
    .catch(() => {
      error.value = true;
    });
  onScopeDispose(() => {
    disposed = true;
    serial++;
    querySerial++;
    release?.();
    document.removeEventListener("visibilitychange", handleVisible);
  });
  const prefs = computed(() =>
    JSON.stringify([settings.value?.historyDays, settings.value?.historyEnabled, settings.value?.sources]),
  );
  const readings = computed(() =>
    JSON.stringify(
      appState.value?.sources.map((s) => [s.id, s.enabled, s.status, !!s.error, s.observedMs, s.windows]),
    ),
  );
  const minute = computed(() => Math.floor(now.value / 60_000));
  const calendar = computed(() => {
    const d = new Date(now.value);
    return d.toDateString() + ":" + d.getTimezoneOffset();
  });
  watch(
    [readings, prefs, minute, invalidation, visible],
    async () => {
      const id = ++serial;
      if (!visible.value || !settings.value || !appState.value) return;
      busy.value = true;
      try {
        const responses = await Promise.all(
          SOURCE_IDS.map(async (source) => [source, await getInsights(source)] as const),
        );
        if (id !== serial || responses.some(([, value]) => value.version < version)) return;
        results.value = Object.fromEntries(responses);
        error.value = responses.some(([, value]) => !value.available);
      } catch {
        if (id === serial) {
          results.value = {};
          error.value = true;
        }
      } finally {
        if (id === serial) busy.value = false;
      }
    },
    { immediate: true },
  );
  const queryError = ref(false),
    fetching = ref(false);
  watch(
    [selectedId, days],
    () => {
      date.value = "";
      history.value = null;
    },
    { flush: "sync" },
  );
  const available = computed(() =>
    currentResult.value?.series.some((k) => identity(k) === selectedId.value)
      ? currentResult.value.version
      : -1,
  );
  watch(
    [selectedId, days, page, available, calendar, visible, invalidation, prefs],
    async () => {
      const id = ++querySerial;
      const key = selected.value;
      const valid = key && currentResult.value?.series.some((k) => identity(k) === identity(key));
      queryError.value = false;
      if (
        !key ||
        !valid ||
        available.value < version ||
        !visible.value ||
        (page.value === "overview" && !settings.value?.historyEnabled)
      ) {
        history.value = null;
        fetching.value = false;
        return;
      }
      fetching.value = true;
      try {
        const response = await queryHistory({ key, days: page.value === "history" ? days.value : 30 });
        if (id !== querySerial || response.version < version) return;
        history.value = response;
        if (!response.days.some((d) => d.date === date.value)) date.value = response.days.at(-1)?.date ?? "";
      } catch {
        if (id === querySerial) {
          history.value = null;
          queryError.value = true;
        }
      } finally {
        if (id === querySerial) fetching.value = false;
      }
    },
    { immediate: true },
  );
  function chooseSource(id: SourceId) {
    const first = series.value.find((k) => k.source === id);
    if (first) choice.value = identity(first);
  }
  const failed = computed(() => error.value || queryError.value);
  return {
    selected,
    selectedId,
    series,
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
  };
}
export type Dashboard = ReturnType<typeof useDashboard>;

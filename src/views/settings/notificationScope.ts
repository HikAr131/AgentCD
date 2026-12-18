import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch, type ComputedRef } from "vue";
import type { Insights } from "../../bridge/analytics";
import { getInsights, onHistoryChanged } from "../../bridge/commands";
import { SOURCE_IDS, type AlertScope, type SourceId } from "../../bridge/contract";
import { settings, sources } from "../../bridge/store";
import { locale, messages } from "../../i18n";
import { notificationMessages } from "../../i18n/notifications";
import { windowLabel } from "../../logic/windows";
import { forSeries, sameScope } from "./notificationRules";

type Period = NonNullable<AlertScope["period"]>;
const periodId = (p: Period) => JSON.stringify([p.kind, p.minutes]);

export function periodLabel(p: Period) {
  return windowLabel({ ...p, name: null, usedPercent: 0, resetsAtMs: null }, messages.value);
}

function availableScopes(choice: AlertScope, data: Insights | undefined) {
  const { source } = choice;
  const menu: AlertScope[] = [];
  function include(scope: AlertScope) {
    if (scope.source === source && !menu.some((other) => sameScope(scope, other))) menu.push(scope);
  }
  for (const item of data?.items ?? []) if (item.key) include(forSeries(item.key));
  for (const series of data?.series ?? []) include(forSeries(series));
  for (const entry of settings.value?.alerts.overrides ?? []) include(entry.scope);
  // Keep the selected scope explicit even when the reader stops reporting this period.
  include(choice);
  return menu;
}

export function useAlertCatalog(getSource: () => SourceId | undefined, includeHistory = false) {
  const source = computed(getSource);
  const selected = computed(() => sources.value.find((s) => s.id === source.value));
  const catalog = shallowRef<Insights>();
  const failed = ref(false);
  let revision = 0;
  let version = 0;
  let disposed = false;
  let unsubscribe: (() => void) | undefined;

  async function reload() {
    const current = ++revision;
    failed.value = false;
    const id = source.value;
    if (!id || document.hidden || disposed) return;
    try {
      const result = await getInsights(id);
      if (current !== revision || document.hidden || disposed || source.value !== id || result.version < version) return;
      version = result.version;
      catalog.value = result;
    } catch {
      if (current === revision && !disposed && !document.hidden && source.value === id) {
        catalog.value = undefined;
        failed.value = true;
      }
    }
  }

  function invalidate() {
    catalog.value = undefined;
    void reload();
  }
  const reading = computed(() => {
    const state = selected.value;
    return JSON.stringify([source.value, state?.observedMs, state?.enabled, state?.status, state?.error,
      state?.origin, state?.windows]);
  });
  watch(reading, invalidate, { immediate: true, flush: "sync" });
  onMounted(async () => {
    document.addEventListener("visibilitychange", invalidate);
    if (!includeHistory) return;
    try {
      const stop = await onHistoryChanged((event) => {
        if (event.version <= version) return;
        version = event.version;
        invalidate();
      });
      if (disposed) stop();
      else unsubscribe = stop;
    } catch {
      if (!disposed) failed.value = true;
    }
  });
  onBeforeUnmount(() => {
    disposed = true;
    document.removeEventListener("visibilitychange", invalidate);
    unsubscribe?.();
  });
  return { catalog, failed, reload };
}

export function useNotificationScope() {
  const t = computed(() => notificationMessages[locale.value]);
  const scope = shallowRef<AlertScope | null>(null);
  const source = computed(() => scope.value?.source);
  const { catalog, failed, reload } = useAlertCatalog(() => source.value, true);

  const options = computed(() => scope.value ? availableScopes(scope.value, catalog.value) : []);
  const sourceMenu = computed(() => [
    { value: "all" as const, label: t.value.allSources },
    ...SOURCE_IDS.map((value) => ({ value, label: messages.value.sources[value] })),
  ]);
  const modelKeys = computed(() =>
    [...new Set(options.value.flatMap((s) => s.modelKey === undefined ? [] : [s.modelKey]))]);
  const showModels = computed(() => modelKeys.value.some(Boolean) ||
    options.value.some((o) => o.modelKey === "" && o.period === undefined));
  const modelMenu = computed(() => [
    { value: "all", label: t.value.allModels },
    ...modelKeys.value.map((value) => ({ value, label: value || t.value.total })),
  ]);
  const modelKey = computed(() => showModels.value ? scope.value?.modelKey : "");
  const periods: ComputedRef<Period[]> = computed(() => options.value.flatMap((s) =>
    s.modelKey === modelKey.value && s.period ? [s.period] : []));
  const periodMenu = computed(() => [
    { value: "all", label: t.value.allPeriods },
    ...periods.value.map((p) => ({ value: periodId(p), label: periodLabel(p) })),
  ]);
  const period = computed(() => scope.value?.period ? periodId(scope.value.period) : "all");
  const note = computed(() => {
    const choice = scope.value;
    if (!choice) return t.value.except;
    if (!settings.value?.sources[choice.source]) return t.value.disabled;
    if (failed.value) return t.value.unavailable;
    if (!catalog.value) return t.value.onlyChosen;
    const matching = catalog.value.items.filter(({ key }) => key &&
      (choice.modelKey === undefined || key.modelKey === choice.modelKey) &&
      (!choice.period || sameScope(choice, forSeries(key))));
    if (matching.length === 0) return t.value.missing;
    if (matching.every((i) => i.resetsAtMs === null)) return t.value.noReset;
    return t.value.onlyChosen;
  });

  function selectSource(value: SourceId | "all") {
    scope.value = value === "all" ? null : { source: value };
  }

  function selectModel(value: string) {
    if (!source.value) return;
    scope.value = value === "all" ? { source: source.value } : { source: source.value, modelKey: value };
  }

  function selectPeriod(value: string) {
    if (!source.value) return;
    if (value === "all") return selectModel(showModels.value ? modelKey.value ?? "all" : "all");
    const next = periods.value.find((p) => periodId(p) === value);
    if (next) scope.value = { source: source.value, modelKey: modelKey.value, period: next };
  }

  return { t, scope, source, sourceMenu, modelMenu, showModels, period, periodMenu, note, failed,
    reload, selectSource, selectModel, selectPeriod };
}

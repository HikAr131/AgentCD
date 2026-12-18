import type {
  AlertPause, AlertRule, AlertScope, AlertSettings, Settings, SourceState,
} from "../../bridge/contract";
import type { Insights, SeriesKey } from "../../bridge/analytics";
import { isFresh, remainingPercent } from "../../logic/windows";

export const defaultRule = (): AlertRule => ({ low: [30, 20, 10, 5], before: [], reset: true });
export const isPaused = (pause: AlertPause, now: number) =>
  pause.mode === "manual" || (pause.mode === "until" && now < pause.untilMs);

export function sameScope(a: AlertScope, b: AlertScope): boolean {
  return a.source === b.source && a.modelKey === b.modelKey &&
    a.period?.kind === b.period?.kind && a.period?.minutes === b.period?.minutes;
}

export function forSeries(series: SeriesKey): AlertScope {
  const { source, modelKey, kind, minutes } = series;
  return { source, modelKey, period: { kind, minutes } };
}

type Owners = Record<keyof AlertRule, AlertScope | null>;

export function effective(alerts: AlertSettings, scope: AlertScope | null) {
  const rule = { ...alerts.defaults };
  const owners: Owners = { low: null, before: null, reset: null };
  const chain: AlertScope[] = [];
  if (scope) {
    const { source, modelKey, period } = scope;
    chain.push({ source });
    if (modelKey !== undefined) chain.push({ source, modelKey });
    if (period) chain.push(scope);
  }
  for (const layer of chain) {
    const override = alerts.overrides.find((entry) => sameScope(layer, entry.scope));
    if (!override) continue;
    Object.assign(rule, override.rule);
    for (const key of Object.keys(override.rule) as (keyof AlertRule)[]) owners[key] = layer;
  }
  return { rule, owners };
}

export function changeRule(
  alerts: AlertSettings, scope: AlertScope | null, field?: keyof AlertRule, value?: AlertRule[keyof AlertRule],
): AlertSettings {
  if (!scope) return { ...alerts, defaults: field ? { ...alerts.defaults, [field]: value } : defaultRule() };
  const other = alerts.overrides.filter((entry) => !sameScope(entry.scope, scope));
  if (field) {
    const rule = { ...alerts.overrides.find((entry) => sameScope(entry.scope, scope))?.rule };
    if (value !== undefined) Object.assign(rule, { [field]: value });
    else delete rule[field];
    if (Object.keys(rule).length) other.push({ scope, rule });
  }
  return { ...alerts, overrides: other };
}

export function sourceAlertStatus(settings: Settings, source: SourceState, now: number, catalog?: Insights) {
  if (!settings.sources[source.id] || !source.enabled) return "disabled";
  if (isPaused(settings.pause, now)) return "paused";
  if (!isFresh(source, now)) return "missing";
  const live = (catalog?.items ?? []).flatMap((item) => {
    const key = item.key;
    const window = source.windows[item.index];
    if (!key || !window || key.source !== source.id || item.observedMs !== source.observedMs ||
        key.kind !== window.kind || key.minutes !== (window.minutes ?? 0) ||
        key.modelKey.toLowerCase() !== (window.name ?? "").toLowerCase() ||
        item.usedPercent !== window.usedPercent || item.resetsAtMs !== window.resetsAtMs ||
        remainingPercent(window, now) === null) return [];
    return [{ key, window }];
  });
  if (!live.length) return "missing";
  let missingReset = false;
  const any = live.some(({ key, window }) => {
    const { rule } = effective(settings.alerts, forSeries(key));
    if (rule.low.length) return true;
    if (!rule.before.length && !rule.reset) return false;
    if (window.resetsAtMs && window.minutes) return true;
    missingReset = true;
    return false;
  });
  return any ? "active" : missingReset ? "missing" : "off";
}

interface Example {
  scope: AlertScope;
  field: keyof AlertRule;
  at: number;
  left?: number;
  signature: string;
}

export function examples(settings: Settings) {
  const events: Example[] = [];
  const five = { kind: "fiveHour", minutes: 300 } as const;
  const weekly = { kind: "sevenDay", minutes: 10_080 } as const;
  function add(scope: AlertScope, field: keyof AlertRule, from = 0, left = 0) {
    if (!settings.sources[scope.source]) return;
    const { rule, owners } = effective(settings.alerts, scope);
    const signature = JSON.stringify([owners[field], rule[field]]);
    if (field === "reset") {
      if (rule.reset) events.push({ scope, field, at: 0, signature });
      return;
    }
    const at = rule[field].filter((n) => from > n && left <= n).at(-1);
    if (at) events.push({ scope, field, at, left, signature });
  }
  add({ source: "codex", modelKey: "", period: five }, "low", 35, 8);
  add({ source: "claude", modelKey: "", period: weekly }, "low", 22, 18);
  add({ source: "antigravity", modelKey: "Gemini", period: five }, "low", 12, 4);
  add({ source: "codex", modelKey: "", period: weekly }, "before", 31, 4);
  add({ source: "antigravity", modelKey: "Claude/GPT", period: weekly }, "before", 31, 4);
  add({ source: "antigravity", modelKey: "Gemini", period: weekly }, "reset");
  const rank = { low: 0, before: 1, reset: 2 };
  return events.sort((a, b) => rank[a.field] - rank[b.field] || a.at - b.at);
}

export function stillEligible(example: Example, settings: Settings): boolean {
  const { owners, rule } = effective(settings.alerts, example.scope);
  return settings.sources[example.scope.source] &&
    JSON.stringify([owners[example.field], rule[example.field]]) === example.signature;
}

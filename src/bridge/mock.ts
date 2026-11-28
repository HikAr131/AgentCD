import {
  EVENTS,
  SETTINGS_PAGES,
  type AppState,
  type Appearance,
  type LanguagePreference,
  type QuotaWindow,
  type Settings,
  type SettingsPage,
  type SettingsPatch,
  type SourceId,
  type SourceState,
} from "./contract";
import type { MockHost } from "./host";

// Browser-only stand-in for the Rust shell. The numbers are this machine's real readings from
// 2026-11-27 (PLAN 2); every timestamp is shifted by (now - capture time) so the countdowns look
// the same whenever the mock is opened. `?state=` picks a scenario so each state can be reviewed.

export type MockScenario = "ok" | "empty" | "error" | "loading" | "exhausted";
const SCENARIOS: readonly MockScenario[] = ["ok", "empty", "error", "loading", "exhausted"];

const CAPTURED_MS = Date.UTC(2026, 10, 27, 14, 0, 0);
const HOUR = 3_600_000;
const MINUTE = 60_000;

function source(id: SourceId, patch: Partial<SourceState>): SourceState {
  return {
    id,
    enabled: true,
    status: "ok",
    running: false,
    refreshing: false,
    plan: null,
    origin: null,
    observedMs: null,
    error: null,
    windows: [],
    ...patch,
  };
}

const week = (usedPercent: number, resetsAtMs: number | null, name: string | null = null): QuotaWindow => ({
  kind: name ? "modelWeek" : "sevenDay",
  name,
  minutes: 10080,
  usedPercent,
  resetsAtMs,
});
const fiveHour = (usedPercent: number, resetsAtMs: number | null, name: string | null = null): QuotaWindow => ({
  kind: "fiveHour",
  name,
  minutes: 300,
  usedPercent,
  resetsAtMs,
});

export function scenarioState(scenario: MockScenario, capturedNow = CAPTURED_MS): AppState {
  const claudeReset = Date.parse("2026-12-03T21:00:00Z");
  const realCodex = source("codex", {
    plan: "Pro 5x",
    origin: "codexRollout",
    running: true,
    observedMs: capturedNow - 4 * MINUTE,
    windows: [week(60, 1_796_108_434_000)],
  });
  const realClaude = source("claude", {
    plan: "Ultra",
    origin: "claudeDesktopCache",
    observedMs: Date.parse("2026-11-27T13:55:00Z"),
    windows: [week(17, claudeReset), week(0, claudeReset, "Fable")],
  });
  const realAntigravity = source("antigravity", {
    plan: "Google AI Pro",
    origin: "agyReport",
    observedMs: capturedNow - MINUTE,
    windows: [
      { ...fiveHour(87.8, Date.parse("2026-11-27T15:58:20Z")), name: "Gemini" },
      { ...week(82.2, Date.parse("2026-12-03T07:04:45Z")), kind: "sevenDay", name: "Gemini" },
      { ...fiveHour(0, null), name: "Claude/GPT" },
      { ...week(50, Date.parse("2026-12-03T15:25:24Z")), kind: "sevenDay", name: "Claude/GPT" },
    ],
  });
  const sources: Record<MockScenario, SourceState[]> = {
    ok: [realCodex, realClaude, realAntigravity],
    empty: [
      source("codex", { status: "noData", origin: "codexRollout" }),
      source("claude", { status: "noData" }),
      source("antigravity", { status: "notInstalled" }),
    ],
    error: [
      source("codex", { status: "error", error: { kind: "app", code: "codex-rollout-format" } }),
      source("claude", {
        status: "error",
        error: { kind: "environment", code: "claude-cache-unreadable" },
      }),
      source("antigravity", {
        status: "error",
        error: { kind: "unknown", code: "agy-output-unrecognized" },
      }),
    ],
    loading: [
      source("codex", { status: "loading", refreshing: true }),
      source("claude", { status: "loading", refreshing: true }),
      source("antigravity", { status: "loading", refreshing: true }),
    ],
    exhausted: [
      { ...realCodex, windows: [week(100, capturedNow + 2 * 24 * HOUR + 3 * HOUR)] },
      {
        ...realClaude,
        observedMs: capturedNow - 3 * HOUR - 12 * MINUTE,
        windows: [
          fiveHour(100, capturedNow + 2 * HOUR + 13 * MINUTE),
          week(64, claudeReset),
          week(9, claudeReset, "Fable"),
        ],
      },
      realAntigravity,
    ],
  };
  return { sources: sources[scenario], updatedMs: capturedNow };
}

/** Moves every absolute time by `offset` so relative countdowns stay as captured. */
export function shiftState(state: AppState, offset: number): AppState {
  const move = (value: number | null) => (value === null ? null : value + offset);
  return {
    updatedMs: state.updatedMs + offset,
    sources: state.sources.map((item) => ({
      ...item,
      observedMs: move(item.observedMs),
      windows: item.windows.map((window) => ({ ...window, resetsAtMs: move(window.resetsAtMs) })),
    })),
  };
}

function pick<T extends string>(value: string | null, allowed: readonly T[], fallback: T): T {
  return value && (allowed as readonly string[]).includes(value) ? (value as T) : fallback;
}

export function createMockHost(search: string): MockHost {
  const params = new URLSearchParams(search);
  const scenario = pick(params.get("state"), SCENARIOS, "ok");
  let state = shiftState(scenarioState(scenario), Date.now() - CAPTURED_MS);
  let settings: Settings = {
    schemaVersion: 1,
    appearance: pick<Appearance>(params.get("appearance"), ["system", "light", "dark"], "system"),
    language: pick<LanguagePreference>(params.get("lang"), ["system", "zh-CN", "en"], "system"),
    launchAtLogin: true,
    orbVisible: true,
    taskbarVisible: true,
    resetStyle: "weekday",
    sources: { codex: true, claude: true, antigravity: true },
    notifyReset: true,
    notifyLow: true,
    lowThreshold: 20,
  };
  const listeners = new Map<string, Set<(payload: unknown) => void>>();
  const emit = (event: string, payload?: unknown) =>
    listeners.get(event)?.forEach((handler) => handler(payload));
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  const publishState = (next: AppState) => {
    state = next;
    emit(EVENTS.state, state);
  };

  async function runRefresh(target?: SourceId) {
    if (scenario === "loading") return;
    const ids = new Set<SourceId>(target ? [target] : ["codex", "claude", "antigravity"]);
    publishState({
      ...state,
      sources: state.sources.map((item) =>
        ids.has(item.id) && item.enabled ? { ...item, refreshing: true } : item,
      ),
    });
    await wait(1200);
    publishState({
      updatedMs: Date.now(),
      sources: state.sources.map((item) =>
        ids.has(item.id) ? { ...item, refreshing: false } : item,
      ),
    });
  }

  function applyPatch(patch: SettingsPatch) {
    settings = {
      ...settings,
      ...patch,
      sources: { ...settings.sources, ...(patch.sources ?? {}) },
      schemaVersion: 1,
    };
    if (patch.sources)
      publishState({
        ...state,
        sources: state.sources.map((item) => ({ ...item, enabled: settings.sources[item.id] })),
      });
    emit(EVENTS.settings, settings);
    return settings;
  }

  function navigate(target: string, page?: SettingsPage) {
    const next = new URLSearchParams(window.location.search);
    next.set("view", target);
    if (page) next.set("page", page);
    else next.delete("page");
    if (next.get("view") === params.get("view")) {
      if (page) emit(EVENTS.navigate, { page });
      return;
    }
    window.location.search = next.toString();
  }

  const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
    state_get: () => state,
    settings_get: () => settings,
    settings_patch: (args) => applyPatch(args.patch as SettingsPatch),
    refresh: (args) => {
      void runRefresh(args.source as SourceId | undefined);
    },
    window_show: (args) =>
      navigate(String(args.target), pick(args.page as string, SETTINGS_PAGES, "general")),
    panel_hide: () => undefined,
    panel_fit: (args) => emit("mock://panel-fit", args.height),
    orb_fit: () => undefined,
    orb_menu: () => undefined,
    external_open: () => undefined,
    logs_open: () => wait(300),
    diagnostics_save: async () => {
      await wait(900);
      const stamp = new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "");
      const fileName = `AgentCD-diagnostics-${stamp}.zip`;
      return { path: `Desktop/${fileName}`, fileName };
    },
    diagnostics_reveal: () => wait(200),
    data_reset: () => wait(900),
    app_info: () => ({ version: __APP_VERSION__ }),
    app_quit: () => undefined,
  };

  if (params.get("view") === "panel" || !params.get("view"))
    setTimeout(() => emit(EVENTS.panelShown), 60);

  return {
    async invoke(command, args = {}) {
      const handler = handlers[command];
      if (!handler) throw { kind: "app", code: `mock-unknown-command:${command}` };
      return handler(args);
    },
    listen(event, handler) {
      const set = listeners.get(event) ?? new Set();
      set.add(handler);
      listeners.set(event, set);
      return () => set.delete(handler);
    },
  };
}

import {
  EVENTS,
  SETTINGS_PAGES,
  UPDATE_ERRORS,
  type AppState,
  type Appearance,
  type LanguagePreference,
  type QuotaWindow,
  type Settings,
  type Destination,
  type SettingsPatch,
  type SourceId,
  type SourceState,
  type UpdateError,
  type UpdateStatus,
} from "./contract";
import type { MockHost } from "./host";
import { localDate, shareKind, type Usage } from "../views/share/report";

// Browser-only stand-in for the Rust shell. The numbers are this machine's real readings from
// 2026-11-27 (PLAN 2); every timestamp is shifted by (now - capture time) so the countdowns look
// the same whenever the mock is opened. `?state=` picks a scenario so each state can be reviewed.
// `projected`: Claude Desktop's plan history alone (2026-12-18), its weekly reset projected.

export type MockScenario = "ok" | "empty" | "error" | "loading" | "exhausted" | "projected";
const SCENARIOS: readonly MockScenario[] = ["ok", "empty", "error", "loading", "exhausted", "projected"];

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
const fiveHour = (
  usedPercent: number,
  resetsAtMs: number | null,
  name: string | null = null,
): QuotaWindow => ({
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
    projected: [
      realCodex,
      {
        ...realClaude,
        observedMs: capturedNow - 19 * MINUTE,
        windows: [{ ...week(2, capturedNow + 6 * 24 * HOUR + 5 * HOUR + 35 * MINUTE), resetEstimated: true }],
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

// `?update=` picks the auto-update scenario (PLAN 4.4) for the About row and `?view=update`:
// idle | uptodate | checking | check-available (idle; the next manual check finds 0.0.2) |
// available | long-notes | download-mode | downloading | installing | cancelled |
// error-<code> (an install that failed, the update still on offer) |
// check-error-<code> (idle; the next manual check fails with <code>).
export const MOCK_NEXT_VERSION = "0.0.2";
export const MOCK_NOTES = [
  "面板里每个额度的重置时间改用你选的写法。",
  "托盘图标在高分屏上更清晰。",
  "修复悬浮窗偶尔停在屏幕外的问题。",
];
export const MOCK_LONG_NOTES = [
  ...MOCK_NOTES,
  "Antigravity 的方案名称在 IDE 关闭后仍会保留。",
  "设置窗的侧栏在 150% 缩放下不再截字。",
  "诊断包里多记一行 WebView2 的版本。",
  "英文界面的重置时间改用 12 小时制。",
];

interface UpdateScenario {
  initial: UpdateStatus;
  /** What a manual check ends in. */
  check: UpdateStatus;
  /** An install that fails after the download phase, with this code. */
  installError: UpdateError | null;
}

export function updateScenario(name: string | null, current = __APP_VERSION__): UpdateScenario {
  const base: UpdateStatus = {
    state: "idle",
    current,
    version: null,
    notes: [],
    mode: "install",
    error: null,
    cancelled: false,
  };
  const offer: UpdateStatus = { ...base, state: "available", version: MOCK_NEXT_VERSION, notes: MOCK_NOTES };
  const upToDate: UpdateStatus = { ...base, state: "upToDate" };
  const plain = (initial: UpdateStatus, check: UpdateStatus = initial): UpdateScenario => ({
    initial,
    check,
    installError: null,
  });
  const value = name ?? "idle";
  const checkError = /^check-error-(\w+)$/.exec(value);
  if (checkError) {
    const code = pick<UpdateError>(checkError[1], UPDATE_ERRORS, "unknown");
    return plain(base, { ...base, state: "error", error: code });
  }
  const installError = /^error-(\w+)$/.exec(value);
  if (installError) {
    const code = pick<UpdateError>(installError[1], UPDATE_ERRORS, "unknown");
    return { initial: { ...offer, state: "error", error: code }, check: offer, installError: code };
  }
  switch (value) {
    case "uptodate":
      return plain(upToDate);
    case "checking":
      return plain({ ...base, state: "checking" }, upToDate);
    case "check-available":
      return plain(base, offer);
    case "available":
      return plain(offer);
    case "long-notes":
      return plain({ ...offer, notes: MOCK_LONG_NOTES });
    case "download-mode":
      return plain({ ...offer, mode: "download" });
    case "downloading":
      return plain({ ...offer, state: "downloading" }, offer);
    case "installing":
      return plain({ ...offer, state: "installing" }, offer);
    case "cancelled":
      return plain({ ...offer, cancelled: true });
    default:
      return plain(base, upToDate);
  }
}

export function createMockHost(search: string): MockHost {
  const params = new URLSearchParams(search);
  const scenario = pick(params.get("state"), SCENARIOS, "ok");
  let state = shiftState(scenarioState(scenario), Date.now() - CAPTURED_MS);
  let settings: Settings = {
    schemaVersion: 2,
    appearance: pick<Appearance>(params.get("appearance"), ["system", "light", "dark"], "system"),
    language: pick<LanguagePreference>(params.get("lang"), ["system", "zh-CN", "en"], "zh-CN"),
    launchAtLogin: true,
    orbVisible: true,
    taskbarVisible: true,
    resetStyle: "weekday",
    sources: { codex: true, claude: true, antigravity: true },
    orbMode: "always",
    edgeAutoHide: false,
    historyEnabled: false,
    historyDays: 30,
    alerts: { defaults: { low: [30, 20, 10, 5], before: [], reset: true }, overrides: [] },
    pause: { mode: "off" },
    lowThreshold: 20,
    promptedVersion: null,
  };
  const updates = updateScenario(params.get("update"));
  let update = updates.initial;
  settings.promptedVersion = update.version;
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
      sources: state.sources.map((item) => (ids.has(item.id) ? { ...item, refreshing: false } : item)),
    });
  }

  const publishUpdate = (next: UpdateStatus) => {
    update = next;
    emit(EVENTS.update, update);
    return update;
  };
  let abortInstall: (() => void) | null = null;
  /** Resolves false when the download is cancelled first. */
  const phase = (ms: number) =>
    new Promise<boolean>((resolve) => {
      const timer = setTimeout(() => {
        abortInstall = null;
        resolve(true);
      }, ms);
      abortInstall = () => {
        clearTimeout(timer);
        abortInstall = null;
        resolve(false);
      };
    });

  async function runCheck() {
    if (update.state === "downloading" || update.state === "installing")
      return publishUpdate({ ...update, state: "error", error: "busy" });
    publishUpdate({ ...update, state: "checking", error: null, cancelled: false });
    await wait(700);
    return publishUpdate(updates.check);
  }

  async function runInstall() {
    if (!update.version) return update;
    if (update.mode === "download") {
      await wait(300);
      return publishUpdate({ ...update, state: "available", error: null, cancelled: false });
    }
    publishUpdate({ ...update, state: "downloading", error: null, cancelled: false });
    if (!(await phase(2400))) return update;
    if (updates.installError)
      return publishUpdate({ ...update, state: "error", error: updates.installError });
    publishUpdate({ ...update, state: "installing" });
    await wait(1800);
    // A real install restarts AgentCD here; the preview goes back to the offer.
    return publishUpdate({ ...update, state: "available" });
  }

  function cancelInstall() {
    if (update.state !== "downloading") return false;
    abortInstall?.();
    publishUpdate({ ...update, state: "available", cancelled: true });
    return true;
  }

  function applyPatch(patch: SettingsPatch) {
    settings = {
      ...settings,
      ...patch,
      sources: { ...settings.sources, ...(patch.sources ?? {}) },
      schemaVersion: 2,
      promptedVersion: settings.promptedVersion,
    };
    if (patch.sources)
      publishState({
        ...state,
        sources: state.sources.map((item) => ({ ...item, enabled: settings.sources[item.id] })),
      });
    emit(EVENTS.settings, settings);
    return settings;
  }

  function navigate(target: string, page?: Destination) {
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
      navigate(
        String(args.target),
        args.target === "settings" ? (shareKind(String(args.page)) ? args.page as Destination : pick(args.page as string, SETTINGS_PAGES, "overview")) : undefined,
      ),
    panel_hide: () => undefined,
    panel_fit: (args) => emit("mock://panel-fit", args.height),
    orb_fit: () => undefined,
    orb_menu: () => undefined,
    share_menu: () => navigate("settings", "share-day"),
    share_preview: () => undefined,
    share_usage: ({ since }) => {
      if (scenario === "error") throw new Error("scanFailed");
      const rows: Usage[] = [];
      if (scenario === "ok") {
        for (let i = 0; i < 43; i++) {
          const day = new Date();
          day.setDate(day.getDate() - i);
          const date = localDate(day);
          if ((i % 7) > 4) continue;
          const sources = ["codex", "claudeCode", "claudeDesktop", "antigravity"] as const;
          for (const [j, source] of sources.entries()) {
            if (!settings.sources[source === "claudeCode" || source === "claudeDesktop" ? "claude" : source]) continue;
            const scale = (1 + i % 4) * [0.31, 1, 0.96, 0.12][j];
            rows.push({ source, date, model: ["GPT-5.4", "Claude Opus 4.6", "Claude Opus 5.5", "Gemini 4 Neon"][j],
              input: Math.round(845120 * scale), output: Math.round(41200 * scale),
              measuredOutput: Math.round(20100 * scale), measuredMs: Math.round(354000 * scale),
              requests: Math.round(68 * scale), cost: (source === "claudeDesktop" ? 3.15 : 2.65) * scale });
          }
        }
      }
      return { rows: rows.filter(r => !since || r.date >= String(since)), partial: false, older: rows.some(r => r.date < String(since ?? "")) };
    },
    orb_interaction: () => undefined,
    insights_get: ({ source }) => ({
      version: 0,
      available: true,
      incompatible: false,
      series: [],
      items: (state.sources.find((s) => s.id === source)?.windows ?? []).map((w, index) => ({
        index,
        key: { source, kind: w.kind, minutes: w.minutes ?? 0, modelKey: w.name ?? "" },
        usedPercent: w.usedPercent,
        resetsAtMs: w.resetsAtMs,
        observedMs: state.sources.find((s) => s.id === source)?.observedMs,
        evenPercent: null,
        ratio: null,
        allowance: null,
        perDay: false,
        reason: null,
        forecast: {
          status: "unknown",
          reason: settings.historyEnabled ? "insufficient" : "historyOff",
          samples: 0,
          spanMs: 0,
          ratePerHour: null,
          exhaustedMs: null,
          adjusted: false,
        },
      })),
    }),
    history_query: () => ({
      version: 0,
      retainedDays: settings.historyDays,
      points: [],
      days: [],
      selected: null,
      unassigned: 0,
      habits: { days: 0, hours: [] },
    }),
    history_clear: () => ({ version: 0, deleted: 0 }),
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
    update_status: () => update,
    update_check: () => runCheck(),
    update_install: () => runInstall(),
    update_cancel: () => cancelInstall(),
    update_fit: (args) => emit("mock://update-fit", args.height),
  };

  if (params.get("view") === "panel" || !params.get("view")) setTimeout(() => emit(EVENTS.panelShown), 60);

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

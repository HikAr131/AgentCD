// Front-end / back-end contract, PLAN 4.3. JSON is camelCase on both sides.

export type SourceId = "codex" | "claude" | "antigravity";
export const SOURCE_IDS: readonly SourceId[] = ["codex", "claude", "antigravity"];

export type WindowKind = "fiveHour" | "sevenDay" | "modelWeek" | "other";

export interface QuotaWindow {
  kind: WindowKind;
  name: string | null;
  minutes: number | null;
  usedPercent: number;
  resetsAtMs: number | null;
  /** The reset was projected from an earlier one rather than read (PLAN 4.1); absent when read. */
  resetEstimated?: boolean;
}

export type SourceStatus = "ok" | "loading" | "notInstalled" | "noData" | "error";
export type SourceOrigin =
  | "codexRollout"
  | "claudeDesktopCache"
  | "claudeCodeCache"
  | "agyReport"
  | "agyServer";
export type ErrorKind = "app" | "environment" | "unknown";

export interface SourceError {
  kind: ErrorKind;
  code: string;
}

export interface SourceState {
  id: SourceId;
  enabled: boolean;
  status: SourceStatus;
  running: boolean;
  refreshing: boolean;
  plan: string | null;
  origin: SourceOrigin | null;
  observedMs: number | null;
  error: SourceError | null;
  windows: QuotaWindow[];
}

export interface AppState {
  sources: SourceState[];
  updatedMs: number;
}

export type Appearance = "system" | "light" | "dark";
export type LanguagePreference = "system" | "zh-CN" | "en";
export type LowThreshold = 10 | 20 | 30;
export type OrbMode = "always" | "foreground";
export type HistoryDays = import("./analytics").HistoryDays;
export type AlertPause = { mode: "off" } | { mode: "manual" } | { mode: "until"; untilMs: number };
export type AlertLead = 30 | 15 | 5;

export interface AlertRule {
  low: number[];
  before: AlertLead[];
  reset: boolean;
}

export interface AlertScope {
  source: SourceId;
  /** Omitted for a whole source. Empty string for an unnamed total. */
  modelKey?: string;
  period?: { kind: WindowKind; minutes: number };
}

export interface AlertSettings {
  defaults: AlertRule;
  overrides: { scope: AlertScope; rule: Partial<AlertRule> }[];
}
/** How a reset more than a day away is written: weekday (周五) or date (1月10日). */
export type ResetStyle = "weekday" | "date";
export const LOW_THRESHOLDS: readonly LowThreshold[] = [10, 20, 30];

export interface Settings {
  schemaVersion: 2;
  appearance: Appearance;
  language: LanguagePreference;
  launchAtLogin: boolean;
  orbVisible: boolean;
  orbMode: OrbMode;
  edgeAutoHide: boolean;
  /** The readout inside the Windows taskbar. */
  taskbarVisible: boolean;
  resetStyle: ResetStyle;
  sources: Record<SourceId, boolean>;
  historyEnabled: boolean;
  historyDays: HistoryDays;
  alerts: AlertSettings;
  pause: AlertPause;
  lowThreshold: LowThreshold;
  /** The last version the update window opened for on its own (PLAN 4.4). Read-only. */
  promptedVersion: string | null;
}

export type SettingsPatch = Partial<Omit<Settings, "schemaVersion" | "sources" | "promptedVersion">> & {
  sources?: Partial<Record<SourceId, boolean>>;
};

export const SETTINGS_PAGES = [
  "overview", "history", "habits", "notifications", "sources", "general", "about",
] as const;
export type SettingsPage = (typeof SETTINGS_PAGES)[number];
export type Destination = SettingsPage | `share-${import("../views/share/report").Kind}`;

export type ExternalLinkId =
  | "douyin"
  | "bilibili"
  | "xiaohongshu"
  | "issues"
  | "repo"
  | "agent-speed"
  | "releases";

export type WindowTarget = "panel" | "settings" | "update";

// Auto-update, PLAN 4.4.
export type UpdateState =
  | "idle"
  | "checking"
  | "upToDate"
  | "available"
  | "downloading"
  | "installing"
  | "error";
export const UPDATE_STATES: readonly UpdateState[] = [
  "idle",
  "checking",
  "upToDate",
  "available",
  "downloading",
  "installing",
  "error",
];
export type UpdateError =
  | "network"
  | "manifest"
  | "signature"
  | "download"
  | "verify"
  | "replace"
  | "busy"
  | "unknown";
export const UPDATE_ERRORS: readonly UpdateError[] = [
  "network",
  "manifest",
  "signature",
  "download",
  "verify",
  "replace",
  "busy",
  "unknown",
];
/** install: Windows replaces itself; download: macOS opens the release page. */
export type UpdateMode = "install" | "download";

export interface UpdateStatus {
  state: UpdateState;
  current: string;
  /** Kept through downloading / installing / error once an update was found. */
  version: string | null;
  notes: string[];
  mode: UpdateMode;
  /** Only after a manual check or a failed install; a failed automatic check leaves it null. */
  error: UpdateError | null;
  /** The last download was cancelled by the user (the state is back to available). */
  cancelled: boolean;
}

/** What `diagnostics_save` hands back: the saved package, so the UI can name it. */
export interface SavedDiagnostics {
  path: string;
  fileName: string;
}

/** `app_info`. Only `version` is relied on; the rest is optional detail. */
export interface AppInfo {
  version: string;
  platform?: "windows" | "macos" | "linux";
  dataDir?: string;
}

export const EVENTS = {
  state: "agentcd://state",
  settings: "agentcd://settings",
  navigate: "agentcd://navigate",
  panelShown: "agentcd://panel-shown",
  update: "agentcd://update",
} as const;

export interface NavigatePayload {
  page: Destination;
}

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
/** How a reset more than a day away is written: weekday (周五) or date (1月10日). */
export type ResetStyle = "weekday" | "date";
export const LOW_THRESHOLDS: readonly LowThreshold[] = [10, 20, 30];

export interface Settings {
  schemaVersion: 1;
  appearance: Appearance;
  language: LanguagePreference;
  launchAtLogin: boolean;
  orbVisible: boolean;
  /** The readout inside the Windows taskbar. */
  taskbarVisible: boolean;
  resetStyle: ResetStyle;
  sources: Record<SourceId, boolean>;
  notifyReset: boolean;
  notifyLow: boolean;
  lowThreshold: LowThreshold;
}

export type SettingsPatch = Partial<Omit<Settings, "schemaVersion" | "sources">> & {
  sources?: Partial<Record<SourceId, boolean>>;
};

export type SettingsPage = "general" | "sources" | "about";
export const SETTINGS_PAGES: readonly SettingsPage[] = ["general", "sources", "about"];

export type ExternalLinkId =
  | "douyin"
  | "bilibili"
  | "xiaohongshu"
  | "issues"
  | "repo"
  | "agent-speed";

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
} as const;

export interface NavigatePayload {
  page: SettingsPage;
}

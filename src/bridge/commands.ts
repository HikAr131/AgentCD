import { call, subscribe } from "./host";
import type {
  ClearTarget,
  Cleared,
  HistoryChanged,
  HistoryQuery,
  HistoryResult,
  Insights,
} from "./analytics";

export const getInsights = (source: SourceId) => call<Insights>("insights_get", { source });
export const queryHistory = (query: HistoryQuery) => call<HistoryResult>("history_query", { query });
export const clearHistory = (target: ClearTarget) => call<Cleared>("history_clear", { target });
export const onHistoryChanged = (handler: (event: HistoryChanged) => void) =>
  subscribe("agentcd://history-changed", handler);
export const orbInteraction = (
  action: "ready" | "press" | "drag" | "release" | "cancel" | "focus" | "blur",
) => call<void>("orb_interaction", { action });
import {
  EVENTS,
  type AppInfo,
  type AppState,
  type ExternalLinkId,
  type NavigatePayload,
  type SavedDiagnostics,
  type Settings,
  type Destination,
  type SettingsPatch,
  type SourceId,
  type UpdateStatus,
  type WindowTarget,
} from "./contract";

// Typed wrappers for every command and event in PLAN 4.3. Tauri maps camelCase argument keys
// to the Rust parameter names.

export const getState = () => call<AppState>("state_get");
export const refresh = (source?: SourceId) => call<void>("refresh", source ? { source } : {});
export const getSettings = () => call<Settings>("settings_get");
export const patchSettings = (patch: SettingsPatch) => call<Settings>("settings_patch", { patch });
export const showWindow = (target: WindowTarget, page?: Destination) =>
  call<void>("window_show", page ? { target, page } : { target });
export const hidePanel = () => call<void>("panel_hide");
export const fitPanel = (height: number) => call<void>("panel_fit", { height });
export const fitOrb = (width: number, height: number) => call<void>("orb_fit", { width, height });
export const showOrbMenu = () => call<void>("orb_menu");
export const showShareMenu = () => call<void>("share_menu");
export const openExternal = (id: ExternalLinkId) => call<void>("external_open", { id });
export const openLogs = () => call<void>("logs_open");
export const saveDiagnostics = (note: string) => call<SavedDiagnostics>("diagnostics_save", { note });
export const revealDiagnostics = () => call<void>("diagnostics_reveal");
export const resetData = () => call<void>("data_reset");
export const getAppInfo = () => call<AppInfo>("app_info");
export const quitApp = () => call<void>("app_quit");

// Auto-update (PLAN 4.4). Check and install resolve with the status they ended in; a successful
// Windows install never resolves because the process exits.
export const getUpdateStatus = () => call<UpdateStatus>("update_status");
export const checkForUpdate = () => call<UpdateStatus | null>("update_check");
export const installUpdate = () => call<UpdateStatus | null>("update_install");
export const cancelUpdate = () => call<boolean>("update_cancel");
export const fitUpdate = (height: number) => call<void>("update_fit", { height });

export const onState = (handler: (state: AppState) => void) => subscribe(EVENTS.state, handler);
export const onSettings = (handler: (settings: Settings) => void) => subscribe(EVENTS.settings, handler);
export const onNavigate = (handler: (payload: NavigatePayload) => void) =>
  subscribe(EVENTS.navigate, handler);
export const onPanelShown = (handler: () => void) => subscribe(EVENTS.panelShown, handler);
export const onUpdate = (handler: (status: UpdateStatus) => void) => subscribe(EVENTS.update, handler);

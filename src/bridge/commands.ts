import { call, subscribe } from "./host";
import {
  EVENTS,
  type AppInfo,
  type AppState,
  type ExternalLinkId,
  type NavigatePayload,
  type SavedDiagnostics,
  type Settings,
  type SettingsPage,
  type SettingsPatch,
  type SourceId,
} from "./contract";

// Typed wrappers for every command and event in PLAN 4.3. Tauri maps camelCase argument keys
// to the Rust parameter names.

export const getState = () => call<AppState>("state_get");
export const refresh = (source?: SourceId) =>
  call<void>("refresh", source ? { source } : {});
export const getSettings = () => call<Settings>("settings_get");
export const patchSettings = (patch: SettingsPatch) => call<Settings>("settings_patch", { patch });
export const showWindow = (target: "panel" | "settings", page?: SettingsPage) =>
  call<void>("window_show", page ? { target, page } : { target });
export const hidePanel = () => call<void>("panel_hide");
export const fitPanel = (height: number) => call<void>("panel_fit", { height });
export const fitOrb = (width: number, height: number) => call<void>("orb_fit", { width, height });
export const showOrbMenu = () => call<void>("orb_menu");
export const openExternal = (id: ExternalLinkId) => call<void>("external_open", { id });
export const openLogs = () => call<void>("logs_open");
export const saveDiagnostics = (note: string) =>
  call<SavedDiagnostics>("diagnostics_save", { note });
export const revealDiagnostics = () => call<void>("diagnostics_reveal");
export const resetData = () => call<void>("data_reset");
export const getAppInfo = () => call<AppInfo>("app_info");
export const quitApp = () => call<void>("app_quit");

export const onState = (handler: (state: AppState) => void) => subscribe(EVENTS.state, handler);
export const onSettings = (handler: (settings: Settings) => void) =>
  subscribe(EVENTS.settings, handler);
export const onNavigate = (handler: (payload: NavigatePayload) => void) =>
  subscribe(EVENTS.navigate, handler);
export const onPanelShown = (handler: () => void) => subscribe(EVENTS.panelShown, handler);

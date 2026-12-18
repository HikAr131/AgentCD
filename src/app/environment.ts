import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { watch } from "vue";
import { SETTINGS_PAGES, type Appearance, type SettingsPage } from "../bridge/contract";
import { nativeHost } from "../bridge/host";
import { settings } from "../bridge/store";
import { languagePreference } from "../i18n";

export type View = "panel" | "orb" | "settings";
const VIEWS: readonly View[] = ["panel", "orb", "settings"];

/** The window label decides the view; a plain browser uses ?view=. */
export function resolveView(): View {
  let label: string | null = null;
  if (nativeHost) {
    try {
      label = getCurrentWebviewWindow().label;
    } catch {
      label = null;
    }
  } else label = new URLSearchParams(window.location.search).get("view");
  return VIEWS.includes(label as View) ? (label as View) : "panel";
}

/** First settings page for a browser preview (?page=); the shell sends navigate events instead. */
export function initialSettingsPage(): SettingsPage {
  const page = new URLSearchParams(window.location.search).get("page");
  return SETTINGS_PAGES.includes(page as SettingsPage) ? (page as SettingsPage) : "overview";
}

export const isMac = typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || navigator.userAgent);

/**
 * The shell themes each window natively, which drives prefers-color-scheme before the first
 * frame. Pinning [data-theme] here as well keeps every window right if the native theme lags.
 */
export function applyAppearance(value: Appearance | undefined) {
  const root = document.documentElement;
  if (value === "light" || value === "dark") root.dataset.theme = value;
  else delete root.dataset.theme;
}

export function bindPreferences() {
  return watch(
    settings,
    (next) => {
      applyAppearance(next?.appearance);
      languagePreference.value = next?.language ?? "zh-CN";
    },
    { immediate: true },
  );
}

export const currentWindow = {
  toggleMaximize: () => (nativeHost ? getCurrentWindow().toggleMaximize() : Promise.resolve()),
  minimize: () => (nativeHost ? getCurrentWindow().minimize() : Promise.resolve()),
  close: () => (nativeHost ? getCurrentWindow().close() : Promise.resolve()),
  startDragging: () => (nativeHost ? getCurrentWindow().startDragging() : Promise.resolve()),
};

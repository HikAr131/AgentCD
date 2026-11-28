import "./styles/fonts.css";
import "./styles/tokens.css";
import "./styles/base.css";
import "./views/update/window.css";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { createApp, defineAsyncComponent, h, type Component } from "vue";
import { installDesktopBehavior } from "./app/desktop-behavior";
import { bindPreferences, resolveView, type View } from "./app/environment";
import { showWindow } from "./bridge/commands";
import { nativeHost } from "./bridge/host";
import { bindDocumentLanguage } from "./i18n";

// One page, four windows: the window label picks the view (?view= in a plain browser).
type AppView = View | "update";

function isUpdateWindow(): boolean {
  if (!nativeHost) return new URLSearchParams(window.location.search).get("view") === "update";
  try {
    return getCurrentWebviewWindow().label === "update";
  } catch {
    return false;
  }
}

const view: AppView = isUpdateWindow() ? "update" : resolveView();
document.documentElement.dataset.view = nativeHost ? view : "preview";

installDesktopBehavior({
  production: import.meta.env.PROD,
  openSettings: () => {
    if (view !== "settings") void showWindow("settings").catch(() => undefined);
  },
});
bindPreferences();
bindDocumentLanguage();

const loaders: Record<AppView, () => Promise<{ default: Component }>> = {
  panel: () => import("./views/panel/PanelView.vue"),
  orb: () => import("./views/orb/OrbView.vue"),
  settings: () => import("./views/settings/SettingsView.vue"),
  update: () => import("./views/update/UpdateView.vue"),
};
const root = defineAsyncComponent(loaders[view]);

if (nativeHost) {
  createApp(root).mount("#app");
} else if (view === "update") {
  const { default: UpdatePreview } = await import("./views/update/UpdatePreview.vue");
  createApp({ render: () => h(UpdatePreview, { component: root }) }).mount("#app");
} else {
  const { default: PreviewStage } = await import("./app/PreviewStage.vue");
  createApp({ render: () => h(PreviewStage, { view, component: root }) }).mount("#app");
}

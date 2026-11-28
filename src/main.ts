import "./styles/fonts.css";
import "./styles/tokens.css";
import "./styles/base.css";
import { createApp, defineAsyncComponent, h, type Component } from "vue";
import { installDesktopBehavior } from "./app/desktop-behavior";
import { bindPreferences, resolveView, type View } from "./app/environment";
import { showWindow } from "./bridge/commands";
import { nativeHost } from "./bridge/host";
import { bindDocumentLanguage } from "./i18n";

// One page, three windows: the window label picks the view (?view= in a plain browser).
const view = resolveView();
document.documentElement.dataset.view = nativeHost ? view : "preview";

installDesktopBehavior({
  production: import.meta.env.PROD,
  openSettings: () => {
    if (view !== "settings") void showWindow("settings").catch(() => undefined);
  },
});
bindPreferences();
bindDocumentLanguage();

const loaders: Record<View, () => Promise<{ default: Component }>> = {
  panel: () => import("./views/panel/PanelView.vue"),
  orb: () => import("./views/orb/OrbView.vue"),
  settings: () => import("./views/settings/SettingsView.vue"),
};
const root = defineAsyncComponent(loaders[view]);

if (nativeHost) {
  createApp(root).mount("#app");
} else {
  const { default: PreviewStage } = await import("./app/PreviewStage.vue");
  createApp({ render: () => h(PreviewStage, { view, component: root }) }).mount("#app");
}

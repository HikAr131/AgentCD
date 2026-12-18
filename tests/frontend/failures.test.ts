import { afterEach, describe, expect, it, vi } from "vitest";
import type { Settings, SourceState } from "../../src/bridge/contract";
import { dictionary } from "../../src/i18n";
import { failureText, statusLine } from "../../src/logic/sources";

const zh = dictionary("zh-CN");

const settingsBase: Settings = {
  schemaVersion: 2,
  appearance: "system",
  language: "system",
  launchAtLogin: false,
  orbVisible: true,
  taskbarVisible: true,
  resetStyle: "weekday",
  sources: { codex: true, claude: true, antigravity: true },
  orbMode: "always",
  edgeAutoHide: false,
  historyEnabled: false,
  historyDays: 30,
  alerts: { defaults: {low:[30,20,10,5], before:[],reset:true}, overrides:[] },
  pause: {mode:"off"},
  lowThreshold: 20,
  promptedVersion: null,
};

describe("failure copy", () => {
  it("gives codes with a user-side check their own sentence", () => {
    const text = failureText(zh.failure.settings, { kind: "environment", code: "saveFailed" }, zh);
    expect(text).toContain("设置没有保存。");
    expect(text).toContain("磁盘");
    expect(failureText("x", { kind: "environment", code: "autostartFailed" }, zh)).toContain("启动项");
  });

  it("asks for the diagnostic package when the cause is unknown", () => {
    expect(failureText("诊断包没有保存。", { kind: "unknown", code: "buildFailed" }, zh)).toContain("反馈问题");
  });

  it("explains an outdated agy instead of blaming AgentCD", () => {
    const source: SourceState = {
      id: "antigravity",
      enabled: true,
      status: "error",
      running: false,
      refreshing: false,
      plan: null,
      origin: null,
      observedMs: null,
      error: { kind: "app", code: "unsupported" },
      windows: [],
    };
    const line = statusLine(source, zh);
    expect(line?.text).toContain("更新到最新版");
    expect(line?.reportable).toBe(false);
  });
});

describe("updateSettings", () => {
  afterEach(() => {
    vi.resetModules();
    vi.doUnmock("../../src/bridge/commands");
  });

  it("reads the settings back after a refusal instead of undoing another saved change", async () => {
    let saved = { ...settingsBase };
    let refuseAppearance: (reason: unknown) => void = () => undefined;
    vi.doMock("../../src/bridge/commands", () => ({
      patchSettings: (patch: Partial<Settings>) =>
        "appearance" in patch
          ? new Promise((_, reject) => (refuseAppearance = reject))
          : Promise.resolve((saved = { ...saved, ...patch })),
      getSettings: () => Promise.resolve(saved),
    }));
    const store = await import("../../src/bridge/store");
    store.settings.value = { ...settingsBase };
    const slow = store.updateSettings({ appearance: "dark" }).catch(() => "refused");
    await store.updateSettings({ orbVisible: false });
    refuseAppearance("saveFailed");
    expect(await slow).toBe("refused");
    expect(store.settings.value?.orbVisible).toBe(false);
    expect(store.settings.value?.appearance).toBe("system");
  });
});

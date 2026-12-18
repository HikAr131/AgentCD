import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { resetMock } from "../../src/bridge/host";
import * as commands from "../../src/bridge/commands";
import { appState, connect, disconnect, settings, sources, updateSettings } from "../../src/bridge/store";
import { languagePreference } from "../../src/i18n";
import { currentToast, dismissToast } from "../../src/ui/toast";
import NotificationsPage from "../../src/views/settings/NotificationsPage.vue";
import SourcesPage from "../../src/views/settings/SourcesPage.vue";
import {
  changeRule, defaultRule, effective, examples, sourceAlertStatus,
} from "../../src/views/settings/notificationRules";

let page: VueWrapper;

async function click(text: string) {
  const button = page.findAll("button").find((el) => el.text() === text || el.attributes("aria-label") === text);
  if (!button) throw new Error("No matching button " + text);
  await button.trigger("click");
  await flushPromises();
}

async function choose(index: number, text: string) {
  await page.findAll(".ui-select__trigger")[index].trigger("click");
  const option = page.findAll('[role="option"]').find((el) => el.text() === text);
  if (!option) throw new Error("Missing option " + text);
  await option.trigger("click");
  await flushPromises();
}

beforeEach(async () => {
  languagePreference.value = "zh-CN";
  resetMock();
  await connect();
  page = mount(NotificationsPage, { attachTo: document.body });
  await flushPromises();
});

afterEach(() => {
  page.unmount();
  disconnect();
  dismissToast();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("quota notification settings", () => {
  it("does not report configured alerts for an unknown model or trust an older reply", async () => {
    const original = commands.getInsights;
    const result = await original("antigravity");
    const rejected = { ...result, items: result.items.map((item) => ({ ...item, key: null })) };
    const source = sources.value.find((s) => s.id === "antigravity")!;
    const unknown = { ...source, windows: source.windows.map((w) => ({ ...w, name: "Gemini 4 Neon" })) };
    let acceptOld!: (value: typeof result) => void;
    const old = new Promise<typeof result>((resolve) => { acceptOld = resolve; });
    let count = 0;
    vi.spyOn(commands, "getInsights").mockImplementation((id) => id !== "antigravity" ? original(id)
      : ++count === 1 ? old : Promise.resolve(rejected));
    page.unmount();
    page = mount(SourcesPage);
    await flushPromises();
    appState.value = { ...appState.value!, sources: sources.value.map((s) => s.id === source.id ? unknown : s) };
    await flushPromises();
    acceptOld(result);
    await flushPromises();
    const row = page.findAll(".ui-row").find((row) => row.text().includes("Antigravity"))!;
    expect(row.text()).not.toContain("提醒已配置");
    expect(row.text()).toContain("缺少周期信息");
    expect(count).toBe(2);
  });

  it("queries visible notification and source pages only, dropping responses from before hiding", async () => {
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    document.dispatchEvent(new Event("visibilitychange"));
    const result = await commands.getInsights("antigravity");
    let finish!: (value: typeof result) => void;
    const get = vi.spyOn(commands, "getInsights")
      .mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }))
      .mockResolvedValueOnce({ ...result, items: [], series: [] });
    const visibility = async (value: boolean) => {
      hidden.mockReturnValue(value);
      document.dispatchEvent(new Event("visibilitychange"));
      await flushPromises();
    };
    await choose(1, "Antigravity");
    expect(get).not.toHaveBeenCalled();
    await visibility(false);
    expect(get).toHaveBeenCalledTimes(1);
    await visibility(true);
    await visibility(false);
    finish(result);
    await flushPromises();
    expect(get).toHaveBeenCalledTimes(2);
    expect(page.findAll(".ui-select__trigger")).toHaveLength(2);
    await visibility(true);
    page.unmount();
    page = mount(SourcesPage);
    await flushPromises();
    expect(get).toHaveBeenCalledTimes(2);
    await visibility(false);
    expect(get).toHaveBeenCalledTimes(5);
    await visibility(true);
    await updateSettings({ sources: { codex: false } });
    await flushPromises();
    expect(get).toHaveBeenCalledTimes(5);
  });

  it("validates and sorts chips, preserves the toggle levels and isolates visual warnings", async () => {
    await click("添加");
    const input = page.get("input");
    expect(document.activeElement).toBe(input.element);
    await input.setValue("20");
    await input.trigger("keydown", { key: "Enter" });
    expect(currentToast.value?.message).toBe("已有这个提醒。");
    await input.setValue("0.5");
    await input.trigger("keydown", { key: "Enter" });
    expect(currentToast.value?.message).toContain("1 到 99");
    await input.setValue("18");
    await input.trigger("keydown", { key: "Enter" });
    await flushPromises();
    expect(settings.value?.alerts.defaults.low).toEqual([30, 20, 18, 10, 5]);
    await click("移除 20%");
    await click("额度不足时提醒");
    expect(settings.value?.alerts.defaults.low).toEqual([]);
    await click("额度不足时提醒");
    expect(settings.value?.alerts.defaults.low).toEqual([30, 18, 10, 5]);
    expect(settings.value?.lowThreshold).toBe(20);
    await click("恢复默认设置");
    expect(settings.value?.alerts.defaults).toEqual(defaultRule());
    await click("添加");
    await page.get("input").trigger("keydown", { key: "Escape" });
    expect(page.find("input").exists()).toBe(false);
    expect(document.activeElement?.textContent).toContain("添加");
  });

  it("edits source, group and period overrides independently using backend options", async () => {
    await choose(1, "Antigravity");
    await click("额度恢复时通知");
    await choose(2, "Gemini");
    await click("15 分钟");
    await choose(3, "5 小时");
    await click("额度不足时提醒");
    const scope = { source: "antigravity", modelKey: "Gemini", period: { kind: "fiveHour", minutes: 300 } } as const;
    const current = () => effective(settings.value!.alerts, scope).rule;
    expect(current()).toEqual({ low: [], before: [15], reset: false });
    expect(page.text()).toContain("继承自Gemini");
    expect(page.text()).toContain("继承自Antigravity");
    await click("恢复继承 · 额度不足时提醒");
    expect(current().low).toEqual(defaultRule().low);
    await click("单独设置 · 重置前提醒");
    await click("30 分钟");
    expect(current().before).toEqual([30, 15]);
    await click("全部恢复继承");
    expect(current().before).toEqual([15]);
    await choose(1, "Codex");
    await choose(2, "每周");
    await click("5 分钟");
    expect(settings.value!.alerts.overrides.some((o) => o.scope.source === "codex" &&
      o.scope.modelKey === "" && o.scope.period?.kind === "sevenDay")).toBe(true);
  });

  it("supports English, a timed pause, manual resumption and automatic expiration", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    languagePreference.value = "en";
    await flushPromises();
    await choose(0, "Custom");
    await page.get("input").setValue("0");
    await click("Pause Alerts");
    expect(currentToast.value?.message).toContain("whole minutes");
    await page.get("input").setValue("2");
    const start = Date.now();
    await click("Pause Alerts");
    expect(settings.value?.pause).toEqual({ mode: "until", untilMs: start + 120000 });
    await vi.advanceTimersByTimeAsync(120001);
    expect(page.text()).toContain("Pause Alerts");
    await choose(0, "Until I resume");
    await click("Pause Alerts");
    expect(settings.value?.pause).toEqual({ mode: "manual" });
    await click("Test Alerts");
    expect(page.text()).toContain("Test skipped");
    await click("Resume Now");
    expect(settings.value?.pause.mode).toBe("off");
  });

  it("groups previews for three seconds, cancels only the affected scope and never replays", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    await click("测试提醒");
    expect(page.text()).toContain("正在合并");
    await vi.advanceTimersByTimeAsync(2000);
    await updateSettings({ sources: { codex: false } });
    await vi.advanceTimersByTimeAsync(1000);
    expect(page.text()).toContain("剩余 4%（5% 提醒）");
    expect(page.text()).not.toContain("剩余 8%");
    await click("测试提醒");
    await click("暂停通知");
    await click("立即恢复");
    await vi.advanceTimersByTimeAsync(5000);
    expect(page.text()).not.toContain("剩余 4%");
  });

  it("distinguishes disabled, unavailable, paused and explicitly silent sources", async () => {
    const source = sources.value[0];
    const base = settings.value!;
    const data = await commands.getInsights(source.id);
    expect(sourceAlertStatus(base, source, Date.now(), data)).toBe("active");
    expect(sourceAlertStatus(base, { ...source, windows: [] }, Date.now(), data)).toBe("missing");
    expect(sourceAlertStatus(base, { ...source, observedMs: Date.now() - 3_600_001 }, Date.now(), data)).toBe("missing");
    expect(sourceAlertStatus(base, { ...source,
      windows: source.windows.map((w) => ({ ...w, resetsAtMs: Date.now() })),
    }, Date.now(), data)).toBe("missing");
    const alerts = changeRule(changeRule(base.alerts, { source: source.id }, "low", []), { source: source.id }, "reset", false);
    expect(sourceAlertStatus({ ...base, alerts }, source, Date.now(), data)).toBe("off");
    await updateSettings({ pause: { mode: "manual" } });
    expect(sourceAlertStatus(settings.value!, source, Date.now())).toBe("paused");
    await updateSettings({ sources: { [source.id]: false } });
    expect(sourceAlertStatus(settings.value!, source, Date.now())).toBe("disabled");
    expect(examples(settings.value!).some((e) => e.scope.source === source.id)).toBe(false);
  });
});

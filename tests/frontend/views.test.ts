import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { nextTick } from "vue";
import { resetMock } from "../../src/bridge/host";
import { appState, disconnect } from "../../src/bridge/store";
import { languagePreference } from "../../src/i18n";
import OrbView from "../../src/views/orb/OrbView.vue";
import PanelView from "../../src/views/panel/PanelView.vue";
import SettingsView from "../../src/views/settings/SettingsView.vue";

// Smoke mounts of the three views against the browser mock (?state= picks the scenario).

beforeAll(async () => {
  await import("../../src/bridge/mock");
  languagePreference.value = "zh-CN";
  if (!("ResizeObserver" in globalThis))
    (globalThis as Record<string, unknown>).ResizeObserver = class {
      observe() {}
      disconnect() {}
    };
});

async function mountWith<T>(component: T, search: string) {
  window.history.replaceState({}, "", `/${search}`);
  resetMock();
  disconnect();
  const wrapper = mount(component as never, { attachTo: document.body });
  await vi.waitFor(() => {
    if (!appState.value) throw new Error("state not loaded yet");
  });
  await flushPromises();
  await nextTick();
  return wrapper;
}

let mounted: { unmount(): void } | null = null;
afterEach(() => {
  mounted?.unmount();
  mounted = null;
  disconnect();
});

describe("panel", () => {
  it("shows every source with one bar per quota window", async () => {
    const wrapper = await mountWith(PanelView, "?view=panel");
    mounted = wrapper;
    const names = wrapper.findAll(".source__name").map((node) => node.text());
    expect(names).toEqual(["Codex", "Claude", "Antigravity"]);
    const bars = wrapper.findAll('[role="progressbar"]');
    expect(bars).toHaveLength(7);
    expect(bars[0].attributes("aria-valuenow")).toBe("40");
    expect(wrapper.text()).toContain("Pro 5x");
    expect(wrapper.text()).toContain("Ultra");
    expect(wrapper.text()).toContain("Google AI Pro");
    expect(wrapper.text()).toContain("Fable · 每周");
    expect(wrapper.text()).toContain("Gemini · 5 小时");
    expect(wrapper.text()).toContain("1 小时 58 分钟后重置");
    expect(wrapper.findAll(".quota.is-low")).toHaveLength(2);
    expect(wrapper.find('[role="switch"]').attributes("aria-checked")).toBe("true");
  });

  it("labels the last Claude observation without presenting it as a live quota on failure", async () => {
    const wrapper = await mountWith(PanelView, "?view=panel");
    mounted = wrapper;
    const state = appState.value!;
    const claude = state.sources.find((source) => source.id === "claude")!;
    const error = { kind: "environment" as const, code: "claude-cache-unreadable" };
    appState.value = { ...state, sources: [{ ...claude, error }] };
    await nextTick();
    expect(wrapper.get("p.source__age").text()).toContain("最后成功读取");
    expect(wrapper.get(".source__status").text()).toContain("这是系统的问题");
    expect(wrapper.find('[role="progressbar"]').exists()).toBe(false);
    appState.value = { ...state, sources: [{ ...claude, error, observedMs: 1 }] };
    await nextTick();
    expect(wrapper.find("p.source__age").exists()).toBe(false);
  });

  it("explains each failure and offers feedback only for unknown ones", async () => {
    const wrapper = await mountWith(PanelView, "?view=panel&state=error");
    mounted = wrapper;
    const text = wrapper.text();
    expect(text).toContain("这是 AgentCD 的问题");
    expect(text).toContain("这是系统的问题，不是 AgentCD 的问题");
    expect(text).toContain("暂时判断不出原因");
    expect(wrapper.findAll(".source__report")).toHaveLength(1);
  });

  it("says what to do next when there is nothing yet", async () => {
    const wrapper = await mountWith(PanelView, "?view=panel&state=empty");
    mounted = wrapper;
    expect(wrapper.text()).toContain("在 Codex 里发一条消息后就会出现");
    expect(wrapper.text()).toContain("没有检测到 Antigravity");
    expect(wrapper.findAll('[role="progressbar"]')).toHaveLength(0);
  });

  it("lets a used-up window speak through its countdown and shows stale data age", async () => {
    const wrapper = await mountWith(PanelView, "?view=panel&state=exhausted");
    mounted = wrapper;
    expect(wrapper.findAll(".quota.is-empty")).toHaveLength(1);
    expect(wrapper.text()).toContain("数据已过期");
    expect(wrapper.text()).toContain("3 小时前的数据");
  });
});

describe("orb", () => {
  it("draws one ring per source with the tightest window", async () => {
    const wrapper = await mountWith(OrbView, "?view=orb");
    mounted = wrapper;
    const rings = wrapper.findAll('[role="progressbar"]');
    expect(rings.map((ring) => ring.attributes("aria-valuenow"))).toEqual(["40", "83", "12"]);
    expect(wrapper.findAll(".gauge.is-low")).toHaveLength(1);
    expect(wrapper.find(".gauge.is-low .gauge__reset").text()).toBe("1h");
  });

  it("moves the countdown inside a used-up ring", async () => {
    const wrapper = await mountWith(OrbView, "?view=orb&state=exhausted");
    mounted = wrapper;
    const empty = wrapper.findAll(".gauge.is-empty");
    expect(empty).toHaveLength(1);
    expect(empty[0].find(".gauge__centre").text()).not.toBe("0%");
    expect(empty[0].find(".gauge__reset").text()).toBe("已用完");
  });

  it("keeps a placeholder when no source has quota", async () => {
    const wrapper = await mountWith(OrbView, "?view=orb&state=empty");
    mounted = wrapper;
    expect(wrapper.find(".orb__placeholder").text()).toBe("暂无额度");
  });
});

describe("settings", () => {
  it("opens on 额度总览 and keeps general controls available", async () => {
    const wrapper = await mountWith(SettingsView, "?view=settings");
    mounted = wrapper;
    expect(wrapper.find(".heading h1").text()).toBe("额度总览");
    expect(wrapper.findAll(".metric")).toHaveLength(7);
    await wrapper.get('[data-nav="general"]').trigger("click");
    expect(wrapper.find(".heading h1").text()).toBe("通用");
    expect(wrapper.findAll('[role="switch"]')).toHaveLength(6);
    expect(wrapper.findAll('[role="radio"]').map((radio) => radio.text())).toEqual([
      "跟随系统",
      "浅色",
      "深色",
      "星期",
      "日期",
      "7 天",
      "14 天",
      "30 天",
    ]);
    expect(wrapper.text()).toContain("在任务栏显示额度");
    expect(wrapper.text()).toContain("低额度警示颜色");
  });

  it("switches pages from the sidebar and lists the sources", async () => {
    const wrapper = await mountWith(SettingsView, "?view=settings");
    mounted = wrapper;
    await wrapper.find('[data-nav="sources"]').trigger("click");
    await nextTick();
    expect(wrapper.find(".heading h1").text()).toBe("额度来源");
    expect(wrapper.text()).toContain("读取 Codex 留在本机的记录");
    expect(wrapper.text()).toContain("运行 agy 自带的用量命令，不消耗额度");
    expect(wrapper.text()).toContain("不读取账号密码或登录凭证");
  });

  it("shows the About blocks without donation or other-product entries, and the disclaimer sub-page", async () => {
    const wrapper = await mountWith(SettingsView, "?view=settings&page=about");
    mounted = wrapper;
    const text = wrapper.text();
    for (const expected of [
      "版本 ",
      "HikAr131/AgentCD",
      "给个 Star",
      "提建议与反馈",
      "打开日志文件夹",
      "导出诊断包",
      "清除本机数据并退出",
      "如有建议或反馈，欢迎通过以下平台或者到 GitHub Issues 告诉我。",
      "抖音",
      "B站",
      "小红书",
      "免责声明",
    ])
      expect(text).toContain(expected);
    for (const absent of ["请我喝杯咖啡", "1U", "免费公开分享", "免费给大家使用"])
      expect(text).not.toContain(absent);
    const disclaimer = wrapper.findAll("button").find((button) => button.text().startsWith("免责声明"));
    await disclaimer!.trigger("click");
    await nextTick();
    expect(wrapper.find(".heading h1").text()).toBe("免责声明");
    expect(wrapper.text()).toContain("第三方组件");
    expect(wrapper.text()).toContain("Resource Han Rounded");
  });

  it("requires a description before saving diagnostics", async () => {
    const wrapper = await mountWith(SettingsView, "?view=settings");
    mounted = wrapper;
    const feedback = wrapper.findAll(".nav-item").find((item) => item.text() === "反馈问题");
    await feedback!.trigger("click");
    await flushPromises();
    const save = () => wrapper.findAll("button").find((button) => button.text() === "保存诊断包");
    expect(save()?.attributes("disabled")).toBeDefined();
    await wrapper.find("textarea").setValue("悬浮窗拖不动");
    expect(save()?.attributes("disabled")).toBeUndefined();
  });
});

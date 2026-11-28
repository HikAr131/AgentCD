import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeAll, describe, expect, it, vi, type MockInstance } from "vitest";
import { nextTick } from "vue";
import { currentWindow } from "../../src/app/environment";
import type { UpdateError, UpdateStatus } from "../../src/bridge/contract";
import { loadMock, resetMock } from "../../src/bridge/host";
import { disconnect } from "../../src/bridge/store";
import { rejectionCode, sanitizeStatus } from "../../src/bridge/update";
import { dictionary, languagePreference } from "../../src/i18n";
import SettingsView from "../../src/views/settings/SettingsView.vue";
import UpdateView from "../../src/views/update/UpdateView.vue";
import { aboutLine, displayVersion, updatePhase, visibleNotes } from "../../src/views/update/update-copy";

// The update prompt window and the About row against the browser mock (?update= picks the scenario).

const zh = dictionary("zh-CN");
const CURRENT = __APP_VERSION__;

beforeAll(async () => {
  await import("../../src/bridge/mock");
  languagePreference.value = "zh-CN";
  if (!("ResizeObserver" in globalThis))
    (globalThis as Record<string, unknown>).ResizeObserver = class {
      observe() {}
      disconnect() {}
    };
});

type Invoke = MockInstance<(command: string, args?: Record<string, unknown>) => Promise<unknown>>;
let mounted: VueWrapper | null = null;

afterEach(() => {
  mounted?.unmount();
  mounted = null;
  disconnect();
  vi.restoreAllMocks();
  localStorage.clear();
});

/** Fresh mock for `search`, with window_show answered in place instead of navigating. */
async function prepare(search: string): Promise<Invoke> {
  window.history.replaceState({}, "", `/${search}`);
  resetMock();
  disconnect();
  const host = await loadMock();
  const original = host.invoke.bind(host);
  return vi
    .spyOn(host, "invoke")
    .mockImplementation((command, args) => (command === "window_show" ? Promise.resolve(undefined) : original(command, args)));
}

async function mountUpdate(scenario: string) {
  const invoke = await prepare(`?view=update&update=${scenario}`);
  const close = vi.spyOn(currentWindow, "close").mockResolvedValue(undefined);
  const wrapper = mount(UpdateView, { attachTo: document.body });
  mounted = wrapper;
  await vi.waitFor(() => {
    if (!wrapper.find(".update__content").exists()) throw new Error("not ready");
  });
  await flushPromises();
  return { wrapper, invoke, close };
}

const actions = (wrapper: VueWrapper) => wrapper.findAll(".update__actions button").map((button) => button.text());
const called = (invoke: Invoke, command: string) => invoke.mock.calls.filter(([name]) => name === command);
const key = (name: string, target: EventTarget = document) =>
  target.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));

describe("update window", () => {
  it("offers the new version with its notes, the install footnote and two buttons", async () => {
    const { wrapper } = await mountUpdate("available");
    expect(wrapper.find(".update__title").text()).toBe("有新版本 v0.0.2");
    expect(wrapper.find(".update__lead").text()).toBe(`当前是 v${CURRENT}，之后也可以在「关于」里随时更新。`);
    expect(wrapper.find(".update__notes-title").text()).toBe("这次更新");
    expect(wrapper.findAll(".update__list li")).toHaveLength(3);
    expect(wrapper.find(".update__more").exists()).toBe(false);
    expect(wrapper.find(".update__foot").text()).toBe("更新会下载并校验新版，然后重新启动；没成功会自动换回旧版。");
    expect(actions(wrapper)).toEqual(["稍后再说", "立即更新"]);
    expect(wrapper.find('[role="progressbar"]').exists()).toBe(false);
    expect(wrapper.find('[role="dialog"]').attributes("aria-labelledby")).toContain("-title");
  });

  it("shows at most five notes and links the rest to the release page", async () => {
    const { wrapper, invoke } = await mountUpdate("long-notes");
    expect(wrapper.findAll(".update__list li")).toHaveLength(5);
    const more = wrapper.find(".update__more");
    expect(more.text()).toBe("查看完整说明");
    await more.trigger("click");
    await flushPromises();
    expect(called(invoke, "external_open")).toEqual([["external_open", { id: "releases" }]]);
  });

  it("opens the download page in download mode and then closes", async () => {
    const { wrapper, invoke, close } = await mountUpdate("download-mode");
    expect(wrapper.find(".update__foot").text()).toBe("会在浏览器打开下载页。");
    expect(actions(wrapper)).toEqual(["稍后再说", "去下载"]);
    await wrapper.find('[data-action="primary"]').trigger("click");
    expect(called(invoke, "update_install")).toHaveLength(1);
    expect(wrapper.find('[role="progressbar"]').exists()).toBe(false);
    await vi.waitFor(() => expect(close).toHaveBeenCalledTimes(1), { timeout: 2000 });
  });

  it("downloads with a progress bar and 取消下载, then says the download was cancelled", async () => {
    const { wrapper, invoke, close } = await mountUpdate("downloading");
    const primary = wrapper.find('[data-action="primary"]');
    expect(primary.text()).toBe("正在下载…");
    expect(primary.attributes("disabled")).toBeDefined();
    expect(actions(wrapper)).toEqual(["取消下载", "正在下载…"]);
    expect(wrapper.find('[role="progressbar"]').attributes("aria-label")).toBe("正在下载…");

    key("Escape");
    key("Enter");
    await flushPromises();
    expect(close).not.toHaveBeenCalled();
    expect(called(invoke, "update_install")).toHaveLength(0);

    await wrapper.find('[data-action="cancel"]').trigger("click");
    await flushPromises();
    expect(called(invoke, "update_cancel")).toHaveLength(1);
    expect(wrapper.find(".update__foot").text()).toBe("已取消下载，之后可以随时更新。");
    expect(actions(wrapper)).toEqual(["稍后再说", "立即更新"]);
    expect(wrapper.find('[role="progressbar"]').exists()).toBe(false);
  });

  it("shows 正在重新启动… alone while installing", async () => {
    const { wrapper, close } = await mountUpdate("installing");
    expect(actions(wrapper)).toEqual(["正在重新启动…"]);
    expect(wrapper.find('[role="progressbar"]').exists()).toBe(true);
    key("Escape");
    expect(close).not.toHaveBeenCalled();
  });

  it("starts downloading at once when 立即更新 is pressed", async () => {
    const { wrapper, invoke } = await mountUpdate("available");
    await wrapper.find('[data-action="primary"]').trigger("click");
    await nextTick();
    expect(called(invoke, "update_install")).toHaveLength(1);
    expect(actions(wrapper)).toEqual(["取消下载", "正在下载…"]);
  });

  it("closes on Esc and installs on Enter", async () => {
    const first = await mountUpdate("available");
    key("Escape");
    expect(first.close).toHaveBeenCalledTimes(1);
    first.wrapper.unmount();
    mounted = null;

    const second = await mountUpdate("available");
    key("Enter");
    await nextTick();
    expect(called(second.invoke, "update_install")).toHaveLength(1);
  });

  it("leaves Enter to a focused secondary button", async () => {
    const { wrapper, invoke } = await mountUpdate("available");
    const later = wrapper.find('[data-action="later"]').element as HTMLButtonElement;
    later.focus();
    key("Enter", later);
    await nextTick();
    expect(called(invoke, "update_install")).toHaveLength(0);
  });

  it("closes on 稍后再说", async () => {
    const { wrapper, close } = await mountUpdate("available");
    await wrapper.find('[data-action="later"]').trigger("click");
    expect(close).toHaveBeenCalledTimes(1);
  });

  it("reports the content height to update_fit", async () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ height: 235.4 } as DOMRect);
    const { invoke } = await mountUpdate("available");
    expect(called(invoke, "update_fit")).toEqual([["update_fit", { height: 236 }]]);
  });

  const expectations: Record<UpdateError, { includes: string[]; reportable: boolean }> = {
    network: { includes: ["连不上 GitHub", "网络的问题，不是 AgentCD 的问题", "代理"], reportable: false },
    download: { includes: ["没有下载完", "网络的问题，不是 AgentCD 的问题", "代理"], reportable: false },
    replace: { includes: ["系统的问题，不是 AgentCD 的问题", "只读", "占用"], reportable: false },
    manifest: { includes: ["已停止更新，没有改动任何文件。"], reportable: false },
    signature: { includes: ["签名", "已停止更新，没有改动任何文件。"], reportable: false },
    verify: { includes: ["校验", "已停止更新，没有改动任何文件。"], reportable: false },
    busy: { includes: ["已经有一项更新在进行"], reportable: false },
    unknown: { includes: ["暂时判断不出原因"], reportable: true },
  };

  for (const [code, expected] of Object.entries(expectations) as [UpdateError, (typeof expectations)[UpdateError]][])
    it(`explains a failed install (${code}) in place and lets the user retry`, async () => {
      const { wrapper } = await mountUpdate(`error-${code}`);
      const alert = wrapper.find('[role="alert"]');
      expect(alert.text()).toContain(zh.update.errors[code]);
      for (const part of expected.includes) expect(alert.text()).toContain(part);
      expect(wrapper.find(".update__report").exists()).toBe(expected.reportable);
      expect(wrapper.find(".update__foot").exists()).toBe(false);
      expect(actions(wrapper)).toEqual(["稍后再说", "立即更新"]);
    });

  it("sends an unexplained failure to 反馈问题 in Settings with the error attached", async () => {
    const { wrapper, invoke } = await mountUpdate("error-unknown");
    await wrapper.find(".update__report").trigger("click");
    await flushPromises();
    expect(called(invoke, "window_show")).toEqual([["window_show", { target: "settings" }]]);
    expect(localStorage.getItem("agentcd.feedback-request")).toContain("update:unknown");
  });
});

async function mountAbout(scenario: string) {
  const invoke = await prepare(`?view=settings&page=about&update=${scenario}`);
  const wrapper = mount(SettingsView, { attachTo: document.body });
  mounted = wrapper;
  await vi.waitFor(() => {
    if (!wrapper.find('[data-row="update"]').exists()) throw new Error("not ready");
  });
  await flushPromises();
  await nextTick();
  return { wrapper, invoke };
}

const row = (wrapper: VueWrapper) => wrapper.find('[data-row="update"]');
const dot = (wrapper: VueWrapper) => wrapper.find('[data-nav="about"] .nav-item__dot');

describe("About update row", () => {
  it("names the running version and checks on request", async () => {
    const { wrapper, invoke } = await mountAbout("idle");
    expect(row(wrapper).find(".ui-row__title").text()).toBe("软件更新");
    expect(row(wrapper).find(".ui-row__subtitle").exists()).toBe(false);
    expect(dot(wrapper).exists()).toBe(false);
    await row(wrapper).find('[data-action="update-check"]').trigger("click");
    await nextTick();
    expect(row(wrapper).text()).toContain("正在检查…");
    expect(row(wrapper).find('[data-action="update-check"]').attributes("aria-busy")).toBe("true");
    await vi.waitFor(() => expect(row(wrapper).text()).toContain("已是最新版本"), { timeout: 2000 });
    expect(called(invoke, "update_check")).toHaveLength(1);
    expect(called(invoke, "window_show")).toHaveLength(0);
  });

  it("shows 已是最新版本 after an earlier check", async () => {
    const { wrapper } = await mountAbout("uptodate");
    expect(row(wrapper).find(".ui-row__subtitle").text()).toBe("已是最新版本");
    expect(row(wrapper).find('[data-action="update-check"]').text()).toBe("检查更新");
  });

  it("turns into 立即更新 when a manual check finds a version (the shell opens the prompt)", async () => {
    const { wrapper, invoke } = await mountAbout("check-available");
    await row(wrapper).find('[data-action="update-check"]').trigger("click");
    await vi.waitFor(() => expect(row(wrapper).find(".ui-row__subtitle").text()).toBe("有新版本 v0.0.2"), {
      timeout: 2000,
    });
    expect(row(wrapper).find('[data-action="update-open"]').text()).toBe("立即更新");
    expect(dot(wrapper).exists()).toBe(true);
    expect(called(invoke, "window_show")).toHaveLength(0);
  });

  it("keeps an available update one click away, with a dot on 关于", async () => {
    const { wrapper, invoke } = await mountAbout("available");
    expect(row(wrapper).find(".ui-row__subtitle").text()).toBe("有新版本 v0.0.2");
    const button = row(wrapper).find('[data-action="update-open"]');
    expect(button.text()).toBe("立即更新");
    expect(dot(wrapper).exists()).toBe(true);
    expect(wrapper.find('[data-nav="about"]').text()).toContain("有新版本");
    await button.trigger("click");
    await flushPromises();
    expect(called(invoke, "window_show")).toEqual([["window_show", { target: "update" }]]);
    expect(called(invoke, "update_install")).toHaveLength(0);
  });

  it("says 去下载 in download mode", async () => {
    const { wrapper } = await mountAbout("download-mode");
    expect(row(wrapper).find('[data-action="update-open"]').text()).toBe("去下载");
  });

  it("shows the running download and keeps the dot", async () => {
    const { wrapper } = await mountAbout("downloading");
    const button = row(wrapper).find('[data-action="update-open"]');
    expect(button.text()).toBe("正在下载…");
    expect(button.attributes("aria-busy")).toBe("true");
    expect(dot(wrapper).exists()).toBe(true);
  });

  it("writes a failed manual check into the status line", async () => {
    const { wrapper } = await mountAbout("check-error-network");
    await row(wrapper).find('[data-action="update-check"]').trigger("click");
    await vi.waitFor(() => expect(row(wrapper).text()).toContain("连不上 GitHub"), { timeout: 2000 });
    expect(row(wrapper).find(".update-line.is-error").exists()).toBe(true);
    expect(row(wrapper).find(".update-report").exists()).toBe(false);
    expect(dot(wrapper).exists()).toBe(false);
  });

  it("offers 反馈问题… for an unexplained check failure and prefills the dialog", async () => {
    const { wrapper } = await mountAbout("check-error-unknown");
    await row(wrapper).find('[data-action="update-check"]').trigger("click");
    await vi.waitFor(() => expect(row(wrapper).find(".update-report").exists()).toBe(true), { timeout: 2000 });
    await row(wrapper).find(".update-report").trigger("click");
    await flushPromises();
    expect((wrapper.find("textarea").element as HTMLTextAreaElement).value).toContain("update:unknown");
  });
});

describe("update copy", () => {
  it("strips list markers and keeps five notes", () => {
    expect(visibleNotes(["- 一", "* 二", "• 三", "", "  ", "四", "五"])).toEqual({ shown: ["一", "二", "三", "四", "五"], more: false });
    expect(visibleNotes(["1", "2", "3", "4", "5", "6"]).more).toBe(true);
    expect(visibleNotes(["1", "2", "3", "4", "5", "6"]).shown).toHaveLength(5);
  });

  it("reads versions with or without a leading v", () => {
    expect(displayVersion("v0.0.2")).toBe("0.0.2");
    expect(displayVersion(" 0.1.0 ")).toBe("0.1.0");
    expect(displayVersion("vNext")).toBe("vNext");
  });

  const status = (patch: Partial<UpdateStatus>): UpdateStatus => ({
    state: "available",
    current: "0.0.1",
    version: "0.0.2",
    notes: [],
    mode: "install",
    error: null,
    cancelled: false,
    ...patch,
  });

  it("treats the click before the first event as downloading, except in download mode", () => {
    expect(updatePhase(status({}), true)).toBe("downloading");
    expect(updatePhase(status({ mode: "download" }), true)).toBe("idle");
    expect(updatePhase(status({ state: "installing" }), false)).toBe("installing");
    expect(updatePhase(status({}), false)).toBe("idle");
  });

  it("stays quiet before a check and after a failed automatic check", () => {
    expect(aboutLine(status({ state: "idle", version: null }), false, zh)).toBeNull();
    expect(aboutLine(status({ state: "error", version: null, error: null }), false, zh)).toBeNull();
    expect(aboutLine(null, true, zh)?.text).toBe("正在检查…");
    expect(aboutLine(status({ state: "error", error: "verify" }), false, zh)?.tone).toBe("error");
  });

  it("accepts only well-formed statuses from the shell", () => {
    expect(sanitizeStatus(null)).toBeNull();
    expect(sanitizeStatus({ state: "nope", current: "0.0.1" })).toBeNull();
    expect(sanitizeStatus({ state: "available", current: 1 })).toBeNull();
    expect(
      sanitizeStatus({ state: "error", current: "0.0.1", version: "", notes: ["a", 3], mode: "x", error: "weird" }),
    ).toEqual({
      state: "error",
      current: "0.0.1",
      version: null,
      notes: ["a"],
      mode: "install",
      error: "unknown",
      cancelled: false,
    });
  });

  it("keeps update codes from rejected commands and calls the rest unknown", () => {
    expect(rejectionCode("busy")).toBe("busy");
    expect(rejectionCode({ kind: "environment", code: "network" })).toBe("network");
    expect(rejectionCode("helperFailed")).toBe("unknown");
    expect(rejectionCode(undefined)).toBe("unknown");
  });

  it("has English copy for every update string", () => {
    const en = dictionary("en");
    expect(en.update.title).toBe("Version {version} Is Available");
    expect(en.update.later).toBe("Later");
    expect(en.update.install).toBe("Update Now");
    expect(en.update.download).toBe("Download");
    expect(en.update.check).toBe("Check for Updates");
    expect(en.update.upToDate).toBe("AgentCD is up to date");
    expect(en.update.checking).toBe("Checking…");
    for (const code of Object.keys(zh.update.errors)) expect(en.update.errors[code as UpdateError]).toBeTruthy();
  });
});

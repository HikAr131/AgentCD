import { mount, flushPromises, type VueWrapper } from "@vue/test-utils";
import { it, expect, beforeEach, afterEach, vi } from "vitest";
import { nextTick } from "vue";
import * as commands from "../../src/bridge/commands";
import { resetMock } from "../../src/bridge/host";
import { appState, connect, disconnect, now, settings } from "../../src/bridge/store";
import type { Insight, HistoryResult, HistoryChanged } from "../../src/bridge/analytics";
import type { QuotaWindow } from "../../src/bridge/contract";
import { languagePreference } from "../../src/i18n";
import AnalyticsPage from "../../src/views/settings/AnalyticsPage.vue";
import fixture from "../fixtures/quota-window.json";

const item = fixture.insight as Insight;
const origin = fixture.insight.observedMs;
function history(): HistoryResult {
  const day = fixture.day;
  const empty = {
    ...day,
    delta: null,
    samples: 0,
    reason: "noSamples" as const,
    lastMs: null,
    firstMs: null,
    coveredMs: 0,
  };
  const days = [
    { ...empty, date: "2025-12-29" },
    { ...empty, date: "2025-12-30", samples: 1, reason: "singleSample" as const },
    { ...day, date: "2025-12-31", delta: 0 },
    day,
  ];
  return {
    version: 1,
    retainedDays: 7,
    days,
    selected: null,
    habits: { days: 1, hours: [] },
    unassigned: 4,
    points: fixture.used.map((v, i) => ({
      observedMs: origin - (2 - i) * fixture.intervalMs,
      remaining: 100 - v,
      resetsAtMs: item.resetsAtMs,
      periodAnchorMs: item.resetsAtMs,
      breakBefore: !i,
      newPeriod: false,
      correction: false,
    })),
  };
}
let wrapper: VueWrapper;
let changed: (value: HistoryChanged) => void;
let revision = 1;
beforeEach(async () => {
  languagePreference.value = "zh-CN";
  resetMock();
  await connect();
  now.value = origin;
  const source = appState.value!.sources[0];
  appState.value = {
    updatedMs: origin,
    sources: [{ ...source, observedMs: origin, windows: [fixture.window as QuotaWindow] }],
  };
  settings.value = { ...settings.value!, historyEnabled: true };
  revision = 1;
  vi.spyOn(commands, "getInsights").mockImplementation(async (source) => ({
    available: true,
    incompatible: false,
    version: revision,
    series: source === "codex" ? [item.key!] : [],
    items: source === "codex" ? [item] : [],
  }));
  vi.spyOn(commands, "onHistoryChanged").mockImplementation(async (fn) => {
    changed = fn;
    return () => {};
  });
  vi.spyOn(commands, "queryHistory").mockResolvedValue(history());
});
afterEach(() => {
  wrapper?.unmount();
  disconnect();
  vi.restoreAllMocks();
});
async function open(page: "overview" | "history" | "habits") {
  wrapper = mount(AnalyticsPage, { props: { page }, attachTo: document.body });
  await flushPromises();
}
it("presents the same observations, pace and budget verified by Rust", async () => {
  await open("overview");
  const text = wrapper.get(".hero").text();
  for (const label of ["已用 60%", "均匀进度 40%", "1.50×", "40 个百分点", "预计"])
    expect(text).toContain(label);
  expect(wrapper.get(".dial").text()).toContain("40%");
  await wrapper.setProps({ page: "habits" });
  await flushPromises();
  expect(wrapper.text()).toContain("3 个样本");
  expect(wrapper.text()).toContain("30 分钟");
  now.value = fixture.insight.resetsAtMs;
  await wrapper.setProps({ page: "overview" });
  await flushPromises();
  expect(wrapper.get(".hero").text()).not.toContain("1.50×");
  expect(wrapper.get(".dial").text()).toContain("—");
});
it("keeps gaps, isolated observations, zero and measured additions distinct; arrow keys select days", async () => {
  await open("history");
  const cells = wrapper.findAll(".calendar button");
  expect(cells.map((cell) => cell.attributes("data-level"))).toEqual(["-1", "-1", "0", "4"]);
  expect(wrapper.get(".detail h3").text()).toContain("20 个百分点");
  expect(wrapper.text()).toContain("跨日未分配 4");
  await cells[3].trigger("keydown", { key: "ArrowUp" });
  await nextTick();
  expect(wrapper.get(".detail h3").text()).toContain("新增 0");
  expect(document.activeElement).toBe(cells[2].element);
  await cells[1].trigger("click");
  expect(wrapper.get(".detail h3").text()).toContain("单个观测点");
  await cells[0].trigger("click");
  expect(wrapper.get(".detail h3").text()).toBe("无数据");
});
it("drops queries completed after a clear and suppresses unpublished model keys", async () => {
  let done!: (r: HistoryResult) => void;
  vi.mocked(commands.queryHistory).mockImplementationOnce(() => new Promise((resolve) => (done = resolve)));
  await open("history");
  expect(commands.queryHistory).toHaveBeenCalledTimes(1);
  revision++;
  vi.mocked(commands.getInsights).mockResolvedValue({
    version: revision,
    available: true,
    incompatible: false,
    items: [{ ...item, key: null, reason: "unknownModel" }],
    series: [],
  });
  changed({ version: revision });
  await flushPromises();
  done(history());
  await flushPromises();
  expect(wrapper.find(".calendar").exists()).toBe(false);
  expect(wrapper.find(".ui-select__trigger").exists()).toBe(false);
  expect(commands.queryHistory).toHaveBeenCalledTimes(1);
});
it("rejects late results from the previous range and does not requery on a running flag", async () => {
  let done!: (r: HistoryResult) => void;
  vi.mocked(commands.queryHistory).mockImplementationOnce(() => new Promise((resolve) => (done = resolve)));
  await open("history");
  await wrapper.findAll('[role="radio"]')[0].trigger("click");
  await flushPromises();
  expect(vi.mocked(commands.queryHistory).mock.calls.at(-1)?.[0].days).toBe(7);
  done({ ...history(), days: [] });
  await flushPromises();
  expect(wrapper.find(".calendar").exists()).toBe(true);
  appState.value = {
    ...appState.value!,
    sources: appState.value!.sources.map((s) => ({ ...s, running: !s.running })),
  };
  await flushPromises();
  expect(commands.queryHistory).toHaveBeenCalledTimes(2);
});
it("distinguishes unsupported databases from a read failure", async () => {
  vi.mocked(commands.getInsights).mockResolvedValue({
    version: 1,
    available: false,
    incompatible: true,
    series: [],
    items: [],
  });
  await open("history");
  expect(wrapper.get('[role="alert"]').text()).toContain("较新的版本");
});

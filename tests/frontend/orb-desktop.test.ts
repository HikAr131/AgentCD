import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { nextTick } from "vue";
import OrbView from "../../src/views/orb/OrbView.vue";
import { appState, disconnect, now } from "../../src/bridge/store";
import { loadMock, resetMock } from "../../src/bridge/host";
import { languagePreference } from "../../src/i18n";

let mounted: VueWrapper | undefined;

async function openOrb() {
  window.history.replaceState({}, "", "/?view=orb");
  languagePreference.value = "zh-CN";
  resetMock();
  const mock = await loadMock();
  const observe = vi.spyOn(mock, "listen");
  const commands = vi.spyOn(mock, "invoke");
  mounted = mount(OrbView, { attachTo: document.body });
  await vi.waitFor(() => expect(appState.value).not.toBeNull());
  await flushPromises();
  const update = observe.mock.calls.find(([name]) => name === "agentcd://orb")![1];
  return { wrapper: mounted, update, commands };
}

afterEach(() => {
  mounted?.unmount();
  mounted = undefined;
  disconnect();
  vi.restoreAllMocks();
});

describe("floating window", () => {
  it("filters the requested source before displaying a gauge and updates its folded orientation", async () => {
    const { wrapper, update } = await openOrb();
    update({ source: "codex", edge: "left", collapsed: false });
    await nextTick();
    expect(wrapper.findAll(".gauge")).toHaveLength(1);
    expect(wrapper.get(".gauge__name").text()).toBe("Codex");
    update({ source: "claude", edge: "top", collapsed: true });
    await nextTick();
    expect(wrapper.find(".gauge").exists()).toBe(false);
    expect(wrapper.get(".orb").attributes("data-edge")).toBe("top");
    expect(wrapper.find(".orb__handle").exists()).toBe(true);
    expect(wrapper.get(".orb__capsule").attributes("tabindex")).toBe("0");
    update({ source: "claude", edge: "top", collapsed: false });
    await nextTick();
    expect(wrapper.get(".gauge__name").text()).toBe("Claude");
  });

  it("does not announce an invented percentage when stale, invalid or waiting for reset", async () => {
    const { wrapper, update } = await openOrb();
    update({ source: "codex", edge: null, collapsed: false });
    const state = appState.value!;
    const source = state.sources.find((entry) => entry.id === "codex")!;
    const valid = source.windows[0];
    for (const [usedPercent, resetsAtMs, observedMs] of [
      [50, now.value, now.value],
      [20, now.value + 3600000, now.value - 3600001],
      [101, now.value + 3600000, now.value],
      [NaN, now.value + 3600000, now.value],
    ]) {
      appState.value = {
        ...state,
        sources: [{ ...source, observedMs, windows: [{ ...valid, usedPercent, resetsAtMs }] }],
      };
      await nextTick();
      expect(wrapper.get(".gauge__centre").text()).toBe("—");
      expect(wrapper.get(".gauge__reset").text()).toBe("—");
      expect(wrapper.find(".gauge__arc").exists()).toBe(false);
      expect(wrapper.find("[aria-valuenow]").exists()).toBe(false);
    }
  });

  it("cancels a drag without opening a panel or changing the preference", async () => {
    const { wrapper, commands } = await openOrb();
    const capsule = wrapper.get(".orb__capsule");
    Object.defineProperty(capsule.element, "setPointerCapture", { value: vi.fn() });
    await capsule.trigger("pointerdown", { button: 0, pointerId: 1, screenX: 20, screenY: 20 });
    await capsule.trigger("pointermove", { pointerId: 1, screenX: 100, screenY: 150 });
    await capsule.trigger("pointercancel", { pointerId: 1 });
    await capsule.trigger("pointerup", { button: 0, pointerId: 1 });
    await flushPromises();
    const calls = commands.mock.calls;
    expect(calls.filter(([name]) => name === "orb_interaction").map(([,args]) => args?.action))
      .toEqual(["ready", "press", "drag", "cancel"]);
    expect(calls.some(([name]) => name === "window_show" || name === "settings_patch")).toBe(false);
  });
});

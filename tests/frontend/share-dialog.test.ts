import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { call } from "../../src/bridge/host";
import ShareDialog from "../../src/views/share/ShareDialog.vue";
import { exportCard } from "../../src/views/share/export";
import { draw } from "../../src/views/share/card";
import { localDate, period, type Report } from "../../src/views/share/report";

vi.mock("../../src/bridge/host", async importOriginal => ({
  ...await importOriginal<typeof import("../../src/bridge/host")>(),
  call: vi.fn(),
}));
vi.mock("../../src/views/share/card", () => ({
  draw: vi.fn(),
  resources: async () => new Image(),
}));
vi.mock("../../src/views/share/export", () => ({ exportCard: vi.fn(async () => true) }));
vi.mock("../../src/views/share/artwork", () => ({ artwork: vi.fn(async () => ({ image: new Image(), figure: false })) }));

const report: Report = {
  rows: [{ date: localDate(), source: "codex", model: "GPT-5.4", input: 850, output: 150,
    requests: 2, measuredMs: 0, measuredOutput: 0, cost: 0.03 }],
  older: true, partial: false,
};

afterEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
});

describe("stats preview", () => {
  it("keeps the new period when a slow previous read finishes later", async () => {
    let done!: (data: Report) => void;
    vi.mocked(call).mockReturnValueOnce(new Promise<Report>(resolve => { done = resolve; }))
      .mockResolvedValueOnce(report);
    const view = mount(ShareDialog, { props: { kind: "day" } });
    try {
      expect(view.get(".primary").attributes("disabled")).toBeDefined();
      await view.setProps({ kind: "career" });
      await flushPromises();
      done({ rows: [], older: false, partial: false });
      await flushPromises();
      expect(view.get(".primary").attributes("disabled")).toBeUndefined();
      expect(vi.mocked(draw).mock.lastCall?.[1].kind).toBe("career");
      await view.setProps({ kind: "week" });
      await flushPromises();
      expect(call).toHaveBeenCalledTimes(2);
      await view.get('[role="switch"]').trigger("click");
      expect(vi.mocked(draw).mock.lastCall?.[1].showCost).toBe(false);
      await view.get(".primary").trigger("click");
      expect(exportCard).toHaveBeenCalledWith("copy", view.get("canvas").element,
        "AgentCD-week-all-" + period("week", localDate(), 0).start);
    } finally { view.unmount(); }
  });

  it("disables all output actions for an empty period", async () => {
    vi.mocked(call).mockResolvedValueOnce({ ...report, rows: [] });
    const view = mount(ShareDialog, { props: { kind: "month" } });
    try {
      await flushPromises();
      const actions = view.findAll(".actions button");
      expect(actions).toHaveLength(3);
      expect(actions.every(button => button.attributes("disabled") !== undefined)).toBe(true);
      expect(draw).not.toHaveBeenCalled();
    } finally { view.unmount(); }
  });
});

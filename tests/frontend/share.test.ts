import { describe, expect, it } from "vitest";
import { compact, period, shareKind, summarize, type Usage } from "../../src/views/share/report";

const usage = (patch: Partial<Usage> = {}): Usage => ({
  date: "2026-01-02", source: "codex", model: "GPT-5.4", input: 300,
  output: 100, requests: 2, cost: 1, measuredMs: 2000, measuredOutput: 80, ...patch,
});
const career = period("career", "2026-01-04", 0, 1);

describe("share periods", () => {
  it("uses the requested menu and no other page", () => {
    expect(shareKind("share-career")).toBe("career");
    expect(shareKind("history")).toBeUndefined();
    expect(shareKind("share-")).toBeUndefined();
  });
  it("supports local week starts, leap days, year boundaries and incomplete periods", () => {
    expect(period("week", "2026-01-02", 0, 1)).toEqual({ start: "2025-12-29", end: "2026-01-02" });
    expect(period("week", "2026-01-02", -1, 7)).toEqual({ start: "2025-12-21", end: "2025-12-27" });
    expect(period("month", "2024-03-31", -1, 1)).toEqual({ start: "2024-02-01", end: "2024-02-29" });
    expect(period("year", "2024-02-29", -1, 1)).toEqual({ start: "2023-01-01", end: "2023-12-31" });
    expect(period("day", "2024-03-01", -1, 1).start).toBe("2024-02-29");
  });
  it("rounds through unit boundaries", () => {
    expect(compact(99995000, "zh-CN")).toEqual(["1.00", "亿"]);
    expect(compact(123, "en")).toEqual(["123", ""]);
    expect(compact(999999, "en")).toEqual(["1.00", "M"]);
  });
});

describe("share summary", () => {
  const rows = [
    usage(), usage({ date: "2026-01-03" }),
    usage({ source: "claude", model: "Claude", input: 12, cost: 5, measuredMs: 4000 }),
    usage({ date: "2026-01-05", cost: 500 }),
  ];
  it("counts calendar days once and weights output speed by duration", () => {
    const r = summarize(rows, career, "all", "?", "Other")!;
    expect(r).toMatchObject({ days: 2, span: 3, champion: "Claude", total: 912, cost: 7, speed: 30, requests: 6 });
    expect(r.breakdown.map(row => row.name)).toEqual(["Codex", "Claude"]);
  });
  it("does not display a subtotal as a full cost", () => {
    const r = summarize([...rows, usage({ cost: null })], career, "all", "?", "Other")!;
    expect(r.cost).toBeNull();
    expect(r.champion).toBe("Codex");
  });
  it("does not fabricate empty periods, models or speeds", () => {
    expect(summarize(rows, career, "antigravity", "?", "Other")).toBeNull();
    const r = summarize([usage({ model: null, measuredMs: 0 })], career, "codex", "?", "Other")!;
    expect(r.speed).toBeNull();
    expect(r.breakdown[0]).toMatchObject({ name: "?", value: 100 });
  });
});

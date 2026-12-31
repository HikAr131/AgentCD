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
    usage({ source: "claudeCode", model: "Claude", input: 12, cost: 5, measuredMs: 4000 }),
    usage({ date: "2026-01-05", cost: 500 }),
  ];
  it("counts calendar days once and weights output speed by duration", () => {
    const r = summarize(rows, career, "all", "?", "Other")!;
    expect(r).toMatchObject({ days: 2, span: 3, champion: "Claude Code", total: 912, cost: 7, speed: 30, requests: 6 });
    expect(r.breakdown.map(row => row.name)).toEqual(["Codex", "Claude Code"]);
  });
  it("keeps priced contributions, ranking agents and artwork by known API value", () => {
    const data = [...rows, usage({ cost: null })];
    const r = summarize(data, career, "all", "?", "Other")!;
    expect(r).toMatchObject({ cost: 7, partialCost: true, champion: "Claude Code", vendor: "claude" });
    expect(r.breakdown.map(row => row.cost)).toEqual([2, 5]);
    expect(summarize(data, career, "claudeCode", "?", "Other")).toMatchObject({ cost: 5, partialCost: false });
    expect(summarize(data, career, "codex", "?", "Other")).toMatchObject({ cost: 2, partialCost: true });
  });
  it("breaks equal known micro-dollar amounts by usage, not floating point residue", () => {
    const data = [
      usage({ cost: 0.1 }), usage({ cost: 0.2, date: "2026-01-03" }), usage({ cost: null }),
      usage({ source: "claudeCode", model: "Claude Opus 5.5", cost: 0.3, input: 2000, output: 600 }),
    ];
    expect(summarize(data, career, "all", "?", "Other")).toMatchObject({ champion: "Claude Code", vendor: "claude" });
  });
  it("preserves partial daily tallies and folds only known prices into Other", () => {
    const data = [usage({ cost: 4, partialCost: true, models: [
      { name: "A", output: 31, cost: 1 }, { name: "B", output: 30, cost: 1 },
      { name: "C", output: 20, cost: 1 }, { name: "D", output: 10, cost: null },
      { name: "E", output: 9, cost: 1 },
    ] })];
    const r = summarize(data, career, "codex", "?", "Other")!;
    expect(r).toMatchObject({ cost: 4, partialCost: true });
    expect(r.breakdown.at(-1)).toEqual({ name: "Other", value: 19, cost: 1 });
    expect(summarize([usage({ cost: 0 })], career, "all", "?", "Other")!.cost).toBeNull();
  });
  it("does not fabricate empty periods, models or speeds", () => {
    expect(summarize(rows, career, "antigravity", "?", "Other")).toBeNull();
    const r = summarize([usage({ model: null, measuredMs: 0 })], career, "codex", "?", "Other")!;
    expect(r.speed).toBeNull();
    expect(r.breakdown[0]).toMatchObject({ name: "?", value: 100 });
  });
  it("keeps the two Claude clients separate and chooses artwork by combined model spend", () => {
    const data = [
      usage({ source: "claudeDesktop", cost: 4, input: 300, model: "Claude Opus 5.5" }),
      usage({ source: "claudeCode", cost: 3, input: 500, model: "Claude Sonnet 4.6" }),
      usage({ source: "codex", cost: 6, input: 200, model: "GPT-5.4" }),
    ];
    const all = summarize(data, career, "all", "?", "Other")!;
    expect(all).toMatchObject({ champion: "Codex", vendor: "claude", total: 1300, cost: 13 });
    expect(all.breakdown.map(row => row.name)).toEqual(["Claude Code", "Claude Desktop", "Codex"]);
    expect(summarize(data, career, "claudeDesktop", "?", "Other")?.total).toBe(400);
    expect(summarize(data, career, "claudeCode", "?", "Other")?.total).toBe(600);
  });
  it("uses historic model output without counting requests or tokens twice", () => {
    const data = [usage({ source: "antigravity", model: null, models: [
      { name: "Claude Opus 5.5", output: 60, cost: 0.8 },
      { name: "Gemini 4 Neon", output: 40, cost: 0.2 },
    ] })];
    const r = summarize(data, career, "antigravity", "?", "Other")!;
    expect(r).toMatchObject({ champion: "Antigravity", vendor: "claude", total: 400, requests: 2, cost: 1 });
    expect(r.breakdown.map(row => row.value)).toEqual([60, 40]);
    const missing = summarize([usage({ source: "claudeCode", input: 0, output: 0, model: null, cost: null })], career, "all", "?", "Other")!;
    expect(missing.missingTokens.has("Claude Code")).toBe(true);
    expect(missing.cost).toBeNull();
  });
});

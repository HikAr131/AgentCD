import { describe, expect, it } from "vitest";
import type { QuotaWindow, SourceState } from "../../src/bridge/contract";
import { dictionary } from "../../src/i18n";
import {
  displayPercent,
  hasQuota,
  mostConstrained,
  readableWindows,
  remainingPercent,
  toneFor,
  windowLabel,
} from "../../src/logic/windows";

const zh = dictionary("zh-CN");
const en = dictionary("en");
const now = Date.UTC(2026, 10, 27, 14, 0);
const HOUR = 3_600_000;

const win = (patch: Partial<QuotaWindow>): QuotaWindow => ({
  kind: "sevenDay",
  name: null,
  minutes: 10080,
  usedPercent: 0,
  resetsAtMs: now + 24 * HOUR,
  ...patch,
});

describe("windowLabel", () => {
  it("names the standard windows", () => {
    expect(windowLabel(win({ kind: "fiveHour", minutes: 300 }), zh)).toBe("5 小时");
    expect(windowLabel(win({ kind: "sevenDay" }), zh)).toBe("每周");
    expect(windowLabel(win({ kind: "modelWeek", name: "Fable" }), zh)).toBe("Fable · 每周");
    expect(windowLabel(win({ kind: "fiveHour", name: "Gemini", minutes: 300 }), zh)).toBe("Gemini · 5 小时");
    expect(windowLabel(win({ kind: "sevenDay", name: "Claude/GPT" }), zh)).toBe("Claude/GPT · 每周");
  });

  it("spells out other lengths", () => {
    expect(windowLabel(win({ kind: "other", minutes: 1500 }), zh)).toBe("25 小时");
    expect(windowLabel(win({ kind: "other", minutes: 4320 }), zh)).toBe("3 天");
    expect(windowLabel(win({ kind: "other", minutes: 90 }), zh)).toBe("90 分钟");
    expect(windowLabel(win({ kind: "other", minutes: null }), zh)).toBe("其他");
    expect(windowLabel(win({ kind: "other", minutes: null, name: "Pro" }), zh)).toBe("Pro");
    expect(windowLabel(win({ kind: "other", minutes: 4320, name: "Opus" }), en)).toBe("Opus · 3 days");
  });

  it("has English labels", () => {
    expect(windowLabel(win({ kind: "fiveHour", minutes: 300 }), en)).toBe("5-hour");
    expect(windowLabel(win({ kind: "modelWeek", name: "Fable" }), en)).toBe("Fable · Weekly");
  });
});

describe("remainingPercent and displayPercent", () => {
  it("reports what is left, clamped to 0-100", () => {
    expect(remainingPercent(win({ usedPercent: 82.2 }), now)).toBeCloseTo(17.8);
    expect(remainingPercent(win({ usedPercent: 120 }), now)).toBe(0);
    expect(remainingPercent(win({ usedPercent: -5 }), now)).toBe(100);
  });

  it("counts a window whose reset has passed as full", () => {
    expect(remainingPercent(win({ usedPercent: 100, resetsAtMs: now - 1 }), now)).toBe(100);
    expect(remainingPercent(win({ usedPercent: 100, resetsAtMs: now }), now)).toBe(100);
  });

  it("keeps a window that has not started at its reported value", () => {
    expect(remainingPercent(win({ usedPercent: 0, resetsAtMs: null }), now)).toBe(100);
  });

  it("never rounds to 0% or 100% unless it is", () => {
    expect(displayPercent(17.8)).toBe(18);
    expect(displayPercent(12.2)).toBe(12);
    expect(displayPercent(0.4)).toBe(1);
    expect(displayPercent(99.6)).toBe(99);
    expect(displayPercent(0)).toBe(0);
    expect(displayPercent(100)).toBe(100);
  });
});

describe("toneFor", () => {
  it("is low at or under the threshold and empty at zero", () => {
    expect(toneFor(40, 20)).toBe("ok");
    expect(toneFor(20, 20)).toBe("low");
    expect(toneFor(12.2, 20)).toBe("low");
    expect(toneFor(0, 20)).toBe("empty");
    expect(toneFor(25, 30)).toBe("low");
  });
});

describe("mostConstrained", () => {
  it("picks the lowest remaining window", () => {
    const windows = [
      win({ kind: "fiveHour", name: "Gemini", usedPercent: 87.8 }),
      win({ name: "Gemini", usedPercent: 82.2 }),
      win({ kind: "fiveHour", name: "Claude/GPT", usedPercent: 0, resetsAtMs: null }),
      win({ name: "Claude/GPT", usedPercent: 50 }),
    ];
    expect(mostConstrained(windows, now)).toBe(windows[0]);
  });

  it("skips windows that have already reset", () => {
    const windows = [win({ usedPercent: 95, resetsAtMs: now - HOUR }), win({ usedPercent: 40 })];
    expect(mostConstrained(windows, now)).toBe(windows[1]);
  });

  it("prefers the later reset on a tie, when the source is usable again", () => {
    const soon = win({ kind: "fiveHour", usedPercent: 100, resetsAtMs: now + 2 * HOUR });
    const later = win({ usedPercent: 100, resetsAtMs: now + 3 * 24 * HOUR });
    expect(mostConstrained([soon, later], now)).toBe(later);
    expect(mostConstrained([later, soon], now)).toBe(later);
  });

  it("ignores unreadable numbers and handles no windows", () => {
    const broken = win({ usedPercent: Number.NaN });
    const fine = win({ usedPercent: 10 });
    expect(readableWindows([broken, fine])).toEqual([fine]);
    expect(mostConstrained([broken, fine], now)).toBe(fine);
    expect(mostConstrained([], now)).toBeNull();
  });
});

describe("hasQuota", () => {
  const source = (patch: Partial<SourceState>): SourceState => ({
    id: "codex",
    enabled: true,
    status: "ok",
    running: false,
    refreshing: false,
    plan: null,
    origin: null,
    observedMs: null,
    error: null,
    windows: [win({})],
    ...patch,
  });

  it("needs an enabled source that read fine and has a window", () => {
    expect(hasQuota(source({}))).toBe(true);
    expect(hasQuota(source({ enabled: false }))).toBe(false);
    expect(hasQuota(source({ status: "error" }))).toBe(false);
    expect(hasQuota(source({ windows: [] }))).toBe(false);
  });
});

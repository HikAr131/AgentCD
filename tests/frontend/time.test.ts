import { describe, expect, it } from "vitest";
import { dictionary } from "../../src/i18n";
import {
  calendarDaysAhead,
  dataAge,
  estimatedText,
  resetLong,
  resetPassed,
  resetShort,
  updatedAgo,
  windowResetLong,
} from "../../src/logic/time";

// Dates are built in local time so the weekday rules hold in any time zone.
const zh = dictionary("zh-CN");
const en = dictionary("en");
const MIN = 60_000;
const HOUR = 60 * MIN;
// Friday 2026-11-27 21:55 local.
const now = new Date(2026, 10, 27, 21, 55, 0).getTime();
const at = (month: number, day: number, hour: number, minute = 0) => new Date(2026, month - 1, day, hour, minute).getTime();

describe("resetLong", () => {
  it("counts minutes under an hour, flooring partial minutes", () => {
    expect(resetLong(now + 42 * MIN + 59_000, now, zh)).toBe("42 分钟后重置");
    expect(resetLong(now + 42 * MIN, now, en)).toBe("Resets in 42 min");
  });

  it("says it is about to reset in the last minute", () => {
    expect(resetLong(now + 30_000, now, zh)).toBe("即将重置");
  });

  it("gives hours and floored minutes under a day", () => {
    expect(resetLong(now + 3 * HOUR + 12 * MIN + 40_000, now, zh)).toBe("3 小时 12 分钟后重置");
    expect(resetLong(now + 23 * HOUR + 59 * MIN, now, zh)).toBe("23 小时 59 分钟后重置");
    expect(resetLong(now + 3 * HOUR + 12 * MIN, now, en)).toBe("Resets in 3 h 12 min");
  });

  it("drops the minutes on an exact hour", () => {
    expect(resetLong(now + 3 * HOUR, now, zh)).toBe("3 小时后重置");
    expect(resetLong(now + 3 * HOUR + 30_000, now, zh)).toBe("3 小时后重置");
  });

  it("names the weekday from a day out to six calendar days", () => {
    expect(resetLong(at(11, 29, 9), now, zh)).toBe("周日 09:00 重置");
    expect(resetLong(at(12, 3, 23, 25), now, zh)).toBe("周四 23:25 重置");
    expect(resetLong(at(12, 3, 9), now, en)).toBe("Resets Thu 9:00 AM");
  });

  it("switches to the date when the weekday would read as today's", () => {
    // Six days seven hours ahead, also a Friday.
    expect(resetLong(at(12, 4, 5), now, zh)).toBe("12月4日 05:00 重置");
    expect(resetLong(at(12, 4, 23), now, zh)).toBe("12月4日 23:00 重置");
    expect(resetLong(at(12, 4, 17, 30), now, en)).toBe("Resets Dec 4 5:30 PM");
    expect(resetLong(at(12, 9, 9), now, zh)).toBe("12月9日 09:00 重置");
  });

  it("is empty when there is no reset or it has passed", () => {
    expect(resetLong(null, now, zh)).toBeNull();
    expect(resetLong(now, now, zh)).toBeNull();
    expect(resetLong(now - MIN, now, zh)).toBeNull();
  });
});

describe("resetShort", () => {
  it("uses m, h, weekday and date", () => {
    expect(resetShort(now + 42 * MIN, now, zh)).toBe("42m");
    expect(resetShort(now + 20_000, now, zh)).toBe("1m");
    expect(resetShort(now + 3 * HOUR + 50 * MIN, now, zh)).toBe("3h");
    expect(resetShort(at(11, 29, 9), now, zh)).toBe("周日");
    expect(resetShort(at(12, 4, 5), now, zh)).toBe("12月4日");
    expect(resetShort(at(11, 29, 9), now, en)).toBe("Sun");
  });

  it("is empty once the reset has passed", () => {
    expect(resetShort(now - 1, now, zh)).toBeNull();
    expect(resetShort(null, now, zh)).toBeNull();
  });
});

describe("reset styles", () => {
  it("date always names the day, like 1月10日", () => {
    expect(resetLong(at(11, 29, 9), now, zh, "date")).toBe("11月29日 09:00 重置");
    expect(resetShort(at(11, 29, 9), now, zh, "date")).toBe("11月29日");
    expect(resetShort(new Date(2027, 0, 10, 9).getTime(), now, zh, "date")).toBe("1月10日");
    expect(resetShort(at(11, 29, 9), now, en, "date")).toBe("Nov 29");
  });

  it("leaves resets within a day alone", () => {
    for (const style of ["weekday", "date"] as const) {
      expect(resetShort(now + 3 * HOUR + 50 * MIN, now, zh, style)).toBe("3h");
      expect(resetLong(now + 3 * HOUR, now, zh, style)).toBe("3 小时后重置");
    }
  });
});

describe("projected resets", () => {
  const read = { resetsAtMs: at(12, 3, 13), resetEstimated: false };
  const projected = { ...read, resetEstimated: true };

  it("say 预计 / (est.) in full wording, spaced before a leading digit", () => {
    expect(windowResetLong(read, now, zh)).toBe("周四 13:00 重置");
    expect(windowResetLong(projected, now, zh)).toBe("预计周四 13:00 重置");
    expect(windowResetLong(projected, now, zh, "date")).toBe("预计 12月3日 13:00 重置");
    expect(windowResetLong({ resetsAtMs: now + 3 * HOUR, resetEstimated: true }, now, zh)).toBe(
      "预计 3 小时后重置",
    );
    expect(windowResetLong(projected, now, en)).toBe("Resets Thu 1:00 PM (est.)");
  });

  it("stay empty without a reset or once it has passed", () => {
    expect(windowResetLong({ resetsAtMs: null, resetEstimated: true }, now, zh)).toBeNull();
    expect(windowResetLong({ resetsAtMs: now - MIN, resetEstimated: true }, now, zh)).toBeNull();
    expect(windowResetLong({ resetsAtMs: now + HOUR }, now, zh)).toBe("1 小时后重置");
  });

  it("mark any sentence", () => {
    expect(estimatedText("重置时间 12月24日 13:00", zh)).toBe("预计重置时间 12月24日 13:00");
    expect(estimatedText("Resets Dec 24 1:00 PM", en)).toBe("Resets Dec 24 1:00 PM (est.)");
  });
});

describe("resetPassed and calendarDaysAhead", () => {
  it("treats the reset instant itself as passed", () => {
    expect(resetPassed(now, now)).toBe(true);
    expect(resetPassed(now + 1, now)).toBe(false);
    expect(resetPassed(null, now)).toBe(false);
  });

  it("counts calendar days, not 24-hour spans", () => {
    expect(calendarDaysAhead(at(11, 28, 0, 30), now)).toBe(1);
    expect(calendarDaysAhead(at(12, 4, 5), now)).toBe(7);
  });
});

describe("dataAge", () => {
  it("stays quiet for data up to an hour old", () => {
    expect(dataAge(now - 59 * MIN, now, zh)).toBeNull();
    expect(dataAge(now - HOUR, now, zh)).toBeNull();
    expect(dataAge(null, now, zh)).toBeNull();
  });

  it("says how many hours or days old the data is", () => {
    expect(dataAge(now - 3 * HOUR - 20 * MIN, now, zh)).toBe("3 小时前的数据");
    expect(dataAge(now - 50 * HOUR, now, zh)).toBe("2 天前的数据");
    expect(dataAge(now - 3 * HOUR, now, en)).toBe("Data from 3 h ago");
  });
});

describe("updatedAgo", () => {
  it("describes freshness for the sources page", () => {
    expect(updatedAgo(now - 20_000, now, zh)).toBe("刚刚更新");
    expect(updatedAgo(now + 5_000, now, zh)).toBe("刚刚更新");
    expect(updatedAgo(now - 2 * MIN, now, zh)).toBe("2 分钟前更新");
    expect(updatedAgo(now - 5 * HOUR, now, zh)).toBe("5 小时前更新");
    expect(updatedAgo(now - 30 * HOUR, now, zh)).toBe("1 天前更新");
    expect(updatedAgo(null, now, zh)).toBeNull();
  });
});

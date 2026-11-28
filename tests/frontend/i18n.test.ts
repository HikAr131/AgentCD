import { describe, expect, it } from "vitest";
import { dictionary, format, resolveLocale } from "../../src/i18n";

function shape(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(shape);
  if (value && typeof value === "object")
    return Object.fromEntries(Object.entries(value).map(([key, inner]) => [key, shape(inner)]));
  return typeof value;
}

function strings(value: unknown): string[] {
  if (typeof value === "string") return [value];
  if (Array.isArray(value)) return value.flatMap(strings);
  if (value && typeof value === "object") return Object.values(value).flatMap(strings);
  return [];
}

const zh = dictionary("zh-CN");
const en = dictionary("en");

describe("dictionaries", () => {
  it("have the same keys, array lengths and placeholders", () => {
    expect(shape(en)).toEqual(shape(zh));
    const zhStrings = strings(zh);
    const enStrings = strings(en);
    zhStrings.forEach((text, index) => {
      const holes = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort();
      expect(holes(enStrings[index]), text).toEqual(holes(text));
    });
  });

  it("follow the copy rules: no exclamation marks, no emoji, no space before %", () => {
    for (const text of [...strings(zh), ...strings(en)]) {
      expect(text, text).not.toMatch(/[!！~～]/u);
      expect(text, text).not.toMatch(/\p{Extended_Pictographic}/u);
      expect(text, text).not.toMatch(/\d\s+%/);
    }
  });

  it("puts a half-width space between Chinese numbers and units", () => {
    for (const text of strings(zh)) expect(text, text).not.toMatch(/(\d|\})(小时|分钟|天)/);
  });
});

describe("resolveLocale", () => {
  it("follows the setting, then the system language", () => {
    expect(resolveLocale("en", "zh-CN")).toBe("en");
    expect(resolveLocale("zh-CN", "en-US")).toBe("zh-CN");
    expect(resolveLocale("system", "zh-TW")).toBe("zh-CN");
    expect(resolveLocale("system", "en-GB")).toBe("en");
    expect(resolveLocale(undefined, "ja-JP")).toBe("en");
  });
});

describe("format", () => {
  it("fills placeholders and leaves unknown ones visible", () => {
    expect(format("{h} 小时 {m} 分钟后重置", { h: 3, m: 12 })).toBe("3 小时 12 分钟后重置");
    expect(format("{n}%", {})).toBe("{n}%");
  });
});

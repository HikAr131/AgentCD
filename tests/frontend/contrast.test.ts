/// <reference types="node" />
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

// WCAG contrast for every text-on-surface pair the interface uses, in both schemes. Translucent
// colours are composited over their ground first. Also pins the two dark blocks to each other.
const css = readFileSync(resolve(process.cwd(), "src/styles/tokens.css"), "utf8");

function block(start: string): string {
  const from = css.indexOf(start);
  if (from < 0) throw new Error(`missing block ${start}`);
  const open = css.indexOf("{", from + start.length - 1);
  const close = css.indexOf("}", open);
  return css.slice(open + 1, close);
}

function declarations(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const match of text.matchAll(/--([\w-]+):\s*([^;]+);/g)) out[match[1]] = match[2].trim();
  return out;
}

const light = declarations(block(":root {"));
const darkMedia = declarations(block(':root:not([data-theme="light"]) {'));
const darkPinned = declarations(block(':root[data-theme="dark"] {'));

type Rgba = [number, number, number, number];
function parse(value: string): Rgba {
  const v = value.trim();
  if (v.startsWith("#")) {
    const hex = v.slice(1);
    const full = hex.length <= 4 ? [...hex].map((c) => c + c).join("") : hex;
    const alpha = full.length === 8 ? parseInt(full.slice(6, 8), 16) / 255 : 1;
    return [parseInt(full.slice(0, 2), 16), parseInt(full.slice(2, 4), 16), parseInt(full.slice(4, 6), 16), alpha];
  }
  const n = (v.match(/[\d.]+/g) ?? []).map(Number);
  if (n.length < 3) throw new Error(`not a colour: ${value}`);
  return [n[0], n[1], n[2], n[3] ?? 1];
}
const over = (top: Rgba, under: Rgba): Rgba => [
  top[0] * top[3] + under[0] * (1 - top[3]),
  top[1] * top[3] + under[1] * (1 - top[3]),
  top[2] * top[3] + under[2] * (1 - top[3]),
  1,
];
const luminance = (c: Rgba) => {
  const f = (x: number) => {
    const s = x / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
};
const ratio = (a: Rgba, b: Rgba) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

/** `chain` lists the ground from top to bottom; names are tokens, `#…` are literal backdrops. */
function contrast(tokens: Record<string, string>, fg: string, chain: string[]): number {
  const colour = (name: string) => parse(name.startsWith("#") ? name : (tokens[name] ?? fail(name)));
  let ground = colour(chain[chain.length - 1]);
  for (let i = chain.length - 2; i >= 0; i--) ground = over(colour(chain[i]), ground);
  return ratio(over(colour(fg), ground), ground);
}
function fail(name: string): never {
  throw new Error(`unknown token --${name}`);
}

const SURFACES = ["bg-window", "bg-sidebar", "bg-group", "bg-panel", "bg-sheet"];
const WALLPAPERS = ["#ffffff", "#000000", "#ff3030", "#ffd23f", "#2ec4b6", "#7b2ff7"];

const pairs: [string, string[], number][] = [
  ...SURFACES.flatMap((s): [string, string[], number][] => [
    ["text", [s], 4.5],
    ["muted", [s], 4.5],
  ]),
  ["muted", ["fill-hover", "bg-group"], 4.5],
  ["muted", ["fill", "bg-sheet"], 4.5],
  ["text", ["fill-selected", "bg-sidebar"], 4.5],
  ["text", ["fill-press", "bg-group"], 4.5],
  ["accent-text", ["accent-tint", "bg-group"], 4.5],
  ["accent-text", ["accent-tint", "bg-panel"], 4.5],
  ["accent-text", ["bg-panel"], 4.5],
  ["accent-text", ["bg-sheet"], 4.5],
  ["on-accent", ["accent-fill"], 4.5],
  ["on-danger", ["danger-fill"], 4.5],
  ...["bg-panel", "bg-group", "bg-window", "bg-sheet"].map((s): [string, string[], number] => ["danger-text", [s], 4.5]),
  ["warning-text", ["bg-panel"], 4.5],
  ["accent", ["bg-panel"], 3],
  ["accent", ["track", "bg-panel"], 3],
  ["warning", ["bg-panel"], 3],
  ["warning", ["track", "bg-panel"], 3],
  ...WALLPAPERS.flatMap((w): [string, string[], number][] => [
    ["text", ["orb-surface", w], 4.5],
    ["orb-muted", ["orb-surface", w], 4.5],
    ["warning-text", ["orb-surface", w], 4.5],
    ["accent", ["orb-surface", w], 3],
  ]),
];

describe("design tokens", () => {
  it("keeps the media-query and pinned dark blocks identical", () => {
    expect(darkPinned).toEqual(darkMedia);
  });

  it("defines every token in both schemes", () => {
    expect(Object.keys(darkMedia).sort()).toEqual(
      Object.keys(light).filter((key) => key in darkMedia).sort(),
    );
    for (const key of ["text", "muted", "accent", "accent-text", "warning", "danger-text", "bg-panel"])
      expect(darkMedia[key], key).toBeTruthy();
  });

  for (const [scheme, tokens] of [
    ["light", light],
    ["dark", { ...light, ...darkMedia }],
  ] as const) {
    describe(`${scheme} contrast`, () => {
      for (const [fg, chain, min] of pairs) {
        it(`${fg} on ${chain.join(" > ")} >= ${min}`, () => {
          expect(contrast(tokens, fg, chain)).toBeGreaterThanOrEqual(min);
        });
      }
    });
  }
});

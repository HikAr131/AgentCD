import logo from "../../assets/brand/logo-128.png";
import type { ShareText } from "../../i18n/share";
import type { Locale } from "../../i18n";
import { compact, rangeText, type Filter, type Kind, type Summary } from "./report";

type Context = CanvasRenderingContext2D;
const white = "#f8f9ff";
const pale = "#bec5e1";
const ink = "#0b0f20";
const palette: Record<string, string[]> = {
  Codex: ["#8291ff", "#9af2ff", "#4756cc"],
  Claude: ["#fa986e", "#ffe3a3", "#c35d76"],
  Antigravity: ["#7bbaff", "#93ffdf", "#3566cd"],
};

function backdrop(c: Context, [accent, light, deep]: string[]) {
  const bg = c.createLinearGradient(0, 0, 0, 675);
  bg.addColorStop(0, "#171b36");
  bg.addColorStop(1, "#080a14");
  c.fillStyle = bg;
  c.fillRect(0, 0, 540, 675);
  function glow(x: number, y: number, radius: number, color: string) {
    const g = c.createRadialGradient(x, y, 0, x, y, radius);
    g.addColorStop(0, color);
    g.addColorStop(1, color.slice(0, 7) + "00");
    c.fillStyle = g;
    c.fillRect(0, 0, 540, 675);
  }
  glow(395, 244, 243, deep + "bd");
  glow(30, 5, 255, accent + "29");
  c.save();
  c.translate(397, 230);
  c.lineCap = "round";
  for (let i = 0; i < 60; i++) {
    c.rotate(Math.PI / 30);
    c.globalAlpha = i % 5 ? 0.36 : 0.82;
    c.strokeStyle = i < 14 || i > 34 ? light : white;
    c.lineWidth = i % 5 ? 1.2 : 2;
    c.beginPath();
    c.moveTo(0, -109);
    c.lineTo(0, i % 5 ? -113 : -118);
    c.stroke();
  }
  c.globalAlpha = 1;
  for (let i = 0; i < 3; i++) {
    c.beginPath();
    c.ellipse(0, 0, 135, 34 + 8 * i, -0.6 + i * 0.08, 0, Math.PI * 2);
    c.strokeStyle = light + (i === 1 ? "ad" : "40");
    c.lineWidth = i === 1 ? 1.4 : 0.8;
    c.stroke();
  }
  glowLocal(c, 89, -66, light);
  glowLocal(c, -87, 67, white);
  for (let i = 2; i >= 0; i--) {
    const y = i * 24 - 28;
    const fill = c.createLinearGradient(-74, y - 32, 68, y + 30);
    fill.addColorStop(0, i ? accent + "70" : light);
    fill.addColorStop(0.55, i ? deep + "bc" : accent);
    fill.addColorStop(1, deep);
    c.beginPath();
    c.moveTo(0, y - 44);
    c.lineTo(72, y);
    c.lineTo(0, y + 44);
    c.lineTo(-72, y);
    c.closePath();
    c.fillStyle = fill;
    c.fill();
    c.strokeStyle = i ? accent : white;
    c.lineWidth = 1.5;
    c.stroke();
  }
  c.fillStyle = ink;
  c.beginPath();
  c.moveTo(0, -47); c.lineTo(32, -28); c.lineTo(0, -9); c.lineTo(-32, -28); c.closePath(); c.fill();
  glowLocal(c, 0, -28, white);
  c.restore();
  c.beginPath();
  c.roundRect(18, 18, 504, 639, 25);
  c.strokeStyle = "#ffffff27";
  c.lineWidth = 1;
  c.stroke();
}

function glowLocal(c: Context, x: number, y: number, color: string) {
  c.save();
  c.shadowBlur = 20;
  c.shadowColor = color;
  c.fillStyle = color;
  c.beginPath();
  c.arc(x, y, 4, 0, Math.PI * 2);
  c.fill();
  c.restore();
}

export interface Card {
  report: Summary;
  lang: Locale;
  text: ShareText;
  kind: Kind;
  filter: Filter;
  showCost: boolean;
  title: string[];
}

export async function resources() {
  const image = new Image();
  image.src = logo;
  await Promise.all([image.decode(), document.fonts.load('500 16px "AgentCD Sans"')]);
  return image;
}

export function draw(canvas: HTMLCanvasElement, card: Card, logoImage: HTMLImageElement) {
  const { report: r, text: m, lang, kind, filter, title } = card;
  const context = canvas.getContext("2d", { alpha: false });
  if (!context) throw new Error("canvas");
  const c = context;
  const colors = palette[r.champion] ?? palette.Codex;
  const [accent, light] = colors;
  c.setTransform(2, 0, 0, 2, 0, 0);
  backdrop(c, colors);
  function text(value: string, x: number, y: number, size: number, color = white, width = 445, align: CanvasTextAlign = "left") {
    c.textAlign = align;
    c.fillStyle = color;
    c.font = `500 ${size}px "AgentCD Sans", sans-serif`;
    c.fillText(value, x, y, width);
    return Math.min(width, c.measureText(value).width);
  }
  function bar(x: number, y: number, w: number, h: number, color: string) {
    c.fillStyle = color;
    c.beginPath();
    c.roundRect(x, y, w, h, Math.min(w, h) / 2);
    c.fill();
  }
  const count = (n: number) => n.toLocaleString(lang);
  const short = (n: number) => compact(n, lang).join("");
  const money = (n: number) => n > 0 && n < 0.01 ? "< $0.01" : "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  const priced = card.showCost && r.cost !== null;
  const kindLabel = m.kinds[kind];
  c.font = '500 13px "AgentCD Sans", sans-serif';
  const pill = c.measureText(kindLabel).width + 26;
  bar(42, 39, pill, 27, accent + "30");
  text(kindLabel, 55, 58, 13, light);
  text(rangeText(r.start, r.end, lang), 54 + pill, 58, 13, pale, 429 - pill);
  text(m.total + "  /  TOKENS", 43, 110, 12, pale);
  const [big, unit] = compact(r.total, lang);
  const width = text(big, 39, 185, 77, white, unit ? 183 : 226);
  text(unit, 47 + width, 182, 26, light, 64);
  text(count(r.total) + " Tokens", 44, 210, 13, pale, 216);
  if (priced) text(m.estimated + "   " + money(r.cost!), 44, 235, 15, light, 226);
  bar(44, 267, 3, 78, accent);
  text("MVP   /   " + r.champion, 60, 280, 13, light, 210);
  text(title[0], 59, 313, 26, white, 239);
  text(title[1], 60, 340, 13, pale, 317);
  text(r.model, 397, 379, 13, light, 202, "center");
  text(filter === "all" ? m.sources : m.models, 44, 379, 12, pale, 202);
  const total = filter === "all" ? r.total : r.output;
  r.breakdown.forEach((item, index) => {
    const y = 407 + index * 34;
    text(item.name, 44, y, 13, white, 240);
    text(short(item.value), priced ? 385 : 496, y, 13, white, 105, "right");
    if (priced) text(money(item.cost!), 496, y, 12, pale, 103, "right");
    bar(44, y + 9, 452, 3, "#ffffff1e");
    if (total && item.value) bar(44, y + 9, 452 * item.value / total, 3, palette[item.name]?.[0] ?? accent);
  });
  const stats = [
    [m.requests, count(r.requests)],
    kind === "day" ? [m.output, short(r.output)] : [m.active, kind === "career" ? count(r.days) : r.days + " / " + r.span],
    r.speed !== null ? [m.speed, r.speed.toLocaleString(lang, { maximumFractionDigits: 1 }) + " t/s"]
      : kind === "day" ? [m.input, short(r.input)] : [m.output, short(r.output)],
  ];
  stats.forEach(([label, value], i) => {
    const x = 44 + i * 155;
    text(value, x, 566, 19, white, 141);
    text(label, x, 587, 11.5, pale, 141);
  });
  bar(44, 606, 452, 1, "#ffffff26");
  c.drawImage(logoImage, 44, 619, 20, 20);
  text("AgentCD", 70, 634, 13);
  text("github.com/HikAr131/AgentCD", 496, 634, 11.5, pale, 282, "right");
}

import logo from "../../assets/brand/logo-128.png";
import type { ShareText } from "../../i18n/share";
import type { Locale } from "../../i18n";
import type { Artwork } from "./artwork";
import { compact, rangeText, type Filter, type Kind, type Summary } from "./report";

type Context = CanvasRenderingContext2D;
const white = "#faf9fb";
const secondary = "#ffffffad";
const muted = "#ffffff94";
const accents = { claude: "#d97757", gemini: "#609afa", gpt: "#30b896" };
const dots: Record<string, string> = {
  Codex: "#39cca3", "Claude Code": "#f0885e", "Claude Desktop": "#b19cff", Antigravity: "#6da9fd",
};

function glow(c: Context, x: number, y: number, radius: number, color: string) {
  const g = c.createRadialGradient(x, y, 0, x, y, radius);
  g.addColorStop(0, color);
  g.addColorStop(1, color.slice(0, 7) + "00");
  c.fillStyle = g;
  c.fillRect(x - radius, y - radius, radius * 2, radius * 2);
}

function backdrop(c: Context, accent: string, champion: string, art: Artwork) {
  const bg = c.createLinearGradient(0, 0, 0, 675);
  bg.addColorStop(0, "#0e0f17");
  bg.addColorStop(1, "#06070b");
  c.fillStyle = bg;
  c.fillRect(0, 0, 540, 675);
  glow(c, 30, 10, 260, champion + "33");
  glow(c, 400, 300, 320, accent + (art.figure ? "80" : "5c"));
  c.save();
  c.translate(400, art.figure ? 600 : 435);
  c.scale(1, 0.16);
  glow(c, 0, 0, 150, accent + "52");
  c.restore();

  c.save();
  c.translate(410, 262);
  c.lineCap = "round";
  c.beginPath();
  c.arc(0, 0, 126, 0, Math.PI * 2);
  c.strokeStyle = "#ffffff09";
  c.stroke();
  c.rotate(-Math.PI * 0.75);
  for (let i = 0; i < 36; i++) {
    c.globalAlpha = i < 29 ? 0.08 + 0.42 * i / 28 : 0.06;
    c.strokeStyle = i < 29 ? accent : white;
    c.lineWidth = 3.2;
    c.beginPath();
    c.moveTo(0, -137);
    c.lineTo(0, -150);
    c.stroke();
    c.rotate(Math.PI * 1.5 / 35);
  }
  c.restore();
  const panel = c.createLinearGradient(0, 18, 0, 657);
  panel.addColorStop(0, "#ffffff0d");
  panel.addColorStop(0.5, "#ffffff03");
  panel.addColorStop(1, "#ffffff08");
  c.beginPath();
  c.roundRect(18, 18, 504, 639, 28);
  c.fillStyle = panel;
  c.fill();
  const rim = c.createLinearGradient(0, 0, 500, 620);
  rim.addColorStop(0, "#ffffff33");
  rim.addColorStop(0.55, "#ffffff0a");
  rim.addColorStop(1, "#ffffff19");
  c.strokeStyle = rim;
  c.stroke();
  let seed = 73;
  const rand = () => ((seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) / 4294967296);
  c.fillStyle = "#ffffff09";
  for (let i = 0; i < 5200; i++) c.fillRect(rand() * 540, rand() * 675, 0.7, 0.7);

  const { image, figure } = art;
  const scale = figure ? Math.min(220 / image.width, 452 / image.height) : 146 / image.width;
  const w = image.width * scale, h = image.height * scale;
  c.save();
  c.imageSmoothingQuality = "high";
  c.shadowColor = "#00000073";
  c.shadowOffsetY = 20;
  c.shadowBlur = 36;
  c.drawImage(image, 400 - w / 2, figure ? 590 - h : 269 - h / 2, w, h);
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

function periodLabel(card: Card) {
  const { start, end } = card.report;
  if (card.kind === "year" || card.kind === "month") {
    return new Intl.DateTimeFormat(card.lang, {
      timeZone: "UTC", year: "numeric", month: card.kind === "month" ? "long" : undefined,
    }).format(new Date(start));
  }
  return rangeText(start, end, card.lang);
}

export function draw(canvas: HTMLCanvasElement, card: Card, logoImage: HTMLImageElement, art: Artwork) {
  const { report: r, text: m, lang, kind, filter, title } = card;
  const c = canvas.getContext("2d", { alpha: false });
  if (!c) throw new Error("canvas");
  const accent = accents[r.vendor];
  const tint = "#" + [1, 3, 5].map(i => Math.round(153 + 0.4 * parseInt(accent.slice(i, i + 2), 16)).toString(16)).join("");
  c.setTransform(2, 0, 0, 2, 0, 0);
  backdrop(c, accent, dots[r.champion] ?? accent, art);

  const font = (size: number, weight = 600) => {
    c.font = weight + " " + size + 'px "Segoe UI", system-ui, "AgentCD Sans", sans-serif';
  };
  const text = (value: string, x: number, y: number, size: number, color: string | CanvasGradient = white,
    width = 236, weight = 600, align: CanvasTextAlign = "left") => {
    font(size, weight);
    c.fillStyle = color;
    c.textAlign = align;
    c.fillText(value, x, y, width);
    return Math.min(width, c.measureText(value).width);
  };
  const eyebrow = (value: string, x: number, y: number) => {
    c.letterSpacing = "1.2px";
    text(value.toUpperCase(), x, y, 10.5, muted, 232, 700);
    c.letterSpacing = "0px";
  };
  const dot = (x: number, y: number, color: string) => {
    c.fillStyle = color;
    c.beginPath();
    c.arc(x, y, 3.2, 0, Math.PI * 2);
    c.fill();
  };
  const bar = (x: number, y: number, w: number, color: string) => {
    if (w <= 0) return;
    c.fillStyle = color;
    c.beginPath();
    c.roundRect(x, y, w, 3, Math.min(w, 3) / 2);
    c.fill();
  };
  const count = (n: number) => n.toLocaleString(lang);
  const short = (n: number) => compact(n, lang).join("");
  const money = (n: number) => n > 0 && n < 0.01 ? "< US$0.01" : "US$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  const priced = card.showCost && r.cost !== null;
  const kindLabel = m.kinds[kind];
  font(12, 700);
  const pill = c.measureText(kindLabel).width + 21;
  c.fillStyle = accent + "2c";
  c.strokeStyle = accent + "66";
  c.beginPath();
  c.roundRect(44, 40, pill, 23, 12);
  c.fill();
  c.stroke();
  text(kindLabel, 54, 56, 12, tint, pill - 19, 700);
  text(periodLabel(card), 54 + pill, 56, 12, secondary, 435 - pill);
  eyebrow(r.missingTokens.size ? m.known + " Tokens" : lang === "en" ? "Total tokens" : "Token " + m.total, 44, 95);
  const [big, unit] = r.total ? compact(r.total, lang) : ["—", ""];
  const gradient = c.createLinearGradient(0, 115, 0, 178);
  gradient.addColorStop(0, white);
  gradient.addColorStop(1, "#ffffffc9");
  c.letterSpacing = "-2.6px";
  const width = text(big, 42, 174, 78, gradient, unit ? 191 : 237, 700);
  c.letterSpacing = "0px";
  text(unit, 48 + width, 173, 28, "#ffffffc9", 54, 600);
  if (r.total) text(m.exact.replace("{n}", count(r.total)), 44, 201, 11.5, secondary);
  if (priced) text((r.partialCost ? m.subtotal : m.equiv) + " " + money(r.cost!), 44, 228, 14.5, tint, 236, 700);

  const y = priced ? 254 : 238;
  c.fillStyle = accent;
  c.fillRect(44, y, 2.5, 98);
  eyebrow(m.award[kind], 58, y + 10);
  c.save();
  c.shadowColor = dots[r.champion];
  c.shadowBlur = 10;
  dot(62, y + 28, dots[r.champion]);
  c.restore();
  text(r.champion, 72, y + 33, 14.5, white, 208, 700);
  text(title[0], 58, y + 68, 24, tint, 222, 750);
  text(title[1], 58, y + 92, 12.5, secondary, 222, 500);

  const top = priced ? 380 : 365;
  eyebrow(filter === "all" ? m.agentUsage : m.modelUsage, 44, top);
  const total = filter === "all" ? r.total : r.output;
  const gap = Math.min(54, (533 - top - 22) / Math.max(1, r.breakdown.length - 1));
  r.breakdown.forEach((item, index) => {
    const base = top + 23 + index * gap;
    const color = dots[item.name] ?? (item.name === m.others ? muted : accent);
    dot(47, base - 4, color);
    text(item.name, 58, base, 12.5, white, 151);
    const missing = !item.value && (r.missingTokens.has(item.name) || !r.total);
    text(missing ? "—" : short(item.value), 280, base, 13, white, 68, 700, "right");
    const w = priced ? 158 : 236;
    bar(44, base + 12, w, "#ffffff1e");
    if (total) bar(44, base + 12, w * item.value / total, color);
    if (priced && item.cost > 0) text(money(item.cost), 280, base + 17, 10, muted, 74, 600, "right");
  });

  const stats = [
    [m.requests, count(r.requests)],
    kind === "day" ? [m.output, r.total ? short(r.output) : "—"] : [m.active, kind === "career" ? count(r.days) : r.days + "/" + r.span],
    r.speed !== null ? [m.speed, r.speed.toLocaleString(lang, { maximumFractionDigits: 1 }) + " tok/s"]
      : kind === "day" ? [m.input, r.total ? short(r.input) : "—"] : [m.output, r.total ? short(r.output) : "—"],
  ];
  stats.forEach(([label, value], i) => {
    const x = 44 + i * 80;
    if (i) {
      c.fillStyle = "#ffffff24";
      c.fillRect(x - 9, 565, 0.75, 32);
    }
    text(value, x, 579, 15.5, white, 69, 700);
    text(label, x, 596, 10, secondary, 69, 600);
  });
  c.fillStyle = "#ffffff18";
  c.fillRect(44, 610, 452, 0.75);
  c.drawImage(logoImage, 44, 624, 17, 17);
  text(m.measuredBy, 69, 636, 10.5, secondary, 179);
  text("github.com/HikAr131/AgentCD", 496, 636, 10.5, secondary, 222, 600, "right");
}

import type { SourceId } from "../../bridge/contract";
import type { Locale } from "../../i18n";

export const kinds = ["day", "week", "month", "year", "career"] as const;
export type Kind = (typeof kinds)[number];
export type Filter = "all" | SourceId;
export type Action = "copy" | "save" | "share";
export const names = { codex: "Codex", claude: "Claude", antigravity: "Antigravity" };
export function shareKind(page: string | null) {
  return kinds.find(kind => page === `share-${kind}`);
}

export interface Usage {
  date: string;
  source: SourceId;
  model: string | null;
  input: number;
  output: number;
  requests: number;
  cost: number | null;
  measuredMs: number;
  measuredOutput: number;
}

export interface Report {
  rows: Usage[];
  partial: boolean;
  older: boolean;
}

export function localDate(date = new Date()) {
  return [date.getFullYear(), date.getMonth() + 1, date.getDate()].map(n => String(n).padStart(2, "0")).join("-");
}

function weekStart() {
  type WeekLocale = Intl.Locale & { getWeekInfo?(): { firstDay: number }; weekInfo?: { firstDay: number } };
  const info = new Intl.Locale(navigator.language || "zh-CN") as WeekLocale;
  return (info.getWeekInfo?.() ?? info.weekInfo)?.firstDay ?? 1;
}

// Date-only arithmetic uses UTC to keep the number of calendar days independent of DST.
export function period(kind: Kind, today: string, offset: number, firstWeekday = weekStart()) {
  const date = new Date(today);
  if (kind === "career") return { start: null, end: today };
  if (kind === "week") date.setUTCDate(date.getUTCDate() - (date.getUTCDay() - firstWeekday + 7) % 7);
  if (kind === "month") date.setUTCDate(1);
  if (kind === "year") date.setUTCMonth(0, 1);
  const move = (n: number) => {
    if (kind === "year") date.setUTCFullYear(date.getUTCFullYear() + n);
    else if (kind === "month") date.setUTCMonth(date.getUTCMonth() + n);
    else date.setUTCDate(date.getUTCDate() + n * (kind === "week" ? 7 : 1));
  };
  move(offset);
  const start = date.toISOString().slice(0, 10);
  move(1);
  date.setUTCDate(date.getUTCDate() - 1);
  const end = date.toISOString().slice(0, 10);
  return { start, end: end < today ? end : today };
}

export function rangeText(start: string, end: string, lang: Locale) {
  const format = new Intl.DateTimeFormat(lang, { timeZone: "UTC", year: "numeric", month: "short", day: "numeric" });
  return start === end ? format.format(new Date(start)) : format.formatRange(new Date(start), new Date(end));
}

type Row = { name: string; value: number; cost: number | null };
function append(map: Map<string, Row>, name: string, value: number, cost: number | null) {
  const row = map.get(name) ?? { name, value: 0, cost: 0 };
  row.value += value;
  row.cost = cost === null || row.cost === null ? null : row.cost + cost;
  map.set(name, row);
}

export function summarize(rows: Usage[], range: ReturnType<typeof period>, filter: Filter, unknown: string, others: string) {
  const agents = new Map<string, Row>();
  const models = new Map<string, Row>();
  const days = new Set<string>();
  let start = range.start ?? range.end;
  let input = 0, output = 0, requests = 0, measuredMs = 0, measuredOutput = 0;
  let cost: number | null = 0;
  for (const r of rows) {
    if (r.date > range.end || (range.start && r.date < range.start) || (filter !== "all" && filter !== r.source)) continue;
    if (r.date < start) start = r.date;
    days.add(r.date);
    input += r.input;
    output += r.output;
    requests += r.requests;
    cost = r.cost === null || cost === null ? null : cost + r.cost;
    measuredMs += r.measuredMs;
    measuredOutput += r.measuredOutput;
    append(agents, names[r.source], r.input + r.output, r.cost);
    append(models, r.model ?? unknown, r.output, r.cost);
  }
  if (!days.size) return null;
  const rank = (a: Row, b: Row) => b.value - a.value || a.name.localeCompare(b.name);
  const byCost = (a: Row, b: Row) => (cost === null ? 0 : (b.cost ?? 0) - (a.cost ?? 0)) || rank(a, b);
  const champion = [...agents.values()].sort(byCost)[0].name;
  const model = [...models.values()].sort(byCost)[0].name;
  const breakdown = [...(filter === "all" ? agents : models).values()].sort(rank);
  if (breakdown.length > 4) {
    const extra = new Map<string, Row>();
    for (const row of breakdown.splice(3)) append(extra, others, row.value, row.cost);
    breakdown.push(...extra.values());
  }
  return { start, end: range.end, total: input + output, input, output, requests, cost, champion, model,
    breakdown, days: days.size, span: 1 + (Date.parse(range.end) - Date.parse(start)) / 86400000,
    speed: measuredMs ? measuredOutput * 1000 / measuredMs : null };
}

export type Summary = NonNullable<ReturnType<typeof summarize>>;

export function compact(n: number, lang: Locale) {
  const units: [number, string][] = lang === "en"
    ? [[1e12,"T"], [1e9,"B"], [1e6,"M"], [1e3,"K"]]
    : [[1e12,"万亿"], [1e8,"亿"], [1e4,"万"]];
  const unit = units.find(([base]) => Number(n.toPrecision(3)) >= base);
  if (!unit || (n < unit[0] && unit === units.at(-1))) return [n.toLocaleString(lang), ""];
  return [Number((n / unit[0]).toPrecision(3)).toLocaleString(lang, { minimumSignificantDigits: 3, maximumSignificantDigits: 3 }), unit[1]];
}

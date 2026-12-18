import type { QuotaWindow, ResetStyle } from "../bridge/contract";
import { format, type Messages } from "../i18n";

// Pure reset / age wording. Weekdays and dates use the computer's local time zone.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function startOfDay(ms: number): number {
  const date = new Date(ms);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** Calendar days from `now` to `target` in local time (0 = same day). */
export function calendarDaysAhead(target: number, now: number): number {
  return Math.round((startOfDay(target) - startOfDay(now)) / DAY);
}

export function clockText(ms: number, m: Messages): string {
  const date = new Date(ms);
  const hours = date.getHours();
  const minutes = String(date.getMinutes()).padStart(2, "0");
  if (m.meta.clock === "24h") return `${String(hours).padStart(2, "0")}:${minutes}`;
  return `${hours % 12 || 12}:${minutes} ${hours < 12 ? "AM" : "PM"}`;
}

/** "1月10日" / "Jan 10". */
function dateText(ms: number, m: Messages): string {
  const date = new Date(ms);
  return format(m.time.date, { monthName: m.time.months[date.getMonth()], day: date.getDate() });
}

/** Whether a window's reset time has passed: it then counts as fully restored. */
export function resetPassed(resetsAtMs: number | null, now: number): boolean {
  return resetsAtMs !== null && now >= resetsAtMs;
}

/**
 * "42 分钟后重置", "3 小时 12 分钟后重置" (minutes floored, an exact hour drops them) within a day.
 * Further out, by `style`: "周五 09:00 重置" within the next six calendar days and "12月4日 09:00
 * 重置" from the seventh day on (where the weekday would read as today's); or always the date.
 * Null when there is no reset or it has passed.
 */
export function resetLong(
  resetsAtMs: number | null,
  now: number,
  m: Messages,
  style: ResetStyle = "weekday",
): string | null {
  if (resetsAtMs === null || resetPassed(resetsAtMs, now)) return null;
  const diff = resetsAtMs - now;
  if (diff < DAY) {
    const totalMinutes = Math.floor(diff / MINUTE);
    if (totalMinutes < 1) return m.time.soon;
    if (totalMinutes < 60) return format(m.time.inMinutes, { m: totalMinutes });
    const h = Math.floor(totalMinutes / 60);
    const rest = totalMinutes % 60;
    return rest === 0
      ? format(m.time.inHours, { h })
      : format(m.time.inHoursMinutes, { h, m: rest });
  }
  const time = clockText(resetsAtMs, m);
  if (style === "weekday" && calendarDaysAhead(resetsAtMs, now) <= 6)
    return format(m.time.atWeekday, { day: m.time.weekdays[new Date(resetsAtMs).getDay()], time });
  return format(m.time.atDate, { date: dateText(resetsAtMs, m), time });
}

/** Orb and taskbar wording: "42m", "3h", then "周五" or "12月4日" by `style`. */
export function resetShort(
  resetsAtMs: number | null,
  now: number,
  m: Messages,
  style: ResetStyle = "weekday",
): string | null {
  if (resetsAtMs === null || resetPassed(resetsAtMs, now)) return null;
  const diff = resetsAtMs - now;
  if (diff < HOUR) return format(m.time.shortMinutes, { n: Math.max(1, Math.floor(diff / MINUTE)) });
  if (diff < DAY) return format(m.time.shortHours, { n: Math.floor(diff / HOUR) });
  if (style === "weekday" && calendarDaysAhead(resetsAtMs, now) <= 6)
    return m.time.weekdays[new Date(resetsAtMs).getDay()];
  return dateText(resetsAtMs, m);
}

/**
 * Marks a projected reset (PLAN 4.1): "预计周四 13:00 重置", "预计 3 小时后重置",
 * "Resets Thu 1:00 PM (est.)". A space separates Chinese from a leading digit.
 */
export function estimatedText(text: string, m: Messages): string {
  const before = m.time.estimated.split("{text}")[0];
  const cjk = before.length > 0 && before.charCodeAt(before.length - 1) >= 0x2e80;
  return format(m.time.estimated, { text: (cjk && /^\d/.test(text) ? " " : "") + text });
}

type ResetOf = Pick<QuotaWindow, "resetsAtMs" | "resetEstimated">;

/**
 * `resetLong` of a window, marked when its reset was projected. Compact readouts (`resetShort`)
 * stay unmarked; every full sentence about the reset goes through here.
 */
export function windowResetLong(
  window: ResetOf,
  now: number,
  m: Messages,
  style: ResetStyle = "weekday",
): string | null {
  const text = resetLong(window.resetsAtMs, now, m, style);
  return text && window.resetEstimated ? estimatedText(text, m) : text;
}

/** "3 小时前的数据", only once the data is more than an hour old. */
export function dataAge(observedMs: number | null, now: number, m: Messages): string | null {
  if (observedMs === null) return null;
  const age = now - observedMs;
  if (age <= HOUR) return null;
  if (age < DAY) return format(m.time.dataAgeHours, { n: Math.floor(age / HOUR) });
  return format(m.time.dataAgeDays, { n: Math.floor(age / DAY) });
}

/** "2 分钟前更新" for the sources page. */
export function updatedAgo(observedMs: number | null, now: number, m: Messages): string | null {
  if (observedMs === null) return null;
  const age = Math.max(0, now - observedMs);
  if (age < MINUTE) return m.time.updatedNow;
  if (age < HOUR) return format(m.time.updatedMinutes, { n: Math.floor(age / MINUTE) });
  if (age < DAY) return format(m.time.updatedHours, { n: Math.floor(age / HOUR) });
  return format(m.time.updatedDays, { n: Math.floor(age / DAY) });
}

import timing from "./timing.json";
import type { QuotaWindow, SourceState } from "../bridge/contract";
import { format, type Messages } from "../i18n";
import { resetPassed } from "./time";

export type Tone = "ok" | "low" | "empty";

export function isFresh(source: SourceState, now: number): boolean {
  const at = source.observedMs;
  return (
    source.enabled &&
    source.status === "ok" &&
    !source.error &&
    at != null &&
    at > 0 &&
    at <= now &&
    now - at <= timing.freshMs
  );
}

function valid(window: QuotaWindow): boolean {
  return Number.isFinite(window.usedPercent) && window.usedPercent >= 0 && window.usedPercent <= 100;
}

export function remainingPercent(window: QuotaWindow, now: number): number | null {
  return !valid(window) || resetPassed(window.resetsAtMs, now) ? null : 100 - window.usedPercent;
}

/** Whole percent for display; never shows 0% or 100% for a window that is neither. */
export function displayPercent(remaining: number): number {
  if (remaining > 0 && remaining < 1) return 1;
  if (remaining > 99 && remaining < 100) return 99;
  return Math.round(remaining);
}

export function toneFor(remaining: number, lowThreshold: number): Tone {
  if (remaining <= 0) return "empty";
  if (remaining <= lowThreshold) return "low";
  return "ok";
}

/** Windows the shell sent that carry a usable number; anything else is not shown. */
export function readableWindows(windows: readonly QuotaWindow[]): QuotaWindow[] {
  return windows.filter(valid);
}

/**
 * The window that limits the source right now: the lowest remaining among windows that have not
 * reset. On a tie the later reset wins, because that is when the source is usable again.
 */
export function mostConstrained(windows: readonly QuotaWindow[], now: number): QuotaWindow | null {
  let best: QuotaWindow | null = null;
  let bestRemaining = Infinity;
  for (const window of readableWindows(windows)) {
    const remaining = remainingPercent(window, now);
    if (remaining === null) continue;
    const later =
      best !== null &&
      remaining === bestRemaining &&
      (window.resetsAtMs ?? -Infinity) > (best.resetsAtMs ?? -Infinity);
    if (remaining < bestRemaining || later) {
      best = window;
      bestRemaining = remaining;
    }
  }
  return best;
}

/** A source shows gauges only when it is on, read fine and has at least one usable window. */
export function hasQuota(source: SourceState): boolean {
  return (
    source.enabled && source.status === "ok" && !source.error && readableWindows(source.windows).length > 0
  );
}

function lengthLabel(minutes: number, m: Messages): string {
  if (minutes % 1440 === 0) return format(m.window.days, { n: minutes / 1440 });
  if (minutes % 60 === 0) return format(m.window.hours, { n: minutes / 60 });
  return format(m.window.minutes, { n: minutes });
}

/** "5 小时", "每周", "Fable · 每周", "Gemini · 5 小时", "25 小时", "3 天". */
export function windowLabel(window: QuotaWindow, m: Messages): string {
  let kind: string;
  if (window.kind === "fiveHour") kind = m.window.fiveHour;
  else if (window.kind === "sevenDay" || window.kind === "modelWeek") kind = m.window.sevenDay;
  else if (window.minutes && window.minutes > 0) kind = lengthLabel(window.minutes, m);
  else return window.name ?? m.window.other;
  return window.name ? format(m.window.named, { name: window.name, kind }) : kind;
}

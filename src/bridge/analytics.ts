import type { SourceId, WindowKind } from "./contract";

export type HistoryDays = 7 | 14 | 30;
export type ClearTarget = SourceId | "all";

export interface SeriesKey {
  source: SourceId;
  modelKey: string;
  kind: WindowKind;
  minutes: number;
}

export type Reason =
  | "disabled" | "unavailable" | "stale" | "waiting" | "invalid"
  | "unknownModel" | "unknownPeriod" | "missingReset" | "justStarted"
  | "historyOff" | "storage" | "insufficient" | "interrupted" | "needsUpdate";

export interface Forecast {
  status: "depleted" | "beforeReset" | "untilReset" | "unknown";
  reason: Reason | null;
  samples: number;
  spanMs: number;
  ratePerHour: number | null;
  exhaustedMs: number | null;
  adjusted: boolean;
}

export interface Insight {
  /** Index in the corresponding SourceState.windows. */
  index: number;
  key: SeriesKey | null;
  observedMs: number | null;
  resetsAtMs: number | null;
  usedPercent: number | null;
  evenPercent: number | null;
  ratio: number | null;
  allowance: number | null;
  perDay: boolean;
  reason: Reason | null;
  forecast: Forecast;
}

export interface Insights {
  version: number;
  available: boolean;
  incompatible: boolean;
  /** All selectable series, including retained series absent from the latest reading. */
  series: SeriesKey[];
  items: Insight[];
}

export interface HistoryQuery {
  key: SeriesKey;
  days: HistoryDays;
  date?: string | null;
}

export interface TrendPoint {
  observedMs: number;
  remaining: number;
  resetsAtMs: number | null;
  periodAnchorMs: number | null;
  breakBefore: boolean;
  newPeriod: boolean;
  correction: boolean;
}

export type DayReason = "noSamples" | "singleSample" | "unknownPeriod" | "missingReset" | "noIntervals";
export type HabitHourReason = "insufficientDays" | "insufficientCoverage";

export interface HistoryDay {
  date: string;
  samples: number;
  delta: number | null;
  reason: DayReason | null;
  coveredMs: number;
  durationMs: number;
  gaps: number;
  newPeriods: number;
  corrections: number;
  firstMs: number | null;
  lastMs: number | null;
}

export interface HabitHour {
  hour: number;
  days: number;
  coveredMs: number;
  ratePerHour: number | null;
  reason: HabitHourReason | null;
}

export interface Habits {
  days: number;
  hours: HabitHour[];
}

export interface HistoryResult {
  version: number;
  retainedDays: HistoryDays;
  points: TrendPoint[];
  days: HistoryDay[];
  selected: HistoryDay | null;
  unassigned: number;
  habits: Habits;
}

export interface Cleared {
  version: number;
  deleted: number;
}

export interface HistoryChanged {
  version: number;
}

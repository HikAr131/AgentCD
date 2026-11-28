import type { UpdateError, UpdateStatus } from "../../bridge/contract";
import { format, type Messages } from "../../i18n";

// What the update window and the About row say for a status (通用方案 5.1, PLAN 4.4).

export const MAX_NOTES = 5;

/** "v0.0.2" and "0.0.2" both read as 0.0.2; the copy adds its own "v". */
export function displayVersion(version: string): string {
  return version.trim().replace(/^v(?=\d)/i, "");
}

/** Release notes without list markers or blank lines, at most five, and whether more exist. */
export function visibleNotes(notes: readonly string[]): { shown: string[]; more: boolean } {
  const lines = notes.map((line) => line.replace(/^\s*[-*•·]\s+/, "").trim()).filter(Boolean);
  return { shown: lines.slice(0, MAX_NOTES), more: lines.length > MAX_NOTES };
}

/** Only failures nobody can explain yet offer 反馈问题… (three-class rule, class C). */
export function isReportable(error: UpdateError | null): boolean {
  return error === "unknown";
}

export function updateErrorText(error: UpdateError, m: Messages): string {
  return m.update.errors[error];
}

export type UpdatePhase = "idle" | "downloading" | "installing";

/** In-progress phase; `starting` covers the moment between the click and the shell's first event. */
export function updatePhase(status: UpdateStatus | null, starting: boolean): UpdatePhase {
  if (status?.state === "installing") return "installing";
  if (status?.state === "downloading") return "downloading";
  if (starting && status?.mode !== "download") return "downloading";
  return "idle";
}

export interface AboutLine {
  text: string;
  tone: "quiet" | "accent" | "error";
}

/** The About row's status line, or null when there is nothing to say yet. */
export function aboutLine(status: UpdateStatus | null, checking: boolean, m: Messages): AboutLine | null {
  if (checking || status?.state === "checking") return { text: m.update.checking, tone: "quiet" };
  if (!status) return null;
  if (status.state === "error" && status.error) return { text: updateErrorText(status.error, m), tone: "error" };
  if (status.version && status.state !== "upToDate" && status.state !== "idle")
    return { text: format(m.update.available, { version: displayVersion(status.version) }), tone: "accent" };
  if (status.state === "upToDate") return { text: m.update.upToDate, tone: "quiet" };
  return null;
}

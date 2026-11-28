import type { SourceState } from "../bridge/contract";
import type { CommandFailure } from "../bridge/host";
import { format, type Messages } from "../i18n";

export interface StatusLine {
  text: string;
  tone: "quiet" | "error";
  /** Only for failures nobody can explain yet (three-class rule, class C). */
  reportable: boolean;
}

/** One calm sentence for any source that has nothing to show, saying what happens next. */
export function statusLine(source: SourceState, m: Messages): StatusLine | null {
  const name = m.sources[source.id];
  switch (source.status) {
    case "ok":
      return null;
    case "loading":
      return { text: m.status.loading, tone: "quiet", reportable: false };
    case "notInstalled":
      return { text: m.status.notInstalled[source.id], tone: "quiet", reportable: false };
    case "noData":
      return { text: m.status.noData[source.id], tone: "quiet", reportable: false };
    case "error": {
      const specific = sourceErrorText(source, m);
      if (specific) return { text: specific, tone: "error", reportable: false };
      const kind = source.error?.kind ?? "unknown";
      if (kind === "app") return { text: format(m.status.errorApp, { name }), tone: "error", reportable: false };
      if (kind === "environment")
        return { text: m.status.errorEnvironment[source.id], tone: "error", reportable: false };
      return { text: format(m.status.errorUnknown, { name }), tone: "error", reportable: true };
    }
  }
}

/** A sentence written for this source and error code, when one exists. */
function sourceErrorText(source: SourceState, m: Messages): string | null {
  const code = source.error?.code;
  if (!code) return null;
  const bySource = m.status.errorCodes[source.id as keyof Messages["status"]["errorCodes"]] as
    | Record<string, string>
    | undefined;
  return bySource?.[code] ?? null;
}

/**
 * A toast sentence for a failed command, sorted into the three classes. Codes that have a check
 * the user can do get their own sentence.
 */
export function failureText(what: string, failure: CommandFailure, m: Messages): string {
  const specific = (m.failure.codes as Record<string, string>)[failure.code];
  return format(specific ?? m.failure[failure.kind], { what });
}

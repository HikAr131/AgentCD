import { describeFailure } from "../bridge/host";
import { format, messages } from "../i18n";
import { failureText } from "../logic/sources";
import { showToast } from "../ui/toast";

// Runs a shell command; a failure becomes one toast sorted into the three error classes, and
// only class C (unknown) offers "反馈问题…".

type Reporter = (context: string) => void;
let reporter: Reporter | null = null;

export function setFailureReporter(next: Reporter | null) {
  reporter = next;
}

export async function attempt<T>(what: string, run: () => Promise<T>): Promise<{ ok: true; value: T } | { ok: false }> {
  try {
    return { ok: true, value: await run() };
  } catch (error) {
    const failure = describeFailure(error);
    const m = messages.value;
    const report = reporter;
    showToast(failureText(what, failure, m), {
      tone: "danger",
      action:
        failure.kind === "unknown" && report
          ? {
              label: m.common.reportProblem,
              run: () => report(format(m.feedback.prefill, { name: m.app.name, message: what, code: failure.code })),
            }
          : undefined,
    });
    return { ok: false };
  }
}

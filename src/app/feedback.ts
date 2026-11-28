import { ref } from "vue";
import { showWindow } from "../bridge/commands";

// The feedback dialog lives in the settings window. A class-C failure elsewhere (the panel) hands
// its context over through localStorage, which every AgentCD window shares, then brings Settings
// forward; the settings window picks the request up from the storage event or on focus.

const STORAGE_KEY = "agentcd.feedback-request";
const FRESH_MS = 60_000;

export const FEEDBACK_EMAIL = "hikarios@163.com";
export const FEEDBACK_MAX = 2000;

export interface FeedbackRequest {
  id: number;
  context: string;
}

export const feedbackRequest = ref<FeedbackRequest | null>(null);
let nextId = 1;

/** Open the dialog in this window, optionally prefilled with the failure that led here. */
export function requestFeedback(context = "") {
  feedbackRequest.value = { id: nextId++, context };
}

/** From a window without the dialog: queue the context, then show Settings. */
export async function requestFeedbackElsewhere(context: string) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ context, at: Date.now() }));
  } catch {
    // Without storage the user still lands in Settings, one click from the feedback entry.
  }
  await showWindow("settings");
}

function takePending(): string | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    localStorage.removeItem(STORAGE_KEY);
    const parsed = JSON.parse(raw) as { context?: unknown; at?: unknown };
    if (typeof parsed.at !== "number" || Date.now() - parsed.at > FRESH_MS) return null;
    return typeof parsed.context === "string" ? parsed.context : "";
  } catch {
    return null;
  }
}

export function watchPendingFeedback(): () => void {
  const check = () => {
    const context = takePending();
    if (context !== null) requestFeedback(context);
  };
  const onStorage = (event: StorageEvent) => {
    if (event.key === STORAGE_KEY && event.newValue) check();
  };
  check();
  window.addEventListener("storage", onStorage);
  window.addEventListener("focus", check);
  return () => {
    window.removeEventListener("storage", onStorage);
    window.removeEventListener("focus", check);
  };
}

/** Trim and cap the description the way it is written into the package. */
export function feedbackNote(text: string): string {
  return text.trim().slice(0, FEEDBACK_MAX);
}

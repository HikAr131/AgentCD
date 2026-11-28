import { computed, ref, shallowRef } from "vue";
import * as host from "./commands";
import {
  UPDATE_ERRORS,
  UPDATE_STATES,
  type UpdateError,
  type UpdateStatus,
} from "./contract";
import { describeFailure } from "./host";

// The update status (PLAN 4.4), one copy per window that needs it (settings, update). The shell
// pushes every change as an event; an event that lands while the first query is in flight wins.
// The flags below are this window's own calls still waiting for an answer.

export const updateStatus = shallowRef<UpdateStatus | null>(null);
export const updateChecking = ref(false);
export const updateInstalling = ref(false);
/** Install was asked for and the shell has not reported a new status yet. */
export const updateStarting = ref(false);
export const updateCancelling = ref(false);

/** An update was found and has not been installed yet (also while it downloads or fails). */
export const updateAvailable = computed(() => hasUpdate(updateStatus.value));

export function hasUpdate(status: UpdateStatus | null): boolean {
  return !!status?.version && status.state !== "upToDate" && status.state !== "idle";
}

const isMacHost =
  typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || navigator.userAgent);

function includes<T extends string>(list: readonly T[], value: unknown): value is T {
  return typeof value === "string" && (list as readonly string[]).includes(value);
}

/** Accepts only a well-formed status; anything else is ignored rather than guessed at. */
export function sanitizeStatus(value: unknown): UpdateStatus | null {
  if (!value || typeof value !== "object") return null;
  const record = value as Record<string, unknown>;
  if (!includes(UPDATE_STATES, record.state) || typeof record.current !== "string") return null;
  const version = typeof record.version === "string" && record.version.trim() ? record.version.trim() : null;
  return {
    state: record.state,
    current: record.current,
    version,
    notes: Array.isArray(record.notes) ? record.notes.filter((line): line is string => typeof line === "string") : [],
    mode: record.mode === "download" ? "download" : "install",
    error: record.error == null ? null : includes(UPDATE_ERRORS, record.error) ? record.error : "unknown",
    cancelled: record.cancelled === true,
  };
}

/** A rejected update command: the shell's code when it is an update error, otherwise unknown. */
export function rejectionCode(error: unknown): UpdateError {
  const { code } = describeFailure(error);
  return includes(UPDATE_ERRORS, code) ? code : "unknown";
}

let serial = 0;

function accept(value: unknown) {
  const next = sanitizeStatus(value);
  if (!next) return;
  serial++;
  updateStatus.value = next;
  updateStarting.value = false;
  if (next.state !== "downloading") updateCancelling.value = false;
}

function fail(error: unknown) {
  const base: UpdateStatus = updateStatus.value ?? {
    state: "idle",
    current: __APP_VERSION__,
    version: null,
    notes: [],
    mode: isMacHost ? "download" : "install",
    error: null,
    cancelled: false,
  };
  accept({ ...base, state: "error", error: rejectionCode(error), cancelled: false });
}

let connected: Promise<void> | null = null;
let stop: (() => void) | null = null;

export function connectUpdate(): Promise<void> {
  connected ??= (async () => {
    try {
      stop = await host.onUpdate(accept);
    } catch {
      stop = null;
    }
    const before = serial;
    try {
      const status = await host.getUpdateStatus();
      if (serial === before) accept(status);
    } catch {
      // The event stream still fills the status in; the About row falls back to app_info.
    }
  })();
  return connected;
}

/** Manual check (关于 → 检查更新). Failures are written into the status, never thrown. */
export async function checkUpdates(): Promise<UpdateStatus | null> {
  if (updateChecking.value) return updateStatus.value;
  updateChecking.value = true;
  try {
    accept(await host.checkForUpdate());
  } catch (error) {
    fail(error);
  } finally {
    updateChecking.value = false;
  }
  return updateStatus.value;
}

/** Install (Windows) or open the release page (macOS). Resolves once the shell answers. */
export async function startUpdate(): Promise<UpdateStatus | null> {
  if (updateInstalling.value) return updateStatus.value;
  updateInstalling.value = true;
  updateStarting.value = true;
  try {
    accept(await host.installUpdate());
  } catch (error) {
    fail(error);
  } finally {
    updateInstalling.value = false;
    updateStarting.value = false;
  }
  return updateStatus.value;
}

/** Stays "cancelling" until the status leaves downloading, so the button cannot be pressed twice. */
export async function cancelDownload(): Promise<boolean> {
  if (updateCancelling.value) return false;
  updateCancelling.value = true;
  let accepted = false;
  try {
    accepted = (await host.cancelUpdate()) === true;
  } catch {
    accepted = false;
  }
  if (!accepted || updateStatus.value?.state !== "downloading") updateCancelling.value = false;
  return accepted;
}

/** Test helper: forget the subscription and status so the next mount starts clean. */
export function disconnectUpdate() {
  stop?.();
  stop = null;
  connected = null;
  serial = 0;
  updateStatus.value = null;
  updateChecking.value = false;
  updateInstalling.value = false;
  updateStarting.value = false;
  updateCancelling.value = false;
}

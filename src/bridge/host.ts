import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// Inside Tauri every call goes to the Rust shell; in a plain browser (dev review, tests) the
// same calls go to an in-memory mock with realistic data, loaded on demand.

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const nativeHost = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export interface MockHost {
  invoke(command: string, args?: Record<string, unknown>): Promise<unknown>;
  listen(event: string, handler: (payload: unknown) => void): () => void;
}

let mockHost: Promise<MockHost> | null = null;

export function loadMock(): Promise<MockHost> {
  mockHost ??= import("./mock").then((module) => module.createMockHost(window.location.search));
  return mockHost;
}

/** Tests swap the mock scenario between mounts. */
export function resetMock() {
  mockHost = null;
}

export async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (nativeHost) return invoke<T>(command, args);
  return (await loadMock()).invoke(command, args) as Promise<T>;
}

export async function subscribe<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  if (nativeHost) return listen<T>(event, (message) => handler(message.payload));
  return (await loadMock()).listen(event, handler as (payload: unknown) => void);
}

/** A failed command, sorted by the three-class error rule. */
export interface CommandFailure {
  kind: "app" | "environment" | "unknown";
  code: string;
}

// The shell rejects commands with short string codes (src-tauri/src/commands.rs). Codes with
// evidence of whose problem it is are sorted here; everything else stays "unknown".
const CODE_KINDS: Record<string, CommandFailure["kind"]> = {
  unknownSource: "app",
  unknownPage: "app",
  unknownWindow: "app",
  unknownLink: "app",
  invalidSize: "app",
  noOrb: "app",
  nothingSaved: "app",
  windowFailed: "unknown",
  menuFailed: "unknown",
  autostartFailed: "environment",
  saveFailed: "environment",
  openFailed: "environment",
  missing: "environment",
};

export function describeFailure(error: unknown): CommandFailure {
  if (error && typeof error === "object") {
    const record = error as Record<string, unknown>;
    const kind = record.kind;
    const code = typeof record.code === "string" ? record.code : "";
    if (kind === "app" || kind === "environment" || kind === "unknown")
      return { kind, code: code || "unspecified" };
    if (code) return { kind: "unknown", code };
  }
  if (typeof error === "string" && error) {
    const code = error.slice(0, 80);
    const kind = CODE_KINDS[code] ?? (code.startsWith("invalid:") ? "app" : "unknown");
    return { kind, code };
  }
  return { kind: "unknown", code: "unspecified" };
}

import timing from "../logic/timing.json";
import { computed, ref, shallowRef, watch } from "vue";
import * as host from "./commands";
import { describeFailure, type CommandFailure } from "./host";
import type { AppState, Settings, SettingsPatch, SourceId, SourceState } from "./contract";
import { disconnectUpdate } from "./update";

// One reactive copy of the shell's state per window. Events are subscribed before the first
// query so nothing published in between is lost; the newer snapshot wins.

export const appState = shallowRef<AppState | null>(null);
export const settings = shallowRef<Settings | null>(null);
export const connectionFailure = shallowRef<CommandFailure | null>(null);

/** Wall clock for countdowns, ticking on minute boundaries. */
export const now = ref(Date.now());

export const lowThreshold = computed(() => settings.value?.lowThreshold ?? 20);
export const resetStyle = computed(() => settings.value?.resetStyle ?? "weekday");
export const sources = computed<SourceState[]>(() => appState.value?.sources ?? []);
export const enabledSources = computed(() => sources.value.filter((item) => item.enabled));
export const anyRefreshing = computed(() => sources.value.some((item) => item.enabled && item.refreshing));

function applyState(next: AppState) {
  const current = appState.value;
  if (!current || next.updatedMs >= current.updatedMs) {
    appState.value = next;
    tick();
  }
}

let tickTimer: ReturnType<typeof setTimeout> | undefined;
export function tick() {
  now.value = Date.now();
  clearTimeout(tickTimer);
  let delay = 60_000 - (now.value % 60_000) + 250;
  const pause = settings.value?.pause;
  if (pause?.mode === "until" && pause.untilMs > now.value)
    delay = Math.min(delay, pause.untilMs - now.value);
  for (const source of enabledSources.value) {
    for (const end of [
      source.observedMs && source.observedMs + timing.freshMs + 1,
      source.observedMs && source.observedMs + timing.forecastMs + 1,
      ...source.windows.map((w) => w.resetsAtMs),
    ]) {
      if (end && end > now.value) delay = Math.min(delay, end - now.value);
    }
  }
  tickTimer = setTimeout(tick, delay);
}

let connected: Promise<void> | null = null;
const disposers: (() => void)[] = [];

export function connect(): Promise<void> {
  connected ??= (async () => {
    tick();
    const onVisible = () => {
      if (document.visibilityState === "visible") tick();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", tick);
    disposers.push(
      watch(() => settings.value?.pause, tick),
      () => document.removeEventListener("visibilitychange", onVisible),
      () => window.removeEventListener("focus", tick),
      await host.onState(applyState),
      await host.onSettings((next) => (settings.value = next)),
    );
    const [state, prefs] = await Promise.allSettled([host.getState(), host.getSettings()]);
    if (state.status === "fulfilled") applyState(state.value);
    else connectionFailure.value = describeFailure(state.reason);
    if (prefs.status === "fulfilled") settings.value ??= prefs.value;
  })();
  return connected;
}

/** Test helper: forget subscriptions and data so the next mount starts clean. */
export function disconnect() {
  disposers.splice(0).forEach((dispose) => dispose());
  clearTimeout(tickTimer);
  connected = null;
  appState.value = null;
  settings.value = null;
  connectionFailure.value = null;
  disconnectUpdate();
}

/**
 * Optimistic: the switch moves at once. If the shell refuses, the settings are read back from it
 * rather than restored from this call's snapshot, which could undo another change that saved in
 * the meantime.
 */
export async function updateSettings(patch: SettingsPatch): Promise<void> {
  const previous = settings.value;
  if (previous)
    settings.value = {
      ...previous,
      ...patch,
      sources: { ...previous.sources, ...(patch.sources ?? {}) },
      schemaVersion: 2,
    };
  try {
    const next = await host.patchSettings(patch);
    if (next) settings.value = next;
  } catch (error) {
    try {
      settings.value = await host.getSettings();
    } catch {
      settings.value = previous;
    }
    throw error;
  }
}

export function setSourceEnabled(id: SourceId, enabled: boolean) {
  return updateSettings({ sources: { [id]: enabled } });
}

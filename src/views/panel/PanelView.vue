<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { attempt, setFailureReporter } from "../../app/actions";
import { requestFeedbackElsewhere } from "../../app/feedback";
import { fitPanel, hidePanel, onPanelShown, quitApp, refresh, showWindow } from "../../bridge/commands";
import {
  anyRefreshing,
  appState,
  connect,
  connectionFailure,
  enabledSources,
  lowThreshold,
  now,
  settings,
  tick,
  updateSettings,
} from "../../bridge/store";
import { format, messages } from "../../i18n";
import UiButton from "../../ui/UiButton.vue";
import UiIconButton from "../../ui/UiIconButton.vue";
import SourceSection from "./SourceSection.vue";

// The tray popover answers one question: how much does each agent have left, and when does it
// come back. The window itself is the only surface; sections are split by hairlines, no cards.
const MAX_HEIGHT = 560;

const frame = ref<HTMLElement | null>(null);
const header = ref<HTMLElement | null>(null);
const content = ref<HTMLElement | null>(null);
const footer = ref<HTMLElement | null>(null);
const scrolled = ref(false);
const loaded = computed(() => appState.value !== null);
const orbVisible = computed(() => settings.value?.orbVisible ?? false);
const m = messages;

let observer: ResizeObserver | null = null;
let lastHeight = 0;
const disposers: (() => void)[] = [];

function measure() {
  const total =
    (header.value?.offsetHeight ?? 0) + (content.value?.offsetHeight ?? 0) + (footer.value?.offsetHeight ?? 0);
  const height = Math.ceil(Math.min(total, MAX_HEIGHT));
  if (height > 0 && height !== lastHeight) {
    lastHeight = height;
    void fitPanel(height).catch(() => undefined);
  }
}

function playEntrance() {
  const element = frame.value;
  if (!element || typeof element.animate !== "function") return;
  const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  element.animate(
    reduced
      ? [{ opacity: 0 }, { opacity: 1 }]
      : [
          { opacity: 0, transform: "scale(0.98)" },
          { opacity: 1, transform: "scale(1)" },
        ],
    { duration: 160, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
  );
}

function onKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  void hidePanel().catch(() => undefined);
}

function onScroll(event: Event) {
  scrolled.value = (event.target as HTMLElement).scrollTop > 0;
}

function toggleOrb() {
  void attempt(m.value.failure.settings, () => updateSettings({ orbVisible: !orbVisible.value }));
}

function report(context: string) {
  void requestFeedbackElsewhere(context);
}

onMounted(async () => {
  setFailureReporter(report);
  document.addEventListener("keydown", onKeydown);
  observer = new ResizeObserver(measure);
  for (const element of [header.value, content.value, footer.value]) if (element) observer.observe(element);
  disposers.push(
    await onPanelShown(() => {
      tick();
      void nextTick(playEntrance);
    }),
  );
  await connect();
});

onBeforeUnmount(() => {
  setFailureReporter(null);
  document.removeEventListener("keydown", onKeydown);
  observer?.disconnect();
  disposers.forEach((dispose) => dispose());
});
</script>

<template>
  <div ref="frame" class="panel">
    <header ref="header" class="panel__head" :class="{ 'is-scrolled': scrolled }">
      <h1 class="panel__title">{{ m.app.name }}</h1>
      <UiIconButton
        icon="refresh"
        :label="anyRefreshing ? m.panel.refreshing : m.panel.refresh"
        :spinning="anyRefreshing"
        @click="attempt(m.failure.connection, () => refresh())"
      />
    </header>

    <div class="panel__body" @scroll.passive="onScroll">
      <div ref="content" class="panel__content">
        <p v-if="!loaded && connectionFailure" class="panel__note">
          {{ format(m.failure[connectionFailure.kind], { what: m.failure.connection }) }}
          <UiButton
            v-if="connectionFailure.kind === 'unknown'"
            variant="plain"
            class="panel__note-action"
            @click="
              report(format(m.feedback.prefill, { name: m.app.name, message: m.failure.connection, code: connectionFailure.code }))
            "
          >
            {{ m.common.reportProblem }}
          </UiButton>
        </p>
        <p v-else-if="!loaded" class="panel__note">{{ m.status.loading }}</p>
        <div v-else-if="enabledSources.length === 0" class="panel__note">
          <p>{{ m.panel.allDisabled }}</p>
          <UiButton variant="plain" class="panel__note-action" @click="attempt(m.failure.window, () => showWindow('settings', 'sources'))">
            {{ m.panel.openSources }}
          </UiButton>
        </div>
        <template v-else>
          <SourceSection
            v-for="source in enabledSources"
            :key="source.id"
            :source="source"
            :now="now"
            :low-threshold="lowThreshold"
            @report="report"
          />
        </template>
      </div>
    </div>

    <footer ref="footer" class="panel__foot">
      <button
        type="button"
        class="orb-toggle"
        :aria-pressed="orbVisible ? 'true' : 'false'"
        :disabled="!settings"
        @click="toggleOrb"
      >
        <span class="orb-toggle__dot" aria-hidden="true" />
        {{ m.panel.orb }}
      </button>
      <span class="panel__spacer" />
      <UiButton variant="plain" @click="attempt(m.failure.window, () => showWindow('settings'))">
        {{ m.panel.settings }}
      </UiButton>
      <UiButton variant="plain" @click="attempt(m.failure.quit, () => quitApp())">{{ m.panel.quit }}</UiButton>
    </footer>
  </div>
</template>

<style scoped>
.panel {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  background: var(--bg-panel);
  transform-origin: center;
}
.panel__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-shrink: 0;
  height: 44px;
  padding: 0 var(--space-2) 0 var(--space-4);
  box-shadow: 0 1px 0 transparent;
  transition: box-shadow var(--duration-base) var(--ease-out);
}
.panel__head.is-scrolled {
  box-shadow: 0 1px 0 var(--separator);
}
.panel__title {
  font-size: var(--text-body);
  line-height: var(--leading-body);
  color: var(--muted);
}
.panel__body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.panel__content {
  display: flow-root;
}
.panel__content > .source + .source {
  border-top: 1px solid var(--separator);
  margin: 0 var(--space-4);
  padding-left: 0;
  padding-right: 0;
}
.panel__content > .source:first-child {
  padding-top: 2px;
}
.panel__note {
  display: grid;
  justify-items: start;
  gap: var(--space-1);
  padding: var(--space-2) var(--space-4) var(--space-4);
  color: var(--muted);
}
.panel__note-action {
  margin-left: calc(-1 * var(--space-2));
  color: var(--accent-text);
}
.panel__foot {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  flex-shrink: 0;
  height: 48px;
  padding: 0 var(--space-2) 0 var(--space-3);
  border-top: 1px solid var(--separator);
}
.panel__spacer {
  flex: 1;
}
.orb-toggle {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: var(--control-height);
  padding: 0 var(--space-3) 0 10px;
  border-radius: var(--radius-pill);
  background: var(--fill-press);
  color: var(--muted);
  white-space: nowrap;
  transition:
    background-color var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out),
    transform var(--duration-press) var(--ease-out);
}
.orb-toggle:hover:not(:disabled) {
  background: color-mix(in srgb, var(--text) 12%, transparent);
  color: var(--text);
}
.orb-toggle:active:not(:disabled) {
  transform: scale(var(--press-scale));
}
.orb-toggle[aria-pressed="true"] {
  background: var(--accent-tint);
  color: var(--accent-text);
}
.orb-toggle[aria-pressed="true"]:hover:not(:disabled) {
  background: color-mix(in srgb, var(--accent) 22%, transparent);
}
.orb-toggle:disabled {
  opacity: 0.45;
}
.orb-toggle__dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1.5px currentColor;
  transition: background-color var(--duration-fast) var(--ease-out);
}
.orb-toggle[aria-pressed="true"] .orb-toggle__dot {
  background: var(--accent);
  box-shadow: none;
}
</style>

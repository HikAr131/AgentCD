<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";
import logoUrl from "../../assets/brand/logo-128.png";
import { currentWindow } from "../../app/environment";
import { requestFeedbackElsewhere } from "../../app/feedback";
import { fitUpdate, openExternal } from "../../bridge/commands";
import { describeFailure } from "../../bridge/host";
import { connect } from "../../bridge/store";
import {
  cancelDownload,
  connectUpdate,
  startUpdate,
  updateCancelling,
  updateStarting,
  updateStatus,
} from "../../bridge/update";
import { format, messages } from "../../i18n";
import { failureText } from "../../logic/sources";
import UiButton from "../../ui/UiButton.vue";
import UiIcon from "../../ui/UiIcon.vue";
import { aboutLine, displayVersion, isReportable, updateErrorText, updatePhase, visibleNotes } from "./update-copy";

// The update prompt (通用方案 5.1, PLAN 4.4): a small frameless window, 420 wide, as tall as its
// content. The app icon says whose update this is; the copy and the button states follow the
// shared reference page. Esc and 稍后再说 close it, except while an update is running.
const m = messages;
const id = useId();
const frame = ref<HTMLElement | null>(null);
const content = ref<HTMLElement | null>(null);
const ready = ref(false);
const opening = ref(false);
const linkFailure = ref("");

const status = updateStatus;
const offer = computed(() => (status.value?.version ? displayVersion(status.value.version) : null));
const current = computed(() => displayVersion(status.value?.current ?? __APP_VERSION__));
const downloadMode = computed(() => status.value?.mode === "download");
const phase = computed(() => updatePhase(status.value, updateStarting.value));
const inProgress = computed(() => phase.value !== "idle");
const notes = computed(() => visibleNotes(offer.value ? (status.value?.notes ?? []) : []));
const error = computed(() => (status.value?.state === "error" ? status.value.error : null));
const errorText = computed(() => (error.value ? updateErrorText(error.value, m.value) : ""));
const cancelled = computed(() => status.value?.state === "available" && status.value.cancelled);

const title = computed(() =>
  offer.value ? format(m.value.update.title, { version: offer.value }) : format(m.value.update.current, { version: current.value }),
);
const lead = computed(() => {
  if (offer.value) return format(m.value.update.lead, { current: current.value });
  return aboutLine(status.value, false, m.value)?.text ?? m.value.update.upToDate;
});
const footnote = computed(() => (downloadMode.value ? m.value.update.footDownload : m.value.update.footInstall));
const primaryLabel = computed(() => {
  if (phase.value === "installing") return m.value.update.restarting;
  if (phase.value === "downloading") return m.value.update.downloading;
  return downloadMode.value ? m.value.update.download : m.value.update.install;
});
/** Announced politely; errors announce themselves through role="alert". */
const liveText = computed(() => {
  if (inProgress.value) return primaryLabel.value;
  if (cancelled.value) return m.value.update.cancelled;
  return "";
});

let observer: ResizeObserver | null = null;
let lastHeight = 0;

function measure() {
  const element = content.value;
  if (!element) return;
  const height = Math.ceil(element.getBoundingClientRect().height);
  if (height <= 0 || height === lastHeight) return;
  lastHeight = height;
  void fitUpdate(height).catch(() => undefined);
}

function close() {
  void currentWindow.close().catch(() => undefined);
}

function later() {
  if (!inProgress.value) close();
}

async function primary() {
  if (!offer.value) return close();
  if (inProgress.value || opening.value) return;
  linkFailure.value = "";
  if (!downloadMode.value) {
    void startUpdate();
    return;
  }
  opening.value = true;
  const result = await startUpdate();
  opening.value = false;
  if (result && result.state !== "error") close();
}

function cancel() {
  void cancelDownload();
}

async function openReleases() {
  linkFailure.value = "";
  try {
    await openExternal("releases");
  } catch (failure) {
    linkFailure.value = failureText(m.value.failure.external, describeFailure(failure), m.value);
  }
}

function report() {
  void requestFeedbackElsewhere(
    format(m.value.feedback.prefill, { name: m.value.app.name, message: errorText.value, code: `update:${error.value}` }),
  ).catch(() => undefined);
}

function onKeydown(event: KeyboardEvent) {
  if (event.defaultPrevented || event.isComposing) return;
  if (event.key === "Escape") {
    event.preventDefault();
    later();
    return;
  }
  if (event.key !== "Enter" || event.repeat || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
  // A focused button or link answers Enter itself; anywhere else Enter is the default button.
  const target = event.target;
  if (target instanceof Element && target.closest("button, a, input, textarea, select, [role='button']")) return;
  event.preventDefault();
  void primary();
}

// A button that turns busy loses keyboard focus; keep it inside the dialog instead of the void.
watch(inProgress, async (running) => {
  if (!running) return;
  await nextTick();
  const active = document.activeElement;
  if (!active || active === document.body || (active instanceof HTMLButtonElement && active.disabled))
    frame.value?.focus({ preventScroll: true });
});

onMounted(async () => {
  document.addEventListener("keydown", onKeydown);
  await Promise.all([connect(), connectUpdate()]);
  ready.value = true;
  await nextTick();
  if (content.value) {
    observer = new ResizeObserver(measure);
    observer.observe(content.value);
  }
  measure();
  frame.value?.focus({ preventScroll: true });
});

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown);
  observer?.disconnect();
});
</script>

<template>
  <div
    ref="frame"
    class="update"
    role="dialog"
    tabindex="-1"
    :aria-labelledby="`${id}-icon ${id}-title`"
    :aria-describedby="`${id}-lead`"
    :aria-busy="inProgress ? 'true' : undefined"
  >
    <div v-if="ready" ref="content" class="update__content">
      <img :id="`${id}-icon`" class="update__icon" :src="logoUrl" :alt="m.app.name" width="40" height="40" data-tauri-drag-region />
      <header class="update__head" data-tauri-drag-region="deep">
        <h1 :id="`${id}-title`" class="update__title num">{{ title }}</h1>
        <p :id="`${id}-lead`" class="update__lead num">{{ lead }}</p>
      </header>

      <div class="update__body">
        <section v-if="notes.shown.length" class="update__notes" :aria-labelledby="`${id}-notes`">
          <h2 :id="`${id}-notes`" class="update__notes-title">{{ m.update.notesTitle }}</h2>
          <ul class="update__list selectable">
            <li v-for="(note, index) in notes.shown" :key="index">{{ note }}</li>
          </ul>
          <button v-if="notes.more" type="button" class="update__more" :aria-label="m.update.moreNotesAria" @click="openReleases">
            {{ m.update.moreNotes }}<UiIcon name="external" :size="12" />
          </button>
        </section>

        <div v-if="offer && error" class="update__error" role="alert">
          <UiIcon name="warning" :size="14" class="update__error-icon" />
          <p class="update__error-text selectable">{{ errorText }}</p>
          <UiButton v-if="isReportable(error)" variant="plain" class="update__report" @click="report">
            {{ m.common.reportProblem }}
          </UiButton>
        </div>
        <p v-else-if="cancelled" class="update__foot">{{ m.update.cancelled }}</p>
        <p v-else-if="offer" class="update__foot">{{ footnote }}</p>
        <p v-if="linkFailure" class="update__foot update__foot--error" role="alert">{{ linkFailure }}</p>

        <div v-if="inProgress" class="update__progress" role="progressbar" :aria-label="primaryLabel">
          <span />
        </div>
      </div>

      <footer class="update__actions">
        <template v-if="offer">
          <UiButton
            v-if="phase === 'downloading'"
            :busy="updateCancelling"
            :busy-label="m.update.cancelling"
            data-action="cancel"
            @click="cancel"
          >
            {{ m.update.cancelDownload }}
          </UiButton>
          <UiButton v-else-if="phase === 'idle'" data-action="later" @click="later">{{ m.update.later }}</UiButton>
          <UiButton
            variant="primary"
            class="update__primary"
            :class="{ 'is-tracked': inProgress }"
            :busy="inProgress || opening"
            :busy-label="inProgress ? primaryLabel : undefined"
            data-action="primary"
            @click="primary"
          >
            {{ primaryLabel }}
          </UiButton>
        </template>
        <UiButton v-else data-action="primary" @click="close">{{ m.common.close }}</UiButton>
      </footer>
      <p class="sr-only" aria-live="polite">{{ liveText }}</p>
    </div>
  </div>
</template>

<style scoped>
.update {
  width: 100%;
  height: 100%;
  overflow-y: auto;
  overscroll-behavior: contain;
  background: var(--bg-sheet);
}
.update:focus {
  outline: none;
}
/* Icon in its own column, everything else aligned to the text (macOS alert layout). */
.update__content {
  display: grid;
  grid-template-columns: 40px minmax(0, 1fr);
  column-gap: var(--space-4);
  align-items: start;
  padding: var(--space-5);
}
.update__icon {
  grid-row: 1 / span 2;
  width: 40px;
  height: 40px;
}
.update__head {
  grid-column: 2;
  display: grid;
  gap: var(--space-1);
  min-width: 0;
  padding-top: 1px;
}
.update__title {
  font-size: var(--text-headline);
  line-height: var(--leading-headline);
  color: var(--text);
  overflow-wrap: anywhere;
}
.update__lead {
  color: var(--muted);
}
.update__body {
  grid-column: 2;
  display: grid;
  gap: var(--space-3);
  min-width: 0;
  margin-top: var(--space-3);
}
.update__notes {
  display: grid;
  gap: 6px;
}
.update__notes-title {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.update__list {
  display: grid;
  gap: var(--space-1);
  padding-left: 18px;
  list-style: disc;
  overflow-wrap: anywhere;
}
.update__list li::marker {
  color: var(--muted);
}
.update__more {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  justify-self: start;
  margin-left: -4px;
  padding: 2px 4px;
  border-radius: 4px;
  color: var(--accent-text);
  transition: background-color var(--duration-fast) var(--ease-out);
}
.update__more:hover {
  background: var(--accent-tint);
}
.update__more:focus-visible {
  outline-offset: 0;
}
.update__foot {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
/* Chinese sentences break at punctuation, not inside a phrase such as 「反馈问题…」. */
.update__foot,
.update__error-text {
  word-break: keep-all;
  overflow-wrap: anywhere;
  text-wrap: balance;
}
.update__foot--error {
  color: var(--danger-text);
}
/* Same shape as the panel's failure rows: danger icon, muted sentence, 反馈问题… under it. */
.update__error {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  column-gap: 6px;
  align-items: start;
  color: var(--muted);
}
.update__error-icon {
  margin-top: 3px;
  color: var(--danger-text);
}
.update__error-text {
  min-width: 0;
}
.update__report {
  grid-column: 2;
  justify-self: start;
  margin: var(--space-1) 0 0 calc(-1 * var(--space-2));
  color: var(--accent-text);
}
.update__progress {
  height: 4px;
  border-radius: 2px;
  background: var(--track);
  overflow: hidden;
}
.update__progress > span {
  display: block;
  width: 40%;
  height: 100%;
  border-radius: 2px;
  background: var(--accent);
  animation: update-slide 1.1s ease-in-out infinite;
}
@keyframes update-slide {
  from {
    transform: translateX(-100%);
  }
  to {
    transform: translateX(250%);
  }
}
.update__actions {
  grid-column: 1 / -1;
  display: flex;
  justify-content: flex-end;
  gap: var(--space-2);
  margin-top: var(--space-5);
}
/* The bar above already shows progress; the button only carries the words. */
.update__primary.is-tracked :deep(.ui-button__spinner) {
  display: none;
}
@media (prefers-reduced-motion: reduce) {
  .update__progress > span {
    width: 100%;
    animation: none;
    opacity: 0.6;
  }
}
</style>

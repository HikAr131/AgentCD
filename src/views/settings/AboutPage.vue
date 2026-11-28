<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import "./about.css";
import logoUrl from "../../assets/brand/logo-128.png";
import githubGlyph from "../../assets/about/github.svg?raw";
import { attempt } from "../../app/actions";
import { isMac } from "../../app/environment";
import { requestFeedback } from "../../app/feedback";
import {
  getAppInfo,
  openExternal,
  openLogs,
  resetData,
  revealDiagnostics,
  saveDiagnostics,
  showWindow,
} from "../../bridge/commands";
import type { AppInfo, ExternalLinkId } from "../../bridge/contract";
import { nativeHost } from "../../bridge/host";
import { checkUpdates, connectUpdate, updateChecking, updateStarting, updateStatus } from "../../bridge/update";
import { format, messages } from "../../i18n";
import UiButton from "../../ui/UiButton.vue";
import UiConfirmDialog from "../../ui/UiConfirmDialog.vue";
import UiGroup from "../../ui/UiGroup.vue";
import UiIcon from "../../ui/UiIcon.vue";
import UiRow from "../../ui/UiRow.vue";
import { showToast } from "../../ui/toast";
import { aboutLine, displayVersion, isReportable, updatePhase } from "../update/update-copy";
import AboutAuthor from "./AboutAuthor.vue";

// 关于: which version this is and how to keep it healthy, the author's platforms, then the
// disclaimer. Maintenance stays local; nothing here uploads anything.
const emit = defineEmits<{ disclaimer: [] }>();
const m = messages;
const info = ref<AppInfo | null>(null);
const openingLogs = ref(false);
const exporting = ref(false);
const resetOpen = ref(false);
const resetting = ref(false);

const version = computed(() => info.value?.version ?? __APP_VERSION__);
const dataPath = computed(
  () =>
    info.value?.dataDir ??
    (info.value?.platform === "macos" || isMac ? "~/Library/Application Support/AgentCD" : "%APPDATA%\\AgentCD"),
);

const announcement = ref("");
const offer = computed(() => {
  const status = updateStatus.value;
  return status?.version && status.state !== "upToDate" && status.state !== "idle" && status.state !== "checking"
    ? displayVersion(status.version)
    : null;
});
const checkingNow = computed(() => updateChecking.value || updateStatus.value?.state === "checking");
const updatePhaseNow = computed(() => updatePhase(updateStatus.value, updateStarting.value));
const updateLine = computed(() => aboutLine(updateStatus.value, updateChecking.value, m.value));
const updateReportable = computed(
  () => updateStatus.value?.state === "error" && isReportable(updateStatus.value.error),
);

onMounted(async () => {
  void connectUpdate();
  const result = await attempt(m.value.failure.window, getAppInfo);
  if (result.ok) info.value = result.value;
});

async function check() {
  if (checkingNow.value) return;
  announcement.value = "";
  // A manual check that finds a version opens the prompt from the shell (PLAN 4.4).
  const status = await checkUpdates();
  announcement.value = aboutLine(status, false, m.value)?.text ?? "";
}

function openPrompt() {
  void attempt(m.value.failure.window, () => showWindow("update"));
}

function reportUpdate() {
  const status = updateStatus.value;
  requestFeedback(
    format(m.value.feedback.prefill, {
      name: m.value.app.name,
      message: updateLine.value?.text ?? "",
      code: `update:${status?.error ?? "unknown"}`,
    }),
  );
}

async function openLogFolder() {
  if (openingLogs.value) return;
  openingLogs.value = true;
  await attempt(m.value.failure.logs, openLogs);
  openingLogs.value = false;
}

async function exportDiagnostics() {
  if (exporting.value) return;
  exporting.value = true;
  const result = await attempt(m.value.failure.diagnostics, () => saveDiagnostics(""));
  exporting.value = false;
  if (!result.ok) return;
  showToast(format(m.value.settings.about.diagnosticsSaved, { file: result.value.fileName }), {
    action: {
      label: m.value.common.revealInFolder,
      run: () => void attempt(m.value.failure.reveal, revealDiagnostics),
    },
  });
}

function open(id: ExternalLinkId) {
  void attempt(m.value.failure.external, () => openExternal(id));
}

async function confirmReset() {
  if (resetting.value) return;
  resetting.value = true;
  // The shell stops everything, deletes the data folder and quits; the dialog stays busy until then.
  const result = await attempt(m.value.failure.reset, resetData);
  if (!result.ok || !nativeHost) {
    resetting.value = false;
    resetOpen.value = false;
    if (result.ok) showToast(m.value.settings.about.previewNoop);
  }
}
</script>

<template>
  <div class="about">
    <!-- The app, its GitHub project (with the Star invitation) and its issues: one card. -->
    <section class="project" aria-labelledby="about-name">
      <div class="about__identity">
        <img class="about__logo" :src="logoUrl" alt="" width="44" height="44" />
        <div>
          <h2 id="about-name" class="about__name">{{ m.app.name }}</h2>
          <p class="about__version num selectable">{{ format(m.settings.about.version, { version }) }}</p>
        </div>
      </div>
      <ul class="link-group project__links" :aria-label="m.settings.about.project.label">
        <li>
          <button type="button" class="link-row project__row" :aria-label="m.settings.about.project.repoAria" @click="open('repo')">
            <span class="project__glyph" aria-hidden="true" v-html="githubGlyph" />
            <span class="project__text">
              <span class="link-row__label">{{ m.settings.about.project.repo }}</span>
              <span class="project__note">{{ m.settings.about.project.repoNote }}</span>
            </span>
            <UiIcon name="external" :size="12" class="link-row__trail link-row__trail--end" />
          </button>
        </li>
        <li>
          <button type="button" class="link-row project__row" :aria-label="m.settings.about.project.issuesAria" @click="open('issues')">
            <span class="project__glyph" aria-hidden="true"><UiIcon name="feedback" :size="16" /></span>
            <span class="project__text">
              <span class="link-row__label">{{ m.settings.about.project.issues }}</span>
              <span class="project__note">{{ m.settings.about.project.issuesNote }}</span>
            </span>
            <UiIcon name="external" :size="12" class="link-row__trail link-row__trail--end" />
          </button>
        </li>
      </ul>
    </section>

    <UiGroup :label="m.settings.about.maintenanceLabel">
      <!-- Updates (通用方案 5.1): what the last check found and one action; the version itself is in
           the card above, so the row is named like macOS's Software Update. -->
      <UiRow :title="m.update.aboutTitle" data-row="update">
        <template v-if="updateLine" #subtitle>
          <span class="update-line" :class="`is-${updateLine.tone}`">{{ updateLine.text }}</span>
        </template>
        <UiButton v-if="updateReportable" variant="plain" class="update-report" @click="reportUpdate">
          {{ m.common.reportProblem }}
        </UiButton>
        <UiButton
          v-if="offer"
          variant="primary"
          :busy="updatePhaseNow !== 'idle'"
          :busy-label="updatePhaseNow === 'installing' ? m.update.restarting : m.update.downloading"
          data-action="update-open"
          @click="openPrompt"
        >
          {{ updateStatus?.mode === "download" ? m.update.download : m.update.install }}
        </UiButton>
        <UiButton v-else :busy="checkingNow" data-action="update-check" @click="check">{{ m.update.check }}</UiButton>
      </UiRow>
      <UiRow :title="m.settings.about.logsTitle" :subtitle="m.settings.about.logsNote">
        <UiButton :busy="openingLogs" :busy-label="m.common.opening" @click="openLogFolder">
          {{ m.settings.about.openLogs }}
        </UiButton>
        <UiButton :busy="exporting" :busy-label="m.settings.about.exporting" @click="exportDiagnostics">
          {{ m.settings.about.exportDiagnostics }}
        </UiButton>
      </UiRow>
      <template #foot>
        <UiButton variant="danger-plain" @click="resetOpen = true">{{ m.settings.about.resetData }}</UiButton>
      </template>
    </UiGroup>

    <p class="sr-only" aria-live="polite">{{ announcement }}</p>

    <AboutAuthor @open="open" />

    <div class="about__foot">
      <button type="button" class="text-link" @click="emit('disclaimer')">
        {{ m.settings.about.disclaimer }}<UiIcon name="chevron-right" :size="12" />
      </button>
    </div>

    <UiConfirmDialog
      v-model:open="resetOpen"
      :title="m.settings.about.resetTitle"
      :message="format(m.settings.about.resetMessage, { path: dataPath })"
      :confirm-label="m.settings.about.resetConfirm"
      :cancel-label="m.common.cancel"
      :busy="resetting"
      :busy-label="m.settings.about.resetting"
      @confirm="confirmReset"
    />
  </div>
</template>

<style scoped>
.about {
  display: grid;
  gap: var(--space-5);
}
.project {
  border-radius: var(--radius-card);
  background: var(--bg-group);
  box-shadow: 0 0 0 0.5px var(--separator);
}
.about__identity {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-4);
}
.about__logo {
  width: 44px;
  height: 44px;
}
/* The rows sit inside the card: no second surface, a hairline above each row. */
.project__links {
  background: none;
  box-shadow: none;
  border-radius: 0 0 var(--radius-card) var(--radius-card);
}
.project__links > li::before,
.project__links > li + li::before {
  content: "";
  position: absolute;
  z-index: 1;
  top: 0;
  left: 44px;
  right: 0;
  height: 1px;
  background: var(--separator);
  pointer-events: none;
}
.project__links > li:first-child > .link-row {
  border-top-left-radius: 0;
  border-top-right-radius: 0;
}
.project__row {
  min-height: 56px;
  padding-top: var(--space-2);
  padding-bottom: var(--space-2);
}
.project__glyph {
  display: grid;
  flex: none;
  place-items: center;
  width: 16px;
  height: 16px;
  color: var(--muted);
}
.project__glyph :deep(svg) {
  width: 16px;
  height: 16px;
}
.project__text {
  display: grid;
  gap: 2px;
  min-width: 0;
}
.project__note {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.about__name {
  font-size: var(--text-title);
  line-height: var(--leading-title);
}
.update-line {
  word-break: keep-all;
  overflow-wrap: anywhere;
}
.update-line.is-accent {
  color: var(--accent-text);
}
.update-line.is-error {
  color: var(--danger-text);
}
.update-report {
  color: var(--accent-text);
}
.about__version {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
</style>

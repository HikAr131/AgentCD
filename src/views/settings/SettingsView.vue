<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import logoUrl from "../../assets/brand/logo-64.png";
import { setFailureReporter } from "../../app/actions";
import { currentWindow, initialSettingsPage } from "../../app/environment";
import { requestFeedback, watchPendingFeedback } from "../../app/feedback";
import { onNavigate, refresh, showShareMenu } from "../../bridge/commands";
import type { SettingsPage } from "../../bridge/contract";
import { updatedAgo } from "../../logic/time";
import { connect, anyRefreshing, settings, now, enabledSources } from "../../bridge/store";
import { connectUpdate, updateAvailable } from "../../bridge/update";
import { messages } from "../../i18n";
import UiIcon from "../../ui/UiIcon.vue";
import UiToastHost from "../../ui/UiToastHost.vue";
import UiWindowControls from "../../ui/UiWindowControls.vue";
import type { IconName } from "../../ui/icons";
import { copy } from "../../i18n/analysis";
import { attempt } from "../../app/actions";
import UiIconButton from "../../ui/UiIconButton.vue";
import NotificationsPage from "./NotificationsPage.vue";
import AnalyticsPage from "./AnalyticsPage.vue";
import { isPaused } from "./notificationRules";
import AboutPage from "./AboutPage.vue";
import DisclaimerPage from "./DisclaimerPage.vue";
import FeedbackDialog from "./FeedbackDialog.vue";
import GeneralPage from "./GeneralPage.vue";
import SourcesPage from "./SourcesPage.vue";
import ShareDialog from "../share/ShareDialog.vue";
import { shareKind, type Kind } from "../share/report";
import { shareText } from "../../i18n/share";
import { subscribe } from "../../bridge/host";

const m = messages;
const latest = computed(() => {
  const valid = enabledSources.value.map((s) =>
    s.status === "ok" && !s.error && s.observedMs && s.observedMs <= now.value ? s.observedMs : 0,
  );
  const at = Math.max(0, ...valid);
  return at ? updatedAgo(at, now.value, m.value) : null;
});
const page = ref<SettingsPage>(initialSettingsPage());
const share = ref<Kind | undefined>(shareKind(new URLSearchParams(location.search).get("page")));
const shareSession = ref(0);
const lastKind = ref<Kind>(shareKind("share-" + localStorage.getItem("share.kind")) ?? "day");
const subpage = ref<"disclaimer" | null>(null);
const feedbackOpen = ref(false);
const scroller = ref<HTMLElement | null>(null);
const disposers: (() => void)[] = [];

const pages = computed<{ id: SettingsPage; icon: IconName; label: string }[]>(() => [
  { id: "overview", icon: "home", label: m.value.settings.nav.overview },
  { id: "history", icon: "trend", label: m.value.settings.nav.history },
  { id: "habits", icon: "history", label: m.value.settings.nav.habits },
  { id: "notifications", icon: "sound", label: m.value.settings.nav.notifications },
  { id: "sources", icon: "list", label: m.value.settings.nav.sources },
  { id: "general", icon: "settings", label: m.value.settings.nav.general },
  { id: "about", icon: "about", label: m.value.settings.nav.about },
]);
const title = computed(() =>
  subpage.value === "disclaimer" ? m.value.disclaimer.title : m.value.settings.nav[page.value],
);

async function go(next: SettingsPage) {
  share.value = undefined;
  page.value = next;
  subpage.value = null;
  await nextTick();
  scroller.value?.scrollTo({ top: 0 });
}

async function openDisclaimer() {
  subpage.value = "disclaimer";
  await nextTick();
  scroller.value?.scrollTo({ top: 0 });
}

function onNavKey(event: KeyboardEvent, index: number) {
  const moves: Record<string, number> = { ArrowDown: index + 1, ArrowUp: index - 1 };
  if (!(event.key in moves)) return;
  event.preventDefault();
  const list = pages.value;
  const next = list[(moves[event.key] + list.length) % list.length];
  void go(next.id).then(() => document.querySelector<HTMLElement>(`[data-nav="${next.id}"]`)?.focus());
}

onMounted(async () => {
  setFailureReporter(requestFeedback);
  disposers.push(watchPendingFeedback(), await onNavigate(({ page: next }) => {
    if (next.startsWith("share-")) {
      if (share.value === shareKind(next)) shareSession.value++;
      share.value = shareKind(next);
    }
    else void go(next as SettingsPage);
  }));
  disposers.push(await subscribe("agentcd://settings-hidden", () => { share.value = undefined; }));
  await Promise.all([connect(), connectUpdate()]);
});

onBeforeUnmount(() => {
  setFailureReporter(null);
  disposers.forEach((dispose) => dispose());
});
</script>

<template>
  <div class="settings">
    <aside class="sidebar" :aria-label="m.settings.nav.label">
      <div class="sidebar__brand" data-tauri-drag-region="deep">
        <img :src="logoUrl" alt="" width="20" height="20" />
        <span>{{ m.app.name }}</span>
      </div>
      <nav class="sidebar__nav">
        <template v-for="(item, index) in pages" :key="item.id">
          <div v-if="item.id === 'notifications'" class="sidebar__caption">{{ m.settings.nav.label }}</div>
          <button
            type="button"
            class="nav-item"
            :class="{ 'is-active': page === item.id }"
            :data-nav="item.id"
            :aria-current="page === item.id ? 'page' : undefined"
            @click="go(item.id)"
            @keydown="onNavKey($event, index)"
          >
            <UiIcon :name="item.icon" :size="18" />
            <span class="nav-item__label">{{ item.label }}</span>
            <small v-if="item.id === 'notifications' && settings && isPaused(settings.pause, now)">{{
              copy.pause
            }}</small>
            <template v-if="item.id === 'about' && updateAvailable">
              <span class="nav-item__dot" aria-hidden="true" />
              <span class="sr-only">{{ m.update.navBadge }}</span>
            </template>
          </button>
        </template>
      </nav>
      <div class="sidebar__foot">
        <button type="button" class="nav-item" aria-haspopup="dialog" @click="requestFeedback()">
          <UiIcon name="feedback" :size="18" />
          <span class="nav-item__label">{{ m.settings.nav.feedback }}</span>
        </button>
      </div>
    </aside>

    <main class="main">
      <header class="titlebar" data-tauri-drag-region="deep">
        <button
          v-if="subpage"
          type="button"
          class="titlebar__back"
          :aria-label="`${m.common.back} · ${m.settings.nav.about}`"
          :title="m.settings.nav.about"
          @click="subpage = null"
        >
          <UiIcon name="chevron-left" :size="16" />
        </button>
        <span class="titlebar__title" data-tauri-drag-region />
        <UiWindowControls
          class="titlebar__controls"
          :minimize-label="m.settings.windowControls.minimize"
          :close-label="m.settings.windowControls.close"
          :maximize-label="m.settings.windowControls.maximize"
          @maximize="currentWindow.toggleMaximize()"
          @minimize="currentWindow.minimize()"
          @close="currentWindow.close()"
        />
      </header>
      <div ref="scroller" class="content">
        <div class="paper">
          <div class="heading">
            <h1>{{ title }}</h1>
            <UiIconButton
              v-if="page === 'overview' || page === 'history'"
              class="share-action"
              icon="export"
              :label="shareText.title"
              @click="share = lastKind"
              @contextmenu.prevent="attempt(m.failure.window, showShareMenu)"
            />
            <span v-if="page === 'overview' && latest" class="last-update">{{ latest }}</span>
            <UiIconButton
              v-if="page === 'overview' || page === 'sources'"
              icon="refresh"
              :spinning="anyRefreshing"
              :label="m.panel.refresh"
              @click="attempt(m.failure.connection, () => refresh())"
            />
          </div>
          <DisclaimerPage v-if="subpage === 'disclaimer'" />
          <AnalyticsPage
            v-else-if="page === 'overview' || page === 'history' || page === 'habits'"
            :page="page"
            @go="go"
          />
          <NotificationsPage v-else-if="page === 'notifications'" />
          <GeneralPage v-else-if="page === 'general'" />
          <SourcesPage v-else-if="page === 'sources'" @go="go" />
          <AboutPage v-else @disclaimer="openDisclaimer" />
        </div>
      </div>
    </main>

    <FeedbackDialog v-model:open="feedbackOpen" />
    <ShareDialog v-if="share" :key="shareSession" v-model:kind="share" @picked="lastKind = $event" @close="share = undefined" />
    <UiToastHost />
  </div>
</template>

<style scoped>
.settings {
  display: grid;
  grid-template-columns: clamp(184px, 17vw, 204px) minmax(0, 1fr);
  width: 100%;
  height: 100%;
  background: var(--bg-window);
}
.sidebar {
  display: flex;
  flex-direction: column;
  min-height: 0;
  padding: 8px 14px var(--space-3);
  background: var(--bg-sidebar);
  border-right: 1px solid var(--separator);
}
.sidebar__brand {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-shrink: 0;
  height: 68px;
  font-size: 19px;
  padding: 0 var(--space-2);
  color: var(--text);
}
.sidebar__brand img {
  pointer-events: none;
  width: 34px;
  height: 34px;
}
.sidebar__nav {
  display: grid;
  align-content: start;
  gap: 2px;
  flex: 1;
  padding-top: var(--space-1);
}
.sidebar__foot {
  padding-top: var(--space-2);
  border-top: 1px solid var(--separator);
}
.nav-item {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  width: 100%;
  height: 32px;
  padding: 0 10px;
  border-radius: var(--radius-control);
  color: var(--text);
  text-align: left;
  transition:
    background-color var(--duration-fast) var(--ease-out),
    transform var(--duration-press) var(--ease-out);
}
.nav-item .ui-icon {
  color: var(--muted);
}
.nav-item:hover {
  background: var(--fill-hover);
}
.nav-item:active {
  transform: scale(0.98);
}
.nav-item.is-active {
  background: var(--fill-selected);
}
.nav-item.is-active .ui-icon {
  color: var(--text);
}
.nav-item__label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
/* An update is waiting (通用方案 5.1): one small accent dot, no badge count. */
.nav-item__dot {
  flex: none;
  width: 6px;
  height: 6px;
  margin-left: auto;
  border-radius: 50%;
  background: var(--accent);
}
.main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.titlebar {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  flex-shrink: 0;
  height: var(--titlebar-height);
  padding: 0 var(--space-2) 0 var(--space-5);
}
.titlebar__back {
  display: grid;
  place-items: center;
  width: var(--control-height);
  height: var(--control-height);
  margin-left: calc(-1 * var(--space-2));
  border-radius: var(--radius-control);
  color: var(--muted);
  transition: background-color var(--duration-fast) var(--ease-out);
}
.titlebar__back:hover {
  background: var(--fill-hover);
  color: var(--text);
}
.titlebar__title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-headline);
  line-height: var(--leading-headline);
}
.content {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: var(--space-1) var(--space-5) var(--space-5);
  scrollbar-gutter: stable;
}
.sidebar__caption {
  color: var(--muted);
  font-size: var(--text-caption);
  margin: 22px 12px 4px;
}
.sidebar__nav {
  overflow-y: auto;
}
.nav-item {
  min-height: 37px;
}
.nav-item small {
  color: var(--muted);
  margin-left: auto;
}
.content {
  padding-inline: 24px;
}
.paper {
  max-width: 896px;
  margin: 0 auto;
}
.heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 36px;
  margin-bottom: 20px;
}
.share-action {
  margin-left: var(--space-2);
  margin-right: auto;
}
.last-update {
  margin-left: auto;
  margin-right: 12px;
  font-size: var(--text-caption);
  color: var(--muted);
}
.heading h1 {
  font-size: 24px;
  letter-spacing: -0.035em;
  line-height: 1.35;
}
@media (max-height: 680px) {
  .heading {
    margin-bottom: 12px;
  }
  .sidebar__brand {
    height: 54px;
  }
}
</style>

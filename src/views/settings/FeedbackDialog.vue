<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId, watch } from "vue";
import { FEEDBACK_EMAIL, FEEDBACK_MAX, feedbackNote, feedbackRequest } from "../../app/feedback";
import { openExternal, revealDiagnostics, saveDiagnostics } from "../../bridge/commands";
import type { SavedDiagnostics } from "../../bridge/contract";
import { describeFailure } from "../../bridge/host";
import { format, messages } from "../../i18n";
import { failureText } from "../../logic/sources";
import UiButton from "../../ui/UiButton.vue";
import UiDialog from "../../ui/UiDialog.vue";

// 反馈问题 (通用方案 3.7, appendix D): one required sentence first, then save the diagnostics
// package and open the GitHub issues page side by side; email is the fallback for people who
// don't use GitHub. Nothing is uploaded from here.
const open = defineModel<boolean>("open", { required: true });
const m = messages;
const id = useId();
const description = ref("");
const saving = ref(false);
const opening = ref(false);
const revealing = ref(false);
const saved = ref<SavedDiagnostics | null>(null);
const failure = ref("");
const emailOpen = ref(false);
const copied = ref(false);
const copyUnavailable = ref(false);
let copyTimer: ReturnType<typeof setTimeout> | undefined;

const hasDescription = computed(() => description.value.trim().length > 0);
const busy = computed(() => saving.value || opening.value);

watch(open, (value) => {
  if (value) return;
  failure.value = "";
  emailOpen.value = false;
  copied.value = false;
});

watch(feedbackRequest, (request) => {
  if (!request) return;
  description.value = request.context ? `${request.context}\n` : description.value;
  saved.value = null;
  failure.value = "";
  open.value = true;
});

watch(description, () => {
  saved.value = null;
});

async function save() {
  if (!hasDescription.value || busy.value) return;
  saving.value = true;
  failure.value = "";
  const note = feedbackNote(description.value);
  try {
    const result = await saveDiagnostics(note);
    if (feedbackNote(description.value) === note) saved.value = result;
  } catch (error) {
    failure.value = failureText(m.value.failure.diagnostics, describeFailure(error), m.value);
  } finally {
    saving.value = false;
  }
}

async function openIssues() {
  if (!hasDescription.value || busy.value) return;
  opening.value = true;
  failure.value = "";
  try {
    await openExternal("issues");
  } catch (error) {
    failure.value = failureText(m.value.failure.external, describeFailure(error), m.value);
  } finally {
    opening.value = false;
  }
}

async function reveal() {
  if (!saved.value || revealing.value) return;
  revealing.value = true;
  try {
    await revealDiagnostics();
  } catch (error) {
    failure.value = failureText(m.value.failure.reveal, describeFailure(error), m.value);
  } finally {
    revealing.value = false;
  }
}

function legacyCopy(text: string): boolean {
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.append(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand("copy");
  } catch {
    ok = false;
  }
  area.remove();
  return ok;
}

async function copyAddress() {
  clearTimeout(copyTimer);
  let ok = false;
  try {
    await navigator.clipboard.writeText(FEEDBACK_EMAIL);
    ok = true;
  } catch {
    ok = legacyCopy(FEEDBACK_EMAIL);
  }
  copied.value = ok;
  copyUnavailable.value = !ok;
  if (ok) copyTimer = setTimeout(() => (copied.value = false), 1500);
}

onBeforeUnmount(() => clearTimeout(copyTimer));
</script>

<template>
  <UiDialog v-model:open="open" :title="m.feedback.title" :width="480" :persistent="busy">
    <div class="feedback">
      <p class="feedback__intro">{{ m.feedback.intro }}</p>

      <div class="feedback__field">
        <label :for="`${id}-description`" class="feedback__label">{{ m.feedback.descriptionLabel }}</label>
        <p :id="`${id}-hint`" class="feedback__hint">{{ m.feedback.descriptionHint }}</p>
        <textarea
          :id="`${id}-description`"
          v-model="description"
          class="feedback__textarea"
          rows="3"
          autofocus
          :maxlength="FEEDBACK_MAX"
          :placeholder="m.feedback.placeholder"
          :aria-describedby="`${id}-hint ${id}-required`"
          :disabled="busy"
        />
        <div class="feedback__meta">
          <p :id="`${id}-required`" class="feedback__required" role="status">
            {{ hasDescription ? "" : m.feedback.required }}
          </p>
          <span class="feedback__counter num">{{ format(m.feedback.counter, { n: description.length, max: FEEDBACK_MAX }) }}</span>
        </div>
      </div>

      <p v-if="saved" class="feedback__saved" role="status">
        <span class="selectable">{{ format(m.feedback.saved, { file: saved.fileName }) }}</span>
        <UiButton variant="plain" :busy="revealing" :busy-label="m.common.revealing" class="feedback__inline" @click="reveal">
          {{ m.common.revealInFolder }}
        </UiButton>
      </p>
      <p v-if="failure" class="feedback__failure" role="alert">{{ failure }}</p>

      <div class="feedback__actions">
        <UiButton :disabled="busy" @click="open = false">{{ m.common.cancel }}</UiButton>
        <span class="feedback__spacer" />
        <UiButton :busy="saving" :busy-label="m.feedback.saving" :disabled="!hasDescription || opening" @click="save">
          {{ m.feedback.save }}
        </UiButton>
        <UiButton
          variant="primary"
          icon-after="external"
          :busy="opening"
          :busy-label="m.common.opening"
          :disabled="!hasDescription || saving"
          @click="openIssues"
        >
          {{ m.feedback.openIssues }}
        </UiButton>
      </div>

      <section class="feedback__email">
        <button
          type="button"
          class="feedback__email-toggle"
          :aria-expanded="emailOpen ? 'true' : 'false'"
          :aria-controls="`${id}-email`"
          @click="emailOpen = !emailOpen"
        >
          {{ m.feedback.emailToggle }}
        </button>
        <ol v-if="emailOpen" :id="`${id}-email`" class="feedback__steps">
          <li>
            <template v-if="saved">
              <span class="feedback__file selectable">{{ saved.fileName }}</span>
              <UiButton variant="plain" :busy="revealing" :busy-label="m.common.revealing" class="feedback__inline" @click="reveal">
                {{ m.common.revealInFolder }}
              </UiButton>
            </template>
            <template v-else>{{ m.feedback.emailStep1 }}</template>
          </li>
          <li>
            {{ m.feedback.emailStep2Before }}
            <span class="feedback__address selectable" tabindex="0" :aria-label="m.feedback.addressLabel">{{ FEEDBACK_EMAIL }}</span>
            <UiButton v-if="!copyUnavailable" variant="plain" class="feedback__inline" @click="copyAddress">
              {{ copied ? m.common.copied : m.common.copy }}
            </UiButton>{{ m.feedback.emailStep2After }}
          </li>
          <li>{{ m.feedback.emailStep3 }}</li>
        </ol>
      </section>
    </div>
  </UiDialog>
</template>

<style scoped>
.feedback {
  display: grid;
  gap: var(--space-3);
  min-width: 0;
}
.feedback__intro,
.feedback__hint {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.feedback__field {
  display: grid;
  gap: var(--space-1);
}
.feedback__label {
  color: var(--text);
}
.feedback__textarea {
  width: 100%;
  min-height: 76px;
  margin-top: var(--space-1);
  padding: var(--space-2) var(--space-3);
  resize: vertical;
  border: 0;
  border-radius: var(--radius-control);
  background: var(--fill);
  box-shadow: inset 0 0 0 1px var(--stroke);
  color: var(--text);
  line-height: var(--leading-body);
  transition: box-shadow var(--duration-fast) var(--ease-out);
}
.feedback__textarea::placeholder {
  color: var(--muted);
}
.feedback__textarea:focus-visible {
  outline: none;
  box-shadow: inset 0 0 0 1.5px var(--accent);
}
.feedback__meta {
  display: flex;
  justify-content: space-between;
  gap: var(--space-3);
  min-height: var(--leading-caption);
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.feedback__counter {
  flex-shrink: 0;
}
.feedback__saved {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0 var(--space-1);
  color: var(--text);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.feedback__failure {
  color: var(--danger-text);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.feedback__actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  padding-top: var(--space-3);
  border-top: 1px solid var(--separator);
}
.feedback__spacer {
  flex: 1;
}
.feedback__email-toggle {
  padding: var(--space-1) 0;
  border-radius: var(--radius-control);
  color: var(--accent-text);
  text-align: left;
}
.feedback__email-toggle:hover {
  text-decoration: underline;
}
.feedback__steps {
  display: grid;
  gap: var(--space-2);
  margin-top: var(--space-2);
  padding-left: 18px;
  list-style: decimal;
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.feedback__steps ::marker {
  color: var(--muted);
}
.feedback__file,
.feedback__address {
  color: var(--text);
}
.feedback__address {
  border-radius: var(--radius-control);
  cursor: text;
}
.feedback__inline {
  height: 24px;
  margin: 0 2px;
  padding: 0 6px;
  vertical-align: middle;
  color: var(--accent-text);
  font-size: var(--text-caption);
}
</style>

<script setup lang="ts">
import { messages } from "../../i18n";
import { THIRD_PARTY } from "../../legal/components";
import UiIcon from "../../ui/UiIcon.vue";

// AgentCD's own short disclaimer (通用方案 6.1): nature, what it does and the risks, the user's
// responsibility, third-party components with their full licence texts, contact.
const m = messages;
</script>

<template>
  <article class="disclaimer selectable">
    <section v-for="section in m.disclaimer.sections" :key="section.title" class="disclaimer__section">
      <h2 class="disclaimer__heading">{{ section.title }}</h2>
      <p v-for="(paragraph, index) in section.paragraphs" :key="index" class="disclaimer__paragraph">{{ paragraph }}</p>
    </section>

    <section class="disclaimer__section">
      <h2 class="disclaimer__heading">{{ m.disclaimer.componentsTitle }}</h2>
      <p class="disclaimer__paragraph">{{ m.disclaimer.componentsIntro }}</p>
      <ul class="components">
        <li v-for="component in THIRD_PARTY" :key="component.id">
          <details class="component">
            <summary class="component__summary">
              <span class="component__name">{{ component.name }}</span>
              <span class="component__meta num">{{ component.version }} · {{ component.license }}</span>
              <UiIcon name="chevron-right" :size="12" class="component__chevron" />
            </summary>
            <div class="component__body">
              <p v-if="component.id === 'agent-speed'" class="component__note">
                {{ m.disclaimer.agentSpeedNote }} zoefix/agent-speed
              </p>
              <p class="component__note">{{ component.copyright }}</p>
              <template v-for="text in component.texts" :key="text.name">
                <h3 v-if="component.texts.length > 1" class="component__text-name">{{ text.name }}</h3>
                <pre class="component__text">{{ text.text }}</pre>
              </template>
            </div>
          </details>
        </li>
      </ul>
    </section>

    <section class="disclaimer__section">
      <h2 class="disclaimer__heading">{{ m.disclaimer.contactTitle }}</h2>
      <p class="disclaimer__paragraph">{{ m.disclaimer.contact }}</p>
    </section>
  </article>
</template>

<style scoped>
.disclaimer {
  display: grid;
  gap: var(--space-5);
}
.disclaimer__section {
  display: grid;
  gap: var(--space-2);
}
.disclaimer__heading {
  font-size: var(--text-headline);
  line-height: var(--leading-headline);
}
.disclaimer__paragraph {
  color: var(--muted);
  line-height: 1.65;
}
.components {
  border-radius: var(--radius-card);
  background: var(--bg-group);
  box-shadow: 0 0 0 0.5px var(--separator);
}
.components > li + li {
  border-top: 1px solid var(--separator);
}
.component__summary {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  min-height: var(--row-height);
  padding: 0 var(--space-4);
  list-style: none;
  border-radius: var(--radius-card);
  transition: background-color var(--duration-fast) var(--ease-out);
  -webkit-user-select: none;
  user-select: none;
}
.component__summary::-webkit-details-marker {
  display: none;
}
.component__summary:hover {
  background: var(--fill-hover);
}
.component__summary:focus-visible {
  outline: none;
  box-shadow: inset 0 0 0 2px var(--focus-ring);
}
.component__name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.component__meta {
  margin-left: auto;
  flex-shrink: 0;
  color: var(--muted);
  font-size: var(--text-caption);
}
.component__chevron {
  color: var(--muted);
  transition: transform var(--duration-base) var(--ease-out);
}
.component[open] .component__chevron {
  transform: rotate(90deg);
}
.component__body {
  display: grid;
  gap: var(--space-2);
  padding: 0 var(--space-4) var(--space-4);
}
.component__note {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.component__text-name {
  margin-top: var(--space-2);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.component__text {
  max-height: 200px;
  margin: 0;
  padding: var(--space-3);
  overflow: auto;
  border-radius: var(--radius-control);
  background: var(--fill);
  color: var(--muted);
  font-size: 11px;
  line-height: 1.5;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>

<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { messages } from "../../i18n";
import {
  FEATURED,
  PACKAGE_GROUPS,
  loadLicenseTexts,
  loadPackages,
  type PackageGroup,
  type PackageGroupId,
  type ThirdPartyComponent,
} from "../../legal/components";
import UiIcon from "../../ui/UiIcon.vue";

// AgentCD's own short disclaimer (通用方案 6.1): nature, what it does and the risks, the user's
// responsibility, third-party components with their full licence texts, contact.
// The component list is an outline: hand-kept entries first, then one disclosure row per
// registry whose packages appear as indented rows below it. Texts render only while open.
const m = messages;

type Row =
  | { kind: "component"; key: string; component: ThirdPartyComponent; nested: boolean }
  | { kind: "group"; key: string; group: PackageGroup };

const packages = ref<Record<PackageGroupId, ThirdPartyComponent[]> | null>(null);
const texts = reactive<Record<string, string>>({});
const openGroups = reactive(new Set<PackageGroupId>());
const openComponents = reactive(new Set<string>());

const hasTexts = (component: ThirdPartyComponent) => component.texts.every((text) => text.ref in texts);

const rows = computed<Row[]>(() => {
  const list: Row[] = FEATURED.map((component) => ({ kind: "component", key: component.id, component, nested: false }));
  for (const group of PACKAGE_GROUPS) {
    list.push({ kind: "group", key: `group:${group.id}`, group });
    if (!openGroups.has(group.id) || !packages.value) continue;
    for (const component of packages.value[group.id])
      list.push({ kind: "component", key: `${group.id}:${component.id}`, component, nested: true });
  }
  return list;
});

async function toggleGroup(id: PackageGroupId) {
  if (openGroups.delete(id)) return;
  openGroups.add(id);
  try {
    packages.value ??= await loadPackages();
  } catch {
    openGroups.delete(id);
  }
}

async function onComponentToggle(key: string, component: ThirdPartyComponent, event: Event) {
  if (!(event.target as HTMLDetailsElement).open) {
    openComponents.delete(key);
    return;
  }
  openComponents.add(key);
  if (hasTexts(component)) return;
  try {
    Object.assign(texts, await loadLicenseTexts(component.texts.map((text) => text.ref)));
  } catch {
    openComponents.delete(key);
  }
}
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
        <li v-for="row in rows" :key="row.key" :class="{ 'is-nested': row.kind === 'component' && row.nested }">
          <button
            v-if="row.kind === 'group'"
            type="button"
            class="component__summary component__group"
            :class="{ 'is-open': openGroups.has(row.group.id) }"
            :aria-expanded="openGroups.has(row.group.id)"
            :data-group="row.group.id"
            @click="toggleGroup(row.group.id)"
          >
            <span class="component__name">{{ m.disclaimer.groups[row.group.id] }}</span>
            <span class="component__meta num">{{ row.group.count }}</span>
            <UiIcon name="chevron-right" :size="12" class="component__chevron" />
          </button>
          <details
            v-else
            class="component"
            :open="openComponents.has(row.key)"
            @toggle="onComponentToggle(row.key, row.component, $event)"
          >
            <summary class="component__summary">
              <span class="component__name">{{ row.component.name }}</span>
              <span class="component__meta num">{{ row.component.version }} · {{ row.component.license }}</span>
              <UiIcon name="chevron-right" :size="12" class="component__chevron" />
            </summary>
            <div v-if="openComponents.has(row.key)" class="component__body">
              <p v-if="row.component.id === 'agent-speed'" class="component__note">
                {{ m.disclaimer.agentSpeedNote }} zoefix/agent-speed
              </p>
              <p v-if="row.component.copyright" class="component__note">{{ row.component.copyright }}</p>
              <p v-if="row.component.note" class="component__note">{{ row.component.note }}</p>
              <p v-if="row.component.repository" class="component__note component__source">{{ row.component.repository }}</p>
              <template v-if="hasTexts(row.component)">
                <template v-for="text in row.component.texts" :key="text.ref + text.name">
                  <h3 v-if="row.component.texts.length > 1" class="component__text-name">{{ text.name }}</h3>
                  <pre class="component__text">{{ texts[text.ref] }}</pre>
                </template>
              </template>
              <div v-else class="component__text component__text--loading" aria-busy="true"></div>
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
/* minmax(0, 1fr): an open licence text must wrap inside the page, not widen the grid track. */
.disclaimer {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--space-5);
}
.disclaimer__section {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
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
  width: 100%;
  min-height: var(--row-height);
  padding: 0 var(--space-4);
  list-style: none;
  border-radius: var(--radius-card);
  text-align: start;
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
.component[open] > .component__summary .component__chevron,
.component__group.is-open .component__chevron {
  transform: rotate(90deg);
}
.is-nested .component__summary {
  min-height: 36px;
  padding-left: calc(var(--space-4) + var(--space-5));
  border-radius: var(--radius-control);
}
.is-nested .component__body {
  padding-left: calc(var(--space-4) + var(--space-5));
}
.component__body {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--space-2);
  padding: 0 var(--space-4) var(--space-4);
}
.component__note {
  color: var(--muted);
  font-size: var(--text-caption);
  line-height: var(--leading-caption);
}
.component__source {
  overflow-wrap: anywhere;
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
.component__text--loading {
  min-height: 64px;
}
@media (prefers-reduced-motion: reduce) {
  .component__summary,
  .component__chevron {
    transition: none;
  }
}
</style>

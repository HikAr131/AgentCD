<script setup lang="ts">
import { computed } from "vue";
import bilibili from "../../assets/about/bilibili.svg?raw";
import douyin from "../../assets/about/douyin.svg?raw";
import xiaohongshu from "../../assets/about/xiaohongshu.svg?raw";
import type { ExternalLinkId } from "../../bridge/contract";
import { format, messages } from "../../i18n";
import UiIcon from "../../ui/UiIcon.vue";

// The author's platforms under a one-line invitation, without a heading (the GitHub project and its
// issues sit with the app's name at the top of About). Rows open in the browser through the
// shell's allow-list. No donation entry and no links to other products: AgentCD is an open-source
// project (user's decisions 2026-11-27).
defineEmits<{ open: [id: ExternalLinkId] }>();
const m = messages;
const glyphs = { douyin, bilibili, xiaohongshu } as const;

const platforms = computed(() =>
  (["douyin", "bilibili", "xiaohongshu"] as const).map((id) => {
    const copy = m.value.settings.about.author.platforms[id];
    return {
      id,
      glyph: glyphs[id],
      name: copy.name,
      account: copy.account,
      label: format(m.value.settings.about.author.openPlatform, { platform: copy.name, account: copy.account }),
    };
  }),
);
</script>

<template>
  <section class="author" aria-labelledby="about-author-note">
    <p id="about-author-note" class="block-note">{{ m.settings.about.author.note }}</p>

    <ul class="link-group" :aria-label="m.settings.about.author.listLabel">
      <li v-for="platform in platforms" :key="platform.id">
        <button type="button" class="link-row" :aria-label="platform.label" @click="$emit('open', platform.id)">
          <!-- Bundled single-colour SVGs (currentColor); mask ids are unique on this page. -->
          <span class="link-row__brand" aria-hidden="true" v-html="platform.glyph" />
          <span class="link-row__label">{{ platform.name }}</span>
          <span class="link-row__detail">{{ platform.account }}</span>
          <UiIcon name="external" :size="12" class="link-row__trail" />
        </button>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.author {
  display: grid;
  min-width: 0;
}
.author .block-note {
  margin-top: 0;
}
.link-row__brand {
  display: grid;
  place-items: center;
  width: 16px;
  height: 16px;
  color: var(--muted);
}
.link-row__brand :deep(svg) {
  width: 16px;
  height: 16px;
}
</style>

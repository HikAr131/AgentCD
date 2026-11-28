import { computed, ref, watchEffect } from "vue";
import type { LanguagePreference } from "../bridge/contract";
import { en } from "./en";
import { zhCN, type Messages } from "./zh-CN";

export type { Messages };
export type Locale = "zh-CN" | "en";

const dictionaries: Record<Locale, Messages> = { "zh-CN": zhCN, en };

/** Any Chinese system language gets Simplified Chinese until a Traditional dictionary exists. */
export function resolveLocale(preference: LanguagePreference | undefined, systemLanguage: string): Locale {
  if (preference === "zh-CN" || preference === "en") return preference;
  return systemLanguage.toLowerCase().startsWith("zh") ? "zh-CN" : "en";
}

export const languagePreference = ref<LanguagePreference>("system");
export const locale = computed<Locale>(() =>
  resolveLocale(languagePreference.value, typeof navigator === "undefined" ? "zh-CN" : navigator.language),
);
export const messages = computed<Messages>(() => dictionaries[locale.value]);

export function dictionary(value: Locale): Messages {
  return dictionaries[value];
}

export function format(template: string, params: Record<string, string | number> = {}): string {
  return template.replace(/\{(\w+)\}/g, (match, key: string) =>
    params[key] === undefined ? match : String(params[key]),
  );
}

export function percentText(value: number, m: Messages): string {
  return format(m.common.percent, { n: value });
}

export function bindDocumentLanguage() {
  return watchEffect(() => {
    document.documentElement.lang = messages.value.meta.htmlLang;
  });
}

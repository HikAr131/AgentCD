import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { nextTick } from "vue";
import { languagePreference } from "../../src/i18n";
import { FEATURED, PACKAGE_GROUPS, loadLicenseTexts, loadPackages } from "../../src/legal/components";
import DisclaimerPage from "../../src/views/settings/DisclaimerPage.vue";

// The disclaimer's last section lists every shipped component (scripts/build-notices.mjs).

beforeAll(() => {
  languagePreference.value = "zh-CN";
});

let wrapper: VueWrapper | null = null;
afterEach(() => {
  wrapper?.unmount();
  wrapper = null;
});

function row(name: string) {
  const match = wrapper!.findAll("details.component").find((details) => details.find(".component__name").text() === name);
  if (!match) throw new Error(`${name} is not listed`);
  return match;
}

async function openGroup(id: "cargo" | "npm") {
  const toggle = wrapper!.find(`button[data-group="${id}"]`);
  expect(toggle.attributes("aria-expanded")).toBe("false");
  await toggle.trigger("click");
  await vi.waitFor(() => {
    if (!wrapper!.find(".is-nested").exists()) throw new Error("packages not loaded yet");
  });
  expect(toggle.attributes("aria-expanded")).toBe("true");
}

async function expand(name: string) {
  const details = row(name);
  (details.element as HTMLDetailsElement).open = true;
  await details.trigger("toggle");
  await vi.waitFor(() => {
    if (!details.find("pre").exists()) throw new Error("texts not loaded yet");
  });
  await nextTick();
  return details;
}

describe("third-party data", () => {
  it("covers the shipped Rust crates and npm packages with a license and a full text each", async () => {
    const packages = await loadPackages();
    const everything = [...FEATURED, ...packages.cargo, ...packages.npm];
    const refs = everything.flatMap((item) => item.texts.map((text) => text.ref));
    const texts = await loadLicenseTexts(refs);
    expect(Object.keys(texts)).toHaveLength(new Set(refs).size);
    for (const group of PACKAGE_GROUPS) expect(packages[group.id]).toHaveLength(group.count);
    const find = (id: "cargo" | "npm", name: string) => packages[id].find((item) => item.name === name);
    expect(find("cargo", "tauri")?.license).toBe("Apache-2.0 OR MIT");
    expect(find("cargo", "serde")?.license).toBe("MIT OR Apache-2.0");
    expect(find("cargo", "windows-sys")).toBeDefined();
    expect(find("cargo", "objc2")).toBeDefined();
    expect(find("npm", "vue")?.license).toBe("MIT");
    expect(find("npm", "@tauri-apps/api")?.license).toBe("Apache-2.0 OR MIT");
    expect(find("npm", "vitest")).toBeUndefined();
    for (const item of everything) {
      expect(item.license, item.id).toBeTruthy();
      expect(item.texts.length, item.id).toBeGreaterThan(0);
      for (const text of item.texts) expect(texts[text.ref], `${item.id} ${text.name}`).toBeTruthy();
      // Some crates add a one-line LICENSE naming the expression; each still needs a real text.
      expect(Math.max(...item.texts.map((text) => texts[text.ref].length)), item.id).toBeGreaterThan(300);
    }
  });
});

describe("disclaimer third-party section", () => {
  it("keeps the hand-kept entries first and shows each registry as a closed group", async () => {
    wrapper = mount(DisclaimerPage, { attachTo: document.body });
    await nextTick();
    const names = wrapper.findAll("details.component .component__name").map((node) => node.text());
    expect(names).toEqual(FEATURED.map((item) => item.name));
    expect(names).toContain("Resource Han Rounded");
    expect(names).toContain("Microsoft Edge WebView2 Evergreen Bootstrapper");
    const groups = wrapper.findAll("button.component__group");
    expect(groups.map((group) => group.find(".component__name").text())).toEqual(["Rust 组件", "npm 组件"]);
    expect(groups.every((group) => group.attributes("type") === "button")).toBe(true);
    expect(wrapper.findAll(".is-nested")).toHaveLength(0);
    expect(wrapper.find("pre").exists()).toBe(false);
  });

  it("lists tauri, serde and vue with their licenses and expands a full license text", async () => {
    wrapper = mount(DisclaimerPage, { attachTo: document.body });
    await openGroup("cargo");
    expect(row("tauri").find(".component__meta").text()).toMatch(/^2\.\d+\.\d+ · Apache-2\.0 OR MIT$/);
    expect(row("serde").find(".component__meta").text()).toMatch(/· MIT OR Apache-2\.0$/);
    await openGroup("npm");
    expect(row("vue").find(".component__meta").text()).toBe("3.5.44 · MIT");

    const serde = await expand("serde");
    const headings = serde.findAll(".component__text-name").map((node) => node.text());
    expect(headings).toEqual(expect.arrayContaining(["LICENSE-APACHE", "LICENSE-MIT"]));
    const body = serde.findAll("pre").map((node) => node.text()).join("\n");
    expect(body).toContain("Apache License");
    expect(body).toContain("Permission is hereby granted, free of charge");
    expect(serde.find(".component__source").text()).toBe("https://github.com/serde-rs/serde");

    (serde.element as HTMLDetailsElement).open = false;
    await serde.trigger("toggle");
    await flushPromises();
    expect(serde.find("pre").exists()).toBe(false);
  });

  it("collapses a group again and keeps hand-kept texts expandable", async () => {
    wrapper = mount(DisclaimerPage, { attachTo: document.body });
    await openGroup("cargo");
    await wrapper.find('button[data-group="cargo"]').trigger("click");
    await nextTick();
    expect(wrapper.find('button[data-group="cargo"]').attributes("aria-expanded")).toBe("false");
    expect(wrapper.findAll(".is-nested")).toHaveLength(0);
    const font = await expand("Resource Han Rounded");
    expect(font.text()).toContain("Copyright © 2018—2022 Cyano Hao");
    expect(font.find("pre").text()).toContain("SIL OPEN FONT LICENSE");
  });
});

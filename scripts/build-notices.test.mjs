import test from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import {
  LICENSE_EXCEPTIONS,
  OUTPUTS,
  collectManual,
  collectNpmProduction,
  collectRustPackages,
  crateDocuments,
  findLicenseFiles,
  mergeRustPackages,
  packageForModule,
  renderNotices,
  repositoryUrl,
  resolveLockLocation,
  textShard,
} from "./build-notices.mjs";

const fixture = (files) => {
  const root = mkdtempSync(path.join(tmpdir(), "agentcd-notices-"));
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    writeFileSync(path.join(root, name), content);
  }
  return root;
};

test("Cargo traversal excludes dev-only packages but keeps shared and build dependencies", () => {
  const edge = (pkg, kind = null) => ({ pkg, dep_kinds: [{ kind }] });
  const metadata = {
    workspace_members: ["app"],
    packages: ["app", "normal", "build", "dev", "shared"].map((id) => ({ id })),
    resolve: {
      nodes: [
        { id: "app", deps: [edge("normal"), edge("build", "build"), edge("dev", "dev"), edge("shared", "dev")] },
        { id: "normal", deps: [edge("shared")] },
        { id: "build", deps: [] },
        { id: "dev", deps: [] },
        { id: "shared", deps: [] },
      ],
    },
  };
  assert.deepEqual(collectRustPackages(metadata).map((item) => item.id).sort(), ["build", "normal", "shared"]);
});

test("per-target crate lists merge into one entry per name and version with every target", () => {
  const crate = (name, version, id = `${name}@${version}`) => ({ id, name, version });
  const merged = mergeRustPackages([
    ["windows", [crate("serde", "1.0.0"), crate("windows-sys", "0.61.0")]],
    ["mac-arm", [crate("serde", "1.0.0"), crate("objc2", "0.6.5")]],
    ["mac-x64", [crate("serde", "1.0.0"), crate("objc2", "0.6.5"), crate("serde", "2.0.0")]],
  ]);
  assert.deepEqual(merged.map((item) => [item.name, item.version, item.targets]), [
    ["objc2", "0.6.5", ["mac-arm", "mac-x64"]],
    ["serde", "1.0.0", ["windows", "mac-arm", "mac-x64"]],
    ["serde", "2.0.0", ["mac-x64"]],
    ["windows-sys", "0.61.0", ["windows"]],
  ]);
  assert.throws(() => mergeRustPackages([["a", [crate("x", "1.0.0", "registry#x")]], ["b", [crate("x", "1.0.0", "git#x")]]]), /Two sources/);
});

const lock = {
  packages: {
    "": { dependencies: { vue: "3", "@tauri-apps/api": "2" }, devDependencies: { vite: "8" } },
    "node_modules/vue": { version: "3.5.44", dependencies: { "@vue/shared": "3" }, peerDependencies: { typescript: "*" }, peerDependenciesMeta: { typescript: { optional: true } } },
    "node_modules/@vue/shared": { version: "3.5.44" },
    "node_modules/@tauri-apps/api": { version: "2.12.5", dependencies: { walker: "2" }, optionalDependencies: { "only-on-linux": "1" } },
    "node_modules/@tauri-apps/api/node_modules/walker": { version: "2.0.2", dependencies: { "@vue/shared": "3" } },
    "node_modules/walker": { version: "3.0.0" },
    "node_modules/typescript": { version: "5.9.3", dev: true },
    "node_modules/vite": { version: "8.3.4", dev: true },
    "node_modules/@vitejs/plugin-vue": { version: "6.0.10", dev: true },
  },
};

test("npm resolution follows Node: nested copies first, then each enclosing node_modules", () => {
  assert.equal(resolveLockLocation(lock, "node_modules/@tauri-apps/api", "walker"), "node_modules/@tauri-apps/api/node_modules/walker");
  assert.equal(resolveLockLocation(lock, "node_modules/@tauri-apps/api/node_modules/walker", "@vue/shared"), "node_modules/@vue/shared");
  assert.equal(resolveLockLocation(lock, "", "walker"), "node_modules/walker");
  assert.equal(resolveLockLocation(lock, "", "missing"), null);
});

test("npm production closure skips devDependencies, optional peers and uninstalled optionals", () => {
  assert.deepEqual(collectNpmProduction(lock), [
    "node_modules/@tauri-apps/api",
    "node_modules/@tauri-apps/api/node_modules/walker",
    "node_modules/@vue/shared",
    "node_modules/vue",
  ]);
  const broken = { packages: { "": { dependencies: { gone: "1" } } } };
  assert.throws(() => collectNpmProduction(broken), /gone of the root is not in package-lock/);
});

test("bundled modules map to their lock entry, Vite helpers to their owners, anything else fails", () => {
  const root = path.resolve("fixture");
  const at = (...parts) => path.join(root, ...parts);
  assert.equal(packageForModule(at("node_modules", "@vue", "shared", "dist", "x.js"), root, lock), "node_modules/@vue/shared");
  assert.equal(packageForModule(at("node_modules", "@tauri-apps", "api", "node_modules", "walker", "i.js"), root, lock), "node_modules/@tauri-apps/api/node_modules/walker");
  assert.equal(packageForModule(at("src", "App.vue") + "?vue&type=script", root, lock), null);
  assert.equal(packageForModule("\0vite/preload-helper.js", root, lock), "node_modules/vite");
  assert.equal(packageForModule("\0plugin-vue:export-helper", root, lock), "node_modules/@vitejs/plugin-vue");
  assert.throws(() => packageForModule("\0some-plugin:runtime", root, lock), /no known owner/);
  assert.throws(() => packageForModule(at("node_modules", "missing", "x.js"), root, lock), /missing from package-lock/);
  assert.throws(() => packageForModule(at("vendor", "x.js"), root, lock), /neither project source/);
});

test("license discovery keeps license, notice and copyright files and nothing else", () => {
  const root = fixture({ "LICENSE-MIT": "full MIT", "NOTICE.txt": "attribution", "README.md": "no", "LICENSES/COPYRIGHT.md": "author", "src/LICENSE": "deep" });
  try {
    assert.deepEqual(findLicenseFiles(root).map((file) => path.relative(root, file)).sort(), ["LICENSE-MIT", path.join("LICENSES", "COPYRIGHT.md"), "NOTICE.txt"].sort());
    assert.throws(() => findLicenseFiles(root, "../outside"), /escapes/);
  } finally {
    rmSync(root, { recursive: true });
  }
});

test("crates without license files need a reviewed exception, and stale exceptions fail", () => {
  const root = fixture({ "own/Cargo.toml": "", "own/LICENSE": "Copyright own", "bare/Cargo.toml": "", "donor/Cargo.toml": "", "donor/LICENSE-MIT": "Copyright donor" });
  try {
    const item = (name, folder, extra = {}) => ({ name, version: "1.0.0", manifest_path: path.join(root, folder, "Cargo.toml"), repository: "https://github.com/o/r", ...extra });
    const crates = new Map([["donor@1.0.0", item("donor", "donor")]]);
    assert.deepEqual(crateDocuments(item("own", "own"), crates, root, {}).documents, [{ name: "LICENSE", text: "Copyright own" }]);
    assert.throws(() => crateDocuments(item("own", "own"), crates, root, { "own@1.0.0": { standard: "MIT" } }), /remove its exception/);
    assert.throws(() => crateDocuments(item("bare", "bare"), crates, root, {}), /No license text for crate bare@1.0.0/);
    const borrowed = crateDocuments(item("bare", "bare"), crates, root, { "bare@1.0.0": { crate: "donor@1.0.0", note: "why" } });
    assert.deepEqual(borrowed, { documents: [{ name: "LICENSE-MIT", text: "Copyright donor" }], note: "why" });
    const foreign = item("bare", "bare", { repository: "https://github.com/other/r" });
    assert.throws(() => crateDocuments(foreign, crates, root, { "bare@1.0.0": { crate: "donor@1.0.0" } }), /another repository/);
    assert.throws(() => crateDocuments(item("bare", "bare"), crates, root, { "bare@1.0.0": { file: { name: "LICENSE", file: "own/LICENSE", sha256: "0".repeat(64) } } }), /Pinned file changed/);
  } finally {
    rmSync(root, { recursive: true });
  }
});

test("standard texts are the pinned canonical files, MIT with the crate's authors", () => {
  const root = fixture({ "bare/Cargo.toml": "" });
  try {
    const item = { name: "objc2", version: "0.6.5", manifest_path: path.join(root, "bare", "Cargo.toml"), authors: ["Mads Marquart <mads@marquart.dk>"] };
    const standard = (crate, id) => crateDocuments(crate, new Map(), undefined, { [`${crate.name}@${crate.version}`]: { standard: id, note: "n" } }).documents[0];
    const mit = standard(item, "MIT");
    assert.equal(mit.name, "MIT (standard text)");
    assert.match(mit.text, /^MIT License\n\nCopyright \(c\) Mads Marquart\n\nPermission is hereby granted/);
    assert.doesNotMatch(mit.text, /<copyright holders>|marquart\.dk/);
    assert.match(standard({ ...item, name: "x", authors: [] }, "MIT").text, /Copyright \(c\) the x authors/);
    assert.match(standard(item, "Apache-2.0").text, /^Apache License\s+Version 2\.0, January 2004/);
    assert.match(standard(item, "MPL-2.0").text, /^Mozilla Public License Version 2\.0/);
    assert.throws(() => standard(item, "GPL-3.0"), /No standard text/);
  } finally {
    rmSync(root, { recursive: true });
  }
});

test("every listed exception names a source and says why", () => {
  for (const [key, exception] of Object.entries(LICENSE_EXCEPTIONS)) {
    assert.ok(exception.note, `${key} has no note`);
    assert.equal([exception.crate, exception.file, exception.standard].filter(Boolean).length, 1, `${key} must name exactly one source`);
  }
});

test("the hand-kept components load with their full texts", () => {
  const manual = collectManual();
  assert.deepEqual(manual.map((item) => item.id), ["lucide", "resource-han-rounded", "agent-speed", "lobe-icons", "platform-icons", "fontisto-github", "webview2-bootstrapper"]);
  for (const item of manual) for (const document of item.documents) assert.ok(document.text.length > 20, `${item.id} ${document.name}`);
});

const record = (ecosystem, name, licenseText = "Copyright original author\nPermission granted in full.", extra = {}) => ({
  ecosystem,
  id: ecosystem === "manual" ? name : `${ecosystem}:${name}@1.0.0`,
  name,
  version: "1.0.0",
  license: "MIT",
  documents: [{ name: "LICENSE", text: licenseText }],
  ...extra,
});

test("output is deterministic, splits featured from packages and shares identical texts", () => {
  const records = [record("manual", "font"), record("cargo", "a", undefined, { targets: ["aarch64-apple-darwin"] }), record("cargo", "b"), record("npm", "vue", "Copyright Evan")];
  const { files, stats } = renderNotices(records);
  assert.deepEqual(renderNotices(records).files, files);
  assert.deepEqual(stats, { components: 4, cargo: 2, npm: 1, featured: 1, texts: 2 });
  const index = JSON.parse(files[OUTPUTS.index]);
  assert.deepEqual(index.featured.map((item) => item.id), ["font"]);
  assert.deepEqual(index.groups, [{ id: "cargo", count: 2 }, { id: "npm", count: 1 }]);
  const packages = JSON.parse(files[OUTPUTS.packages]);
  assert.deepEqual(packages.cargo.map((item) => item.id), ["a@1.0.0", "b@1.0.0"]);
  assert.equal(packages.cargo[0].texts[0].ref, packages.cargo[1].texts[0].ref);
  const shards = Object.keys(files).filter((file) => file.startsWith(`${OUTPUTS.texts}/`));
  assert.equal(shards.length, 16);
  const texts = Object.assign({}, ...shards.map((file) => JSON.parse(files[file])));
  assert.equal(Object.keys(texts).length, 2);
  const vue = packages.npm[0].texts[0].ref;
  assert.equal(JSON.parse(files[textShard(vue)])[vue], "Copyright Evan");
  const notices = files[OUTPUTS.notices];
  assert.match(notices, /COMPONENT INDEX \(4 components\)/);
  assert.match(notices, /FULL LICENSE AND NOTICE TEXTS \(2 distinct texts\)/);
  assert.equal(notices.split("Copyright original author").length - 1, 1);
  assert.match(notices, /Applies to: font 1\.0\.0 \(LICENSE\); a 1\.0\.0 \(LICENSE\); b 1\.0\.0 \(LICENSE\)/);
  assert.match(notices, /cargo \| a \| 1\.0\.0 \| MIT\n {2}Only on: macOS arm64/);
});

test("missing or empty texts and missing license expressions fail instead of guessing", () => {
  assert.throws(() => renderNotices([{ ...record("cargo", "missing"), documents: [] }]), /Missing full license text/);
  assert.throws(() => renderNotices([record("cargo", "empty", "   ")]), /Empty license text/);
  assert.throws(() => renderNotices([{ ...record("cargo", "anon"), license: null }]), /Missing license expression/);
  assert.throws(() => renderNotices([record("cargo", "twice"), record("cargo", "twice")]), /Duplicate component id/);
});

test("public URLs stay while absolute local paths are rejected", () => {
  assert.doesNotThrow(() => renderNotices([record("cargo", "public", "Copyright author\nhttps://example.com/license\n:\n")]));
  assert.throws(() => renderNotices([record("cargo", "private", String.raw`Source G:\Dev\private\LICENSE`)]), /absolute local path/);
  assert.throws(() => renderNotices([record("cargo", "unc", String.raw`See \\server\share\LICENSE`)]), /absolute local path/);
});

test("repository fields become public https URLs or nothing", () => {
  assert.equal(repositoryUrl("https://github.com/serde-rs/serde"), "https://github.com/serde-rs/serde");
  assert.equal(repositoryUrl({ type: "git", url: "git+https://github.com/vuejs/core.git", directory: "packages/vue" }), "https://github.com/vuejs/core");
  assert.equal(repositoryUrl("github:ai/nanoid"), "https://github.com/ai/nanoid");
  assert.equal(repositoryUrl("postcss/postcss"), "https://github.com/postcss/postcss");
  assert.equal(repositoryUrl("git@github.com:o/r.git"), "https://github.com/o/r");
  assert.equal(repositoryUrl("file:../local"), undefined);
  assert.equal(repositoryUrl(undefined), undefined);
});

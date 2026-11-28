// Collects every third-party component AgentCD ships and writes the disclaimer's data plus
// LICENSES/THIRD-PARTY-NOTICES.txt. Adapted from HikariTimer's scripts/build-notices.mjs.
//   node scripts/build-notices.mjs              regenerate
//   node scripts/build-notices.mjs --check      fail when the committed output is stale
//   node scripts/build-notices.mjs --inventory  print what was found, write nothing
// Runs offline: crates come from ~/.cargo/registry/src, npm packages from node_modules.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const project = fileURLToPath(new URL("../", import.meta.url));
export const TARGETS = ["x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin"];
// components.json is imported statically (hand-kept entries and group sizes); packages.json and
// the text shards are loaded only when the disclaimer expands a group or a component. Texts are
// keyed by a SHA-256 prefix and sharded by its first hex digit, so every shard stays small.
export const OUTPUTS = {
  index: "src/legal/generated/components.json",
  packages: "src/legal/generated/packages.json",
  texts: "src/legal/generated/texts",
  notices: "LICENSES/THIRD-PARTY-NOTICES.txt",
};
export const GROUPS = ["cargo", "npm"];
const SHARDS = [..."0123456789abcdef"];
export const textShard = (ref) => `${OUTPUTS.texts}/license-texts-${ref[0]}.json`;
const MANUAL = "src/legal/manual.json";

export const normalize = (value) => value.replace(/^﻿/, "").replace(/\r\n?/g, "\n").trim();
const text = (file) => normalize(readFileSync(file, "utf8"));
const sha = (value) => createHash("sha256").update(value).digest("hex");
const compare = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const byNameVersion = (a, b) =>
  compare(a.name, b.name) || a.version.localeCompare(b.version, "en", { numeric: true });

function inside(root, relative) {
  const base = path.resolve(root);
  const file = path.resolve(base, relative);
  if (!file.startsWith(base + path.sep)) throw new Error(`Path escapes ${base}: ${relative}`);
  return file;
}

function pinned(root, relative, sha256) {
  const file = inside(root, relative);
  if (sha(readFileSync(file)) !== sha256) throw new Error(`Pinned file changed: ${relative}`);
  return text(file);
}

// Canonical texts for crates that publish no license file (see LICENSE_EXCEPTIONS).
const STANDARD = {
  "Apache-2.0": {
    file: "LICENSES/standard/Apache-2.0.txt",
    sha256: "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    source: "https://www.apache.org/licenses/LICENSE-2.0.txt",
  },
  "MPL-2.0": {
    file: "LICENSES/standard/MPL-2.0.txt",
    sha256: "3f3d9e0024b1921b067d6f7f88deb4a60cbe7a78e76c64e3f1d7fc3b779b9d04",
    source: "https://www.mozilla.org/media/MPL/2.0/index.txt",
  },
  MIT: {
    file: "LICENSES/standard/MIT.txt",
    sha256: "24f09d6d1dc1534b8efcaca939ddec1969cac255471aae25d299ab8e81ada29f",
    source: "https://spdx.org/licenses/MIT.html",
  },
};

const WEBVIEW2_RS_LICENSE = {
  name: "LICENSE",
  file: "LICENSES/webview2-rs-dffa41a8-LICENSE",
  sha256: "0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73",
  source: "https://raw.githubusercontent.com/wravery/webview2-rs/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE",
};
const OBJC2_TRIPLE = {
  standard: "Apache-2.0",
  note: "Licensed Zlib OR Apache-2.0 OR MIT; the published crate has no license file. Used under Apache-2.0, canonical text from apache.org.",
};
const OBJC2_MIT = {
  standard: "MIT",
  note: "The published crate has no license file. Standard MIT text (SPDX); the copyright line names the authors in the crate's Cargo.toml.",
};

// Crates published without any license file. Each entry says where the full text comes from
// and why it applies. A crate without license files that is not listed here fails the build,
// and so does an entry that no longer matches (crate gone or bumped, or files now published).
export const LICENSE_EXCEPTIONS = {
  // Same repository, same commit (9319e539) as tauri 2.12.7, which ships both files.
  "tauri-plugin@2.7.4": {
    crate: "tauri@2.12.7",
    note: "The published crate has no license files; texts from tauri 2.12.7, published from the same tauri-apps/tauri commit.",
  },
  // Sibling crate of the same dropbox/rust-alloc-no-stdlib repository.
  "alloc-stdlib@0.3.0": {
    crate: "alloc-no-stdlib@3.0.0",
    note: "The published crate has no license file; text from alloc-no-stdlib 3.0.0, published from the same repository.",
  },
  // Repository LICENSE pinned at dffa41a8, the commit webview2-com-macros 0.8.1 was published
  // from; HikariTimer verified it byte-identical at b74dc5e2 (webview2-com 0.38.2). The 0.39.1
  // commit (edc2caf8) itself has not been compared.
  "webview2-com@0.39.1": {
    file: WEBVIEW2_RS_LICENSE,
    note: "The published crate has no license file; text is the wravery/webview2-rs repository LICENSE.",
  },
  "webview2-com-sys@0.39.1": {
    file: WEBVIEW2_RS_LICENSE,
    note: "The published crate has no license file; text is the wravery/webview2-rs repository LICENSE.",
  },
  "webview2-com-macros@0.8.1": {
    file: WEBVIEW2_RS_LICENSE,
    note: "The published crate has no license file; text is the wravery/webview2-rs repository LICENSE at the commit it was published from.",
  },
  // Every source file starts with the MPL 2.0 header pointing at https://mozilla.org/MPL/2.0/.
  "selectors@0.38.0": {
    standard: "MPL-2.0",
    note: "The published crate has no license file; its source headers name MPL 2.0. Canonical text from mozilla.org.",
  },
  // README: "Licensed under either of Apache License, Version 2.0 or MIT license at your option."
  "mac-notification-sys@0.6.15": {
    standard: "Apache-2.0",
    note: "Licensed MIT OR Apache-2.0; the published crate has no license files. Used under Apache-2.0, canonical text from apache.org.",
  },
  // madsmtm/objc2 keeps its single LICENSE.md at the repository root only (macOS-only crates).
  "dispatch2@0.3.1": OBJC2_TRIPLE,
  "objc2-app-kit@0.3.2": OBJC2_TRIPLE,
  "objc2-core-foundation@0.3.2": OBJC2_TRIPLE,
  "objc2-core-graphics@0.3.2": OBJC2_TRIPLE,
  "objc2-exception-helper@0.1.1": OBJC2_TRIPLE,
  "objc2-io-surface@0.3.2": OBJC2_TRIPLE,
  "objc2-quartz-core@0.3.2": OBJC2_TRIPLE,
  "objc2-web-kit@0.3.2": OBJC2_TRIPLE,
  "block2@0.6.2": OBJC2_MIT,
  "objc2@0.6.5": OBJC2_MIT,
  "objc2-encode@4.1.0": OBJC2_MIT,
  "objc2-foundation@0.3.2": OBJC2_MIT,
};

// The x64 WebView2LoaderStatic.lib inside webview2-com-sys is statically linked into
// AgentCD.exe. Its SDK version (1.0.3800.47) is the FileVersion of the WebView2Loader.dll
// shipped next to it. The SDK's LICENSE.txt and NOTICE.txt exist only in the NuGet package;
// the copies here are from SDK 1.0.3650.58 (verified against that package for HikariTimer).
// 2026-11-28: the LICENSE text matches the one nuget.org shows for 1.0.3800.47 word for word
// (whitespace-normalised, 1,474 characters). NOTICE.txt is not shown there; comparing it needs
// the 1.0.3800.47 package itself.
export const WEBVIEW2_SDK = {
  crate: "webview2-com-sys@0.39.1",
  library: "x64/WebView2LoaderStatic.lib",
  librarySha256: "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8",
  record: {
    ecosystem: "sdk",
    id: "webview2-sdk",
    name: "Microsoft Edge WebView2 SDK (WebView2LoaderStatic.lib)",
    version: "1.0.3800.47",
    license: "BSD-3-Clause",
    copyright: "Copyright (C) Microsoft Corporation",
  },
  documents: [
    {
      name: "LICENSE.txt",
      file: "LICENSES/WebView2-1.0.3650.58-LICENSE.txt",
      sha256: "0af8f1b807512aae39c2ac1aa4d0cae65cabecb6fd554b8439a5162a0d6eca55",
      source: "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.3650.58/microsoft.web.webview2.1.0.3650.58.nupkg",
    },
    {
      name: "NOTICE.txt",
      file: "LICENSES/WebView2-1.0.3650.58-NOTICE.txt",
      sha256: "106423785c5b7eba0a8e61d1837f2132e9c828e20ad530f565d981c1df60dd90",
      source: "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.3650.58/microsoft.web.webview2.1.0.3650.58.nupkg",
    },
  ],
};

// Normal and build edges from the workspace members; dev-only edges are dropped. Build
// dependencies are kept on purpose: their output (generated code, linked objects) can ship.
export function collectRustPackages(metadata) {
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const visited = new Set();
  const queue = [...metadata.workspace_members];
  while (queue.length) {
    const id = queue.shift();
    if (visited.has(id)) continue;
    visited.add(id);
    for (const dependency of nodes.get(id)?.deps ?? []) {
      if (dependency.dep_kinds.some((kind) => kind.kind !== "dev")) queue.push(dependency.pkg);
    }
  }
  return metadata.packages.filter((item) => visited.has(item.id) && !metadata.workspace_members.includes(item.id));
}

/** Union of the per-target package lists, one entry per name@version, remembering the targets. */
export function mergeRustPackages(perTarget) {
  const merged = new Map();
  for (const [target, packages] of perTarget) {
    for (const item of packages) {
      const key = `${item.name}@${item.version}`;
      const entry = merged.get(key) ?? { ...item, targets: [] };
      if (entry.id !== item.id) throw new Error(`Two sources resolve to ${key}: ${entry.id} and ${item.id}`);
      if (!entry.targets.includes(target)) entry.targets.push(target);
      merged.set(key, entry);
    }
  }
  return [...merged.values()].sort(byNameVersion);
}

export function findLicenseFiles(directory, explicit) {
  const files = new Set();
  if (explicit) {
    const candidate = inside(directory, explicit);
    if (!existsSync(candidate)) throw new Error("Declared license file is missing");
    files.add(candidate);
  }
  function inspect(folder, depth) {
    for (const entry of readdirSync(folder, { withFileTypes: true })) {
      if (entry.isSymbolicLink()) continue;
      const location = path.join(folder, entry.name);
      if (entry.isFile() && /^(licen[sc]e|copying|copyright|notice|unlicen[sc]e)(?:[._-].*)?$/i.test(entry.name)) files.add(location);
      if (entry.isDirectory() && depth < 2 && /^(licen[sc]es?|third[_-]party[_-]licen[sc]es?|legal)$/i.test(entry.name)) inspect(location, depth + 1);
    }
  }
  inspect(directory, 0);
  return [...files].sort(compare);
}

/** Where Node would resolve `name` from the package installed at `from` (a package-lock key). */
export function resolveLockLocation(lock, from, name) {
  let base = from;
  for (;;) {
    const candidate = `${base ? `${base}/` : ""}node_modules/${name}`;
    if (lock.packages[candidate]) return candidate;
    if (!base) return null;
    const index = base.lastIndexOf("/node_modules/");
    base = index < 0 ? "" : base.slice(0, index);
  }
}

// Production closure of the root package: dependencies, installed optional dependencies and
// required peers, never devDependencies or optional peers (Vue's optional TypeScript peer).
export function collectNpmProduction(lock) {
  const visited = new Set();
  const queue = [""];
  while (queue.length) {
    const location = queue.shift();
    if (visited.has(location)) continue;
    visited.add(location);
    const entry = lock.packages[location];
    const optionalPeers = new Set(
      Object.entries(entry.peerDependenciesMeta ?? {}).filter(([, meta]) => meta.optional).map(([name]) => name),
    );
    const wanted = [
      ...Object.keys(entry.dependencies ?? {}).map((name) => [name, true]),
      ...Object.keys(entry.optionalDependencies ?? {}).map((name) => [name, false]),
      ...Object.keys(entry.peerDependencies ?? {}).filter((name) => !optionalPeers.has(name)).map((name) => [name, true]),
    ];
    for (const [name, required] of wanted) {
      const resolved = resolveLockLocation(lock, location, name);
      if (resolved) queue.push(resolved);
      else if (required) throw new Error(`Production dependency ${name} of ${location || "the root"} is not in package-lock.json`);
    }
  }
  visited.delete("");
  return [...visited].sort(compare);
}

// Virtual modules Vite emits into the bundle, and the package whose code they are.
const VIRTUAL_MODULES = [
  [/^\0?vite\/(?:preload-helper|modulepreload-polyfill)/, "node_modules/vite"],
  [/^\0?plugin-vue:export-helper/, "node_modules/@vitejs/plugin-vue"],
];

export function packageForModule(moduleId, root, lock) {
  for (const [pattern, location] of VIRTUAL_MODULES) {
    if (pattern.test(moduleId)) {
      if (!lock.packages[location]) throw new Error(`Bundled helper owner is missing from package-lock.json: ${location}`);
      return location;
    }
  }
  if (moduleId.startsWith("\0")) throw new Error(`Bundled virtual module has no known owner: ${moduleId.slice(1)}`);
  const relative = path.relative(root, moduleId.split("?")[0]).replaceAll("\\", "/");
  const index = relative.lastIndexOf("node_modules/");
  if (index < 0) {
    if (relative.startsWith("src/") || relative === "index.html") return null;
    throw new Error(`Bundled module is neither project source nor an npm package: ${relative}`);
  }
  const tail = relative.slice(index + "node_modules/".length).split("/");
  const count = tail[0].startsWith("@") ? 2 : 1;
  const location = relative.slice(0, index) + "node_modules/" + tail.slice(0, count).join("/");
  if (!lock.packages[location]) throw new Error(`Bundled npm package is missing from package-lock.json: ${location}`);
  return location;
}

async function bundledNpmLocations(root, lock) {
  const { build } = await import("vite");
  const built = await build({
    root,
    configFile: path.join(root, "vite.config.ts"),
    logLevel: "silent",
    build: { write: false, emptyOutDir: false, minify: false, reportCompressedSize: false },
  });
  const locations = new Set();
  for (const bundle of Array.isArray(built) ? built : [built]) {
    for (const chunk of bundle.output ?? []) {
      if (chunk.type !== "chunk") continue;
      for (const [id, information] of Object.entries(chunk.modules)) {
        if (!information.renderedLength) continue;
        const location = packageForModule(id, root, lock);
        if (location) locations.add(location);
      }
    }
  }
  return locations;
}

/** A public https URL for a package's repository field, or undefined. */
export function repositoryUrl(value) {
  const raw = typeof value === "string" ? value : value?.url;
  if (!raw) return undefined;
  let url = raw.trim().replace(/^git\+/, "").replace(/^git:\/\//, "https://").replace(/\.git$/, "");
  if (/^github:/.test(url)) url = `https://github.com/${url.slice("github:".length)}`;
  else if (/^[\w.-]+\/[\w.-]+$/.test(url)) url = `https://github.com/${url}`;
  url = url.replace(/^ssh:\/\/git@github\.com\//, "https://github.com/").replace(/^git@github\.com:/, "https://github.com/");
  return /^https:\/\/[^\s]+$/.test(url) ? url : undefined;
}

const authorsLine = (item) => {
  const names = (item.authors ?? []).map((author) => author.replace(/\s*<[^>]*>\s*/g, "").trim()).filter(Boolean);
  return names.length ? names.join(", ") : `the ${item.name} authors`;
};

function standardDocument(root, id, item) {
  const standard = STANDARD[id];
  if (!standard) throw new Error(`No standard text for ${id}`);
  let body = pinned(root, standard.file, standard.sha256);
  if (id === "MIT") body = body.replace("Copyright (c) <year> <copyright holders>", `Copyright (c) ${authorsLine(item)}`);
  return { name: `${id} (standard text)`, text: body, source: standard.source };
}

const licenseDocuments = (directory, explicit) =>
  findLicenseFiles(directory, explicit).map((file) => ({
    name: path.relative(directory, file).replaceAll("\\", "/"),
    text: text(file),
  }));

/** Full texts for one crate, falling back to its listed exception; throws when there is none. */
export function crateDocuments(item, crates, root = project, exceptions = LICENSE_EXCEPTIONS) {
  const key = `${item.name}@${item.version}`;
  const own = licenseDocuments(path.dirname(item.manifest_path), item.license_file);
  const exception = exceptions[key];
  if (own.length) {
    if (exception) throw new Error(`${key} now publishes its own license files; remove its exception`);
    return { documents: own };
  }
  if (!exception) throw new Error(`No license text for crate ${key} (${item.license ?? "no license field"}); add a reviewed entry to LICENSE_EXCEPTIONS`);
  if (exception.crate) {
    const donor = crates.get(exception.crate);
    if (!donor) throw new Error(`Exception for ${key} names ${exception.crate}, which is not in the graph`);
    if (!donor.repository || donor.repository !== item.repository) throw new Error(`Exception for ${key}: ${exception.crate} is from another repository`);
    const documents = licenseDocuments(path.dirname(donor.manifest_path), donor.license_file);
    if (!documents.length) throw new Error(`Exception for ${key}: ${exception.crate} has no license files either`);
    return { documents, note: exception.note };
  }
  if (exception.file) {
    const { name, file, sha256, source } = exception.file;
    return { documents: [{ name, text: pinned(root, file, sha256), source }], note: exception.note };
  }
  return { documents: [standardDocument(root, exception.standard, item)], note: exception.note };
}

export function collectManual(root = project) {
  const entries = JSON.parse(text(path.join(root, MANUAL)));
  return entries.map((entry) => ({
    ecosystem: "manual",
    id: entry.id,
    name: entry.name,
    version: entry.version,
    license: entry.license,
    copyright: entry.copyright,
    documents: entry.texts.map((item) => ({ name: item.name, text: text(inside(root, item.file)) })),
  }));
}

function webview2Sdk(crates, root) {
  const bindings = crates.get(WEBVIEW2_SDK.crate);
  if (!bindings) {
    if ([...crates.values()].some((item) => item.name === "webview2-com-sys")) throw new Error("webview2-com-sys changed; verify the bundled WebView2 SDK and update WEBVIEW2_SDK");
    return null;
  }
  const library = path.join(path.dirname(bindings.manifest_path), WEBVIEW2_SDK.library);
  if (sha(readFileSync(library)) !== WEBVIEW2_SDK.librarySha256) throw new Error("The bundled WebView2 static loader differs from the pinned SDK");
  return {
    ...WEBVIEW2_SDK.record,
    note: `Statically linked into AgentCD.exe (Windows) through ${bindings.name} ${bindings.version}.`,
    documents: WEBVIEW2_SDK.documents.map(({ name, file, sha256, source }) => ({ name, text: pinned(root, file, sha256), source })),
  };
}

export async function collectNotices(root = project) {
  const records = collectManual(root);
  const perTarget = TARGETS.map((target) => {
    const metadata = JSON.parse(
      execFileSync("cargo", ["metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", target], {
        cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, windowsHide: true,
      }),
    );
    return [target, collectRustPackages(metadata)];
  });
  const merged = mergeRustPackages(perTarget);
  const crates = new Map(merged.map((item) => [`${item.name}@${item.version}`, item]));
  for (const key of Object.keys(LICENSE_EXCEPTIONS))
    if (!crates.has(key)) throw new Error(`License exception for ${key} matches no shipped crate; remove or update it`);
  const sdk = webview2Sdk(crates, root);
  if (sdk) records.push(sdk);
  for (const item of merged) {
    const { documents, note } = crateDocuments(item, crates, root);
    records.push({
      ecosystem: "cargo",
      id: `cargo:${item.name}@${item.version}`,
      name: item.name,
      version: item.version,
      license: item.license ?? null,
      repository: repositoryUrl(item.repository),
      note,
      targets: TARGETS.filter((target) => item.targets.includes(target)),
      documents,
    });
  }
  const lock = JSON.parse(text(path.join(root, "package-lock.json")));
  const production = new Set(collectNpmProduction(lock));
  const locations = new Set([...production, ...(await bundledNpmLocations(root, lock))]);
  const npm = new Map();
  for (const location of locations) {
    const directory = path.join(root, location);
    const manifest = JSON.parse(text(path.join(directory, "package.json")));
    if (manifest.version !== lock.packages[location].version) throw new Error(`Installed npm version differs from lock: ${manifest.name}`);
    const id = `npm:${manifest.name}@${manifest.version}`;
    const documents = licenseDocuments(directory);
    if (!documents.length) throw new Error(`No license text for npm package ${manifest.name}@${manifest.version}`);
    const previous = npm.get(id);
    if (previous && previous.production) continue;
    npm.set(id, {
      ecosystem: "npm",
      id,
      name: manifest.name,
      version: manifest.version,
      license: typeof manifest.license === "string" ? manifest.license : manifest.license?.type ?? null,
      repository: repositoryUrl(manifest.repository),
      note: production.has(location) ? undefined : "Development dependency; Vite emits its runtime helper code into the bundle.",
      production: production.has(location),
      documents,
    });
  }
  records.push(...[...npm.values()].sort(byNameVersion).map(({ production: _, ...record }) => record));
  return records;
}

const DESCRIPTION = [
  "Generated by scripts/build-notices.mjs. Do not edit; run `node scripts/build-notices.mjs`.",
  "",
  "Rust: the locked Cargo graph of the workspace for x86_64-pc-windows-msvc, aarch64-apple-darwin",
  "and x86_64-apple-darwin, normal and build dependencies (development-only ones omitted).",
  "npm: the production dependency closure of package.json, plus packages whose code Vite emits",
  "into the bundle. Also the fonts, icons, references and Microsoft components listed by hand.",
  "Full texts come from each package's own license files; exceptions say where theirs come from.",
  "Components with identical full texts share one section.",
];

const TARGET_LABELS = { "x86_64-pc-windows-msvc": "Windows x64", "aarch64-apple-darwin": "macOS arm64", "x86_64-apple-darwin": "macOS x64" };

/** Dedupes texts by hash and renders the UI index, the UI text map and the notices file. */
export function renderNotices(records) {
  const texts = new Map();
  const applies = new Map();
  const components = [];
  const seen = new Set();
  for (const record of records) {
    if (seen.has(record.id)) throw new Error(`Duplicate component id: ${record.id}`);
    seen.add(record.id);
    if (!record.documents?.length) throw new Error(`Missing full license text: ${record.name}@${record.version}`);
    if (!record.license) throw new Error(`Missing license expression: ${record.name}@${record.version}`);
    const refs = [];
    for (const document of record.documents) {
      if (!document.text.trim()) throw new Error(`Empty license text: ${record.name}@${record.version}`);
      const ref = sha(document.text).slice(0, 12);
      if (texts.has(ref) && texts.get(ref) !== document.text) throw new Error(`License text hash prefix collision: ${ref}`);
      texts.set(ref, document.text);
      (applies.get(ref) ?? applies.set(ref, []).get(ref)).push(`${record.name} ${record.version} (${document.name})`);
      refs.push({ name: document.name, ref, source: document.source });
    }
    components.push({ ...record, refs });
  }
  const entry = (item) => {
    const value = { id: GROUPS.includes(item.ecosystem) ? `${item.name}@${item.version}` : item.id, name: item.name, version: item.version, license: item.license };
    if (item.copyright) value.copyright = item.copyright;
    if (item.repository) value.repository = item.repository;
    if (item.note) value.note = item.note;
    value.texts = item.refs.map(({ name, ref }) => ({ name, ref }));
    return value;
  };
  const list = (items) => `[\n${items.map((item) => `    ${JSON.stringify(entry(item))}`).join(",\n")}\n  ]`;
  const featured = components.filter((item) => !GROUPS.includes(item.ecosystem));
  const grouped = Object.fromEntries(GROUPS.map((id) => [id, components.filter((item) => item.ecosystem === id)]));
  const groups = GROUPS.map((id) => ({ id, count: grouped[id].length }));
  const indexJson = `{\n  "featured": ${list(featured)},\n  "groups": ${JSON.stringify(groups)}\n}\n`;
  const packagesJson = `{\n${GROUPS.map((id) => `  ${JSON.stringify(id)}: ${list(grouped[id])}`).join(",\n")}\n}\n`;
  const orderedRefs = [...texts.keys()].sort(compare);
  const shards = Object.fromEntries(
    SHARDS.map((digit) => {
      const refs = orderedRefs.filter((ref) => ref[0] === digit);
      const body = refs.map((ref) => `  ${JSON.stringify(ref)}: ${JSON.stringify(texts.get(ref))}`).join(",\n");
      return [textShard(digit), refs.length ? `{\n${body}\n}\n` : "{}\n"];
    }),
  );

  const entries = components.map((item) => {
    const lines = [`${item.ecosystem} | ${item.name} | ${item.version} | ${item.license}`];
    if (item.targets && item.targets.length < TARGETS.length) lines.push(`  Only on: ${item.targets.map((target) => TARGET_LABELS[target]).join(", ")}`);
    if (item.copyright) lines.push(`  ${item.copyright}`);
    if (item.repository) lines.push(`  Source: ${item.repository}`);
    if (item.note) lines.push(`  Note: ${item.note}`);
    for (const { name, ref, source: from } of item.refs) lines.push(`  [${ref}] ${name}${from ? ` | ${from}` : ""}`);
    return lines.join("\n");
  });
  const sections = orderedRefs.map(
    (ref) => `${"=".repeat(72)}\n[${ref}]\nApplies to: ${applies.get(ref).join("; ")}\n${"-".repeat(72)}\n${texts.get(ref)}\n`,
  );
  const notices = [
    "AgentCD - third-party notices",
    "",
    ...DESCRIPTION,
    "",
    `COMPONENT INDEX (${components.length} components)`,
    "",
    entries.join("\n\n"),
    "",
    `FULL LICENSE AND NOTICE TEXTS (${orderedRefs.length} distinct texts)`,
    "",
    sections.join("\n"),
  ].join("\n");
  // Checked before JSON escaping, which would turn "\n:" into a false drive letter.
  const raw = [notices, ...components.flatMap((item) => [item.id, item.name, item.version, item.license, item.copyright, item.repository, item.note, ...item.refs.map((ref) => ref.name)])];
  if (raw.some((content) => content && /\b[A-Za-z]:[\\/]|\\\\[^\s\\]+\\/.test(content))) throw new Error("Generated notices contain an absolute local path");
  return {
    files: { [OUTPUTS.index]: indexJson, [OUTPUTS.packages]: packagesJson, ...shards, [OUTPUTS.notices]: notices },
    stats: {
      components: components.length,
      cargo: components.filter((item) => item.ecosystem === "cargo").length,
      npm: components.filter((item) => item.ecosystem === "npm").length,
      featured: components.filter((item) => item.ecosystem === "manual" || item.ecosystem === "sdk").length,
      texts: orderedRefs.length,
    },
  };
}

function ensurePlaceholders(root) {
  // The in-memory Vite build imports these; give a fresh checkout something to compile.
  const empty = [
    [OUTPUTS.index, `{ "featured": [], "groups": ${JSON.stringify(GROUPS.map((id) => ({ id, count: 0 })))} }\n`],
    [OUTPUTS.packages, `${JSON.stringify(Object.fromEntries(GROUPS.map((id) => [id, []])))}\n`],
  ];
  for (const [file, content] of empty) {
    const location = path.join(root, file);
    if (existsSync(location)) continue;
    mkdirSync(path.dirname(location), { recursive: true });
    writeFileSync(location, content, "utf8");
  }
}

/** Generated files on disk that the current output no longer contains. */
function leftovers(root, files) {
  const directory = path.join(root, OUTPUTS.texts);
  if (!existsSync(directory)) return [];
  return readdirSync(directory).map((name) => `${OUTPUTS.texts}/${name}`).filter((file) => !(file in files));
}

async function main() {
  const check = process.argv.includes("--check");
  if (!check) ensurePlaceholders(project);
  else if (![OUTPUTS.index, OUTPUTS.packages].every((file) => existsSync(path.join(project, file))))
    throw new Error("Generated notices are missing; run node scripts/build-notices.mjs");
  const records = await collectNotices();
  if (process.argv.includes("--inventory")) {
    const summary = records.map(({ ecosystem, name, version, license, targets, note, documents }) => ({
      ecosystem, name, version, license, targets, note, files: documents.map((document) => document.name),
    }));
    console.log(JSON.stringify(summary, null, 1));
    return;
  }
  const { files, stats } = renderNotices(records);
  const extra = leftovers(project, files);
  if (check) {
    const current = (file) => (existsSync(path.join(project, file)) ? readFileSync(path.join(project, file), "utf8") : null);
    const stale = [...Object.entries(files).filter(([file, content]) => current(file) !== content).map(([file]) => file), ...extra];
    if (stale.length) throw new Error(`Generated notices are stale (${stale.join(", ")}); run node scripts/build-notices.mjs`);
  } else {
    for (const [file, content] of Object.entries(files)) {
      mkdirSync(path.dirname(path.join(project, file)), { recursive: true });
      writeFileSync(path.join(project, file), content, "utf8");
    }
    for (const file of extra) rmSync(path.join(project, file));
  }
  const bytes = Object.values(files).reduce((total, content) => total + Buffer.byteLength(content), 0);
  console.log(
    `Third-party notices ${check ? "up to date" : "written"}: ${stats.components} components (${stats.featured} hand-kept or pinned, ${stats.cargo} crates, ${stats.npm} npm packages), ${stats.texts} distinct texts, ${bytes} bytes`,
  );
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url))
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });

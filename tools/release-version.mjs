// The release version comes from src-tauri/tauri.conf.json; every other place that carries the
// app's version must agree with it before anything is built.
import { readFileSync } from "node:fs";
import { join } from "node:path";

// One digit per segment: 0.0.9 is followed by 0.1.0 (project versioning rule).
const VERSION = /^\d\.\d\.\d$/;

export function workspaceVersion(source) {
  const section = /^\[workspace\.package\]\s*\r?\n([\s\S]*?)(?=^\[|$(?![\s\S]))/m.exec(source)?.[1];
  const values = [...(section ?? "").matchAll(/^version\s*=\s*"(\d+\.\d+\.\d+)"\s*(?:#.*)?$/gm)];
  if (values.length !== 1) throw new Error("Missing or ambiguous workspace package version.");
  return values[0][1];
}

export function workspaceMembers(source) {
  const list = /^members\s*=\s*\[([^\]]*)\]/m.exec(source)?.[1];
  if (list === undefined) throw new Error("Cargo.toml has no workspace members list.");
  return [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

// Returns the package's own version, or null when it inherits `version.workspace = true`.
export function memberVersion(source) {
  const section = /^\[package\]\s*\r?\n([\s\S]*?)(?=^\[|$(?![\s\S]))/m.exec(source)?.[1] ?? "";
  if (/^version\.workspace\s*=\s*true\s*$/m.test(section)) return null;
  const value = /^version\s*=\s*"([^"]+)"\s*$/m.exec(section)?.[1];
  if (!value) throw new Error("Cargo package has no version.");
  return value;
}

export function memberName(source) {
  const section = /^\[package\]\s*\r?\n([\s\S]*?)(?=^\[|$(?![\s\S]))/m.exec(source)?.[1] ?? "";
  const value = /^name\s*=\s*"([^"]+)"\s*$/m.exec(section)?.[1];
  if (!value) throw new Error("Cargo package has no name.");
  return value;
}

export function lockedVersion(lock, name) {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const found = [...lock.matchAll(new RegExp(`^\\[\\[package\\]\\]\\r?\\nname = "${escaped}"\\r?\\nversion = "([^"]+)"`, "gm"))];
  return found.length === 1 ? found[0][1] : null;
}

export function releaseVersion(root) {
  const read = (file) => readFileSync(join(root, file), "utf8");
  const version = JSON.parse(read("src-tauri/tauri.conf.json")).version;
  if (typeof version !== "string" || !VERSION.test(version))
    throw new Error(`tauri.conf.json version must look like 0.0.1 with one digit per segment, found ${version}.`);
  const pkg = JSON.parse(read("package.json"));
  const npmLock = JSON.parse(read("package-lock.json"));
  const cargo = read("Cargo.toml");
  const cargoLock = read("Cargo.lock");
  const workspace = workspaceVersion(cargo);
  const found = [
    ["package.json", pkg.version],
    ["package-lock.json", npmLock.version],
    ['package-lock.json packages[""]', npmLock.packages?.[""]?.version],
    ["Cargo.toml [workspace.package]", workspace],
  ];
  for (const member of workspaceMembers(cargo)) {
    const manifest = read(`${member}/Cargo.toml`);
    const name = memberName(manifest);
    found.push([`${member}/Cargo.toml`, memberVersion(manifest) ?? workspace]);
    found.push([`Cargo.lock ${name}`, lockedVersion(cargoLock, name)]);
  }
  const wrong = found.filter(([, value]) => value !== version);
  if (wrong.length)
    throw new Error(
      `Version mismatch: tauri.conf.json is ${version}, but ${wrong.map(([file, value]) => `${file} is ${value ?? "missing"}`).join("; ")}.`,
    );
  return version;
}

// Builds, checks and signs a Windows release locally. It never uploads anything; publishing is a
// separate, approved step (docs/releasing.md).
//   node tools/release.mjs --notes-file <file> [--kid f1|f2] [--key-dir <dir>] [--no-build]
import { execFileSync, execSync, spawnSync } from "node:child_process";
import { createPrivateKey } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { releaseVersion } from "./release-version.mjs";
import {
  EXE_NAME,
  MAC_ZIP_NAME,
  PACKAGE_LIMIT,
  PRODUCTION_KIDS,
  buildPayload,
  parseNotes,
  rawPublicKey,
  sha256Hex,
  signEnvelope,
  sumsLine,
  verifyEnvelope,
  verifyReleaseBytes,
} from "./release-manifest.mjs";

export const EXE_DETAILS = {
  FileDescription: "AI 编程助手额度监控",
  ProductName: "AgentCD",
  LegalCopyright: "Hikari",
};
export const VERIFIER_TEST = "locally_prepared_production_manifest_uses_client_verifier";

export function exeDetailProblems(actual, version) {
  const expected = {
    ...EXE_DETAILS,
    FileVersion: version,
    ProductVersion: version,
    FileVersionRaw: `${version}.0`,
    ProductVersionRaw: `${version}.0`,
  };
  return Object.entries(expected)
    .filter(([field, value]) => actual[field] !== value)
    .map(([field, value]) => `${field} is ${JSON.stringify(actual[field] ?? null)}, expected ${JSON.stringify(value)}`);
}

// `cargo test -- --list` prints "<path>: test"; the verifier lives somewhere under the updater module.
export function findTest(listing, name) {
  const found = listing
    .split(/\r?\n/)
    .map((line) => /^(\S+): test$/.exec(line.trim())?.[1])
    .filter((path) => path && (path === name || path.endsWith(`::${name}`)));
  if (found.length > 1) throw new Error(`More than one test is named ${name}.`);
  return found[0] ?? null;
}

const root = resolve(fileURLToPath(new URL("..", import.meta.url)));

function cargoTest(extra, env = process.env) {
  const result = spawnSync("cargo", ["test", "-p", "agentcd", "--lib", "--locked", ...extra], {
    cwd: root,
    env,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "inherit"],
    maxBuffer: 64 * 1024 * 1024,
  });
  if (result.error) throw result.error;
  return result;
}

function rustVerifier(manifestPath) {
  const listing = cargoTest(["--", "--list", "--ignored"]);
  if (listing.status !== 0) throw new Error("cargo test --list failed.");
  const test = findTest(listing.stdout, VERIFIER_TEST);
  if (!test) return "skipped: Rust verifier test missing";
  const run = cargoTest(["--", "--ignored", "--exact", test], { ...process.env, AGENTCD_RELEASE_MANIFEST: manifestPath });
  process.stdout.write(run.stdout);
  if (run.status !== 0 || !/test result: ok\. 1 passed/.test(run.stdout))
    throw new Error("The Rust client verifier rejected the manifest.");
  return `passed (${test})`;
}

function main() {
  const { values } = parseArgs({
    options: {
      "notes-file": { type: "string" },
      kid: { type: "string", default: "f1" },
      "key-dir": { type: "string" },
      "no-build": { type: "boolean", default: false },
    },
  });
  if (!values["notes-file"]) throw new Error("Usage: node tools/release.mjs --notes-file <file> [--kid f1|f2] [--key-dir <dir>] [--no-build]");
  const version = releaseVersion(root);
  const notes = parseNotes(readFileSync(resolve(values["notes-file"]), "utf8"));
  const kid = values.kid;
  if (!PRODUCTION_KIDS.includes(kid)) throw new Error("A production release is signed with f1 or f2.");
  const publicKeys = JSON.parse(readFileSync(join(root, "src-tauri", "update-keys-public.json"), "utf8"));
  const key = createPrivateKey(readFileSync(resolve(values["key-dir"] ?? join(root, ".update-keys"), `${kid}.pk8.pem`)));
  if (rawPublicKey(key) !== publicKeys[kid]) throw new Error(`The ${kid} signing key does not match update-keys-public.json.`);
  const testKey = JSON.parse(readFileSync(join(root, "src-tauri/src/app/updater/test-key-public.json"), "utf8")).t1;
  if (typeof testKey !== "string" || Buffer.from(testKey, "base64").length !== 32) throw new Error("test-key-public.json has no t1 key.");

  console.log(`AgentCD ${version}: ${notes.split("\n").length} note(s), signing with ${kid}.`);
  // The third-party notices shipped in the app must match the dependencies being built.
  execSync("node scripts/build-notices.mjs --check", { cwd: root, stdio: "inherit" });
  if (!values["no-build"]) execSync("npm run tauri -- build -- --locked", { cwd: root, stdio: "inherit" });
  const exe = join(process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : join(root, "target"), "release", EXE_NAME);
  if (!existsSync(exe) || statSync(exe).size > PACKAGE_LIMIT) throw new Error(`Missing or oversized ${exe}.`);

  const details = JSON.parse(
    execFileSync(
      "powershell.exe",
      ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", join(root, "tools", "read-exe-version.ps1"), exe],
      { encoding: "utf8" },
    ),
  );
  const problems = exeDetailProblems(details, version);
  if (problems.length) throw new Error(`Executable details are wrong: ${problems.join("; ")}.`);
  const bytes = readFileSync(exe);
  verifyReleaseBytes(bytes, testKey);

  const out = join(root, "artifacts", "release", version);
  mkdirSync(out, { recursive: true });
  const payload = buildPayload({ version, notes, bytes, published: new Date().toISOString().slice(0, 10) });
  copyFileSync(exe, join(out, EXE_NAME));
  const manifestPath = join(out, "update.json");
  writeFileSync(manifestPath, signEnvelope(payload, key, kid));

  const copied = readFileSync(join(out, EXE_NAME));
  const signed = verifyEnvelope(readFileSync(manifestPath), publicKeys, { version });
  if (signed.package.size !== copied.length || signed.package.sha256 !== sha256Hex(copied))
    throw new Error("The manifest does not describe the copied exe.");
  let sums = sumsLine(signed.package.sha256, EXE_NAME);
  if (existsSync(join(out, MAC_ZIP_NAME))) sums += sumsLine(sha256Hex(readFileSync(join(out, MAC_ZIP_NAME))), MAC_ZIP_NAME);
  writeFileSync(join(out, "SHA256SUMS.txt"), sums);
  console.log("Node verifier: passed");

  const rust = rustVerifier(manifestPath);
  console.log(`Rust verifier: ${rust}`);
  process.stdout.write(`\nPrepared AgentCD ${version} in ${out}\n${sums}Nothing was uploaded.\n`);
  if (rust.startsWith("skipped")) {
    console.error("Do not publish: the manifest has not been checked by the client's own verifier.");
    process.exitCode = 2;
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (error) {
    console.error(`Release stopped: ${error.message}`);
    process.exitCode = 1;
  }
}

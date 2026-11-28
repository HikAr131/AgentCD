// node --test "tools/*.test.mjs"
import { after, test } from "node:test";
import assert from "node:assert/strict";
import { generateKeyPairSync } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { lockedVersion, releaseVersion, workspaceVersion } from "./release-version.mjs";
import {
  MANIFEST_LIMIT,
  MANIFEST_URL,
  NOTES_LIMIT,
  PACKAGE_LIMIT,
  REDIRECT_HOSTS,
  RELEASE_PAGE,
  DOWNLOAD_PREFIX,
  EXE_NAME,
  buildPayload,
  packageUrl,
  parseNotes,
  rawPublicKey,
  sha256Hex,
  signEnvelope,
  verifyEnvelope,
  verifyReleaseBytes,
} from "./release-manifest.mjs";
import { EXE_DETAILS, VERIFIER_TEST, exeDetailProblems, findTest } from "./release.mjs";
import { allowedHop, download } from "./verify-update-release.mjs";
import { prepareUpdateFixture } from "./prepare-update-fixture.mjs";

const root = new URL("..", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");
const scratch = [];
const tempDir = (prefix) => {
  const dir = mkdtempSync(join(tmpdir(), `agentcd-tools-${prefix}-`));
  scratch.push(dir);
  return dir;
};
after(() => {
  for (const dir of scratch) rmSync(dir, { recursive: true, force: true });
});

function keyPair() {
  const { privateKey } = generateKeyPairSync("ed25519");
  return { privateKey, keys: { f1: rawPublicKey(privateKey) } };
}

function signed(body, privateKey, kid = "f1") {
  return signEnvelope(Buffer.from(`${JSON.stringify(body, null, 2)}\n`), privateKey, kid);
}

test("release version parsing reads the single workspace version", () => {
  assert.equal(workspaceVersion('[workspace.package]\nversion = "0.0.1"\n[profile.release]\nversion = "9.9.9"\n'), "0.0.1");
  assert.throws(() => workspaceVersion('[package]\nversion = "0.0.1"\n'));
  assert.throws(() => workspaceVersion('[workspace.package]\nversion = "0.0.1"\nversion = "0.0.2"\n'));
  assert.equal(lockedVersion('[[package]]\nname = "agentcd"\nversion = "0.0.3"\n', "agentcd"), "0.0.3");
  assert.equal(lockedVersion('[[package]]\nname = "agentcd-core"\nversion = "0.0.3"\n', "agentcd"), null);
});

test("this checkout's versions agree with tauri.conf.json", () => {
  assert.equal(releaseVersion(fileURLToPath(root)), JSON.parse(read("src-tauri/tauri.conf.json")).version);
});

test("a version that disagrees anywhere stops the release", () => {
  const dir = tempDir("versions");
  const tree = (version, overrides = {}) => {
    const files = {
      "src-tauri/tauri.conf.json": JSON.stringify({ version }),
      "package.json": JSON.stringify({ version }),
      "package-lock.json": JSON.stringify({ version, packages: { "": { version } } }),
      "Cargo.toml": `[workspace]\nmembers = ["app"]\n\n[workspace.package]\nversion = "${version}"\n`,
      "app/Cargo.toml": '[package]\nname = "app"\nversion.workspace = true\n',
      "Cargo.lock": `[[package]]\nname = "app"\nversion = "${version}"\n`,
      ...overrides,
    };
    for (const [file, text] of Object.entries(files)) {
      mkdirSync(join(dir, file, ".."), { recursive: true });
      writeFileSync(join(dir, file), text);
    }
  };
  tree("0.1.0");
  assert.equal(releaseVersion(dir), "0.1.0");
  tree("0.1.0", { "package.json": JSON.stringify({ version: "0.0.9" }) });
  assert.throws(() => releaseVersion(dir), /package\.json is 0\.0\.9/);
  tree("0.1.0", { "app/Cargo.toml": '[package]\nname = "app"\nversion = "0.0.9"\n' });
  assert.throws(() => releaseVersion(dir), /app\/Cargo\.toml is 0\.0\.9/);
  tree("0.1.0", { "Cargo.lock": "" });
  assert.throws(() => releaseVersion(dir), /Cargo\.lock app is missing/);
  tree("0.0.10");
  assert.throws(() => releaseVersion(dir), /one digit per segment/);
});

test("notes: one per line, blank lines and bullets dropped", () => {
  assert.equal(parseNotes("﻿- First\r\n\r\n  * Second  \n\nThird\n"), "First\nSecond\nThird");
  assert.throws(() => parseNotes("\n \n"));
  assert.throws(() => parseNotes("x".repeat(NOTES_LIMIT + 1)));
});

test("the payload keeps Reforge's field names and order and verifies after signing", () => {
  const { privateKey, keys } = keyPair();
  const bytes = Buffer.from("exe bytes");
  const payload = buildPayload({ version: "0.0.2", notes: "A\nB", bytes, published: "2026-11-27" });
  const body = JSON.parse(payload);
  assert.deepEqual(Object.keys(body), ["format", "version", "notes", "published", "package", "release_page"]);
  assert.deepEqual(Object.keys(body.package), ["urls", "size", "sha256"]);
  assert.deepEqual(body.package, {
    urls: ["https://github.com/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe"],
    size: bytes.length,
    sha256: sha256Hex(bytes),
  });
  assert.equal(body.release_page, "https://github.com/HikAr131/AgentCD/releases/latest");
  const envelope = signEnvelope(payload, privateKey, "f1");
  assert.deepEqual(Object.keys(JSON.parse(envelope)), ["kid", "payload", "signature"]);
  assert.equal(Buffer.from(JSON.parse(envelope).payload, "base64").equals(payload), true);
  assert.equal(verifyEnvelope(envelope, keys, { version: "0.0.2" }).version, "0.0.2");
  assert.throws(() => verifyEnvelope(envelope, keys, { version: "0.0.3" }), /version/);
});

test("tampering, foreign keys and bad fields are all rejected", () => {
  const { privateKey, keys } = keyPair();
  const good = JSON.parse(buildPayload({ version: "0.0.2", notes: "A", bytes: Buffer.from("x"), published: "2026-11-27" }));
  const envelope = JSON.parse(signed(good, privateKey));
  const tampered = Buffer.from(envelope.payload, "base64");
  tampered[0] = 0x21;
  assert.throws(() => verifyEnvelope(Buffer.from(JSON.stringify({ ...envelope, payload: tampered.toString("base64") })), keys), /Signature/);
  assert.throws(() => verifyEnvelope(signed(good, privateKey, "t1"), { ...keys, t1: keys.f1 }), /Untrusted/);
  assert.throws(() => verifyEnvelope(signed(good, generateKeyPairSync("ed25519").privateKey), keys), /Signature/);
  const edits = [
    (m) => (m.format = 2),
    (m) => (m.version = "next"),
    (m) => (m.notes = "x".repeat(NOTES_LIMIT + 1)),
    (m) => (m.package.size = 0),
    (m) => (m.package.size = PACKAGE_LIMIT + 1),
    (m) => (m.package.sha256 = "z".repeat(64)),
    (m) => (m.package.urls = ["https://github.com/HikAr131/AgentCD-history/releases/download/v0.0.2/AgentCD.exe"]),
    (m) => (m.release_page = "https://github.com/HikAr131/AgentCD/releases/tag/v0.0.2"),
  ];
  for (const edit of edits) {
    const body = structuredClone(good);
    edit(body);
    assert.throws(() => verifyEnvelope(signed(body, privateKey), keys), /invalid/, JSON.stringify(body));
  }
  assert.throws(() => verifyEnvelope(Buffer.alloc(MANIFEST_LIMIT + 1, 0x20), keys));
});

test("the release guard rejects every development marker encoding", () => {
  const key = JSON.parse(read("src-tauri/src/app/updater/test-key-public.json")).t1;
  verifyReleaseBytes(Buffer.from("AgentCD production payload"), key);
  for (const marker of ["--update-manifest-url", '"t1"', key])
    for (const encoding of ["utf8", "utf16le"]) assert.throws(() => verifyReleaseBytes(Buffer.from(marker, encoding), key));
  assert.throws(() => verifyReleaseBytes(Buffer.from(key, "base64"), key));
});

test("exe details must match the approved values exactly", () => {
  const good = {
    ...EXE_DETAILS,
    FileVersion: "0.0.1",
    ProductVersion: "0.0.1",
    FileVersionRaw: "0.0.1.0",
    ProductVersionRaw: "0.0.1.0",
  };
  assert.equal(EXE_DETAILS.FileDescription, "AI 编程助手额度监控");
  assert.deepEqual(exeDetailProblems(good, "0.0.1"), []);
  assert.equal(exeDetailProblems({ ...good, FileDescription: "AgentCD" }, "0.0.1").length, 1);
  assert.equal(exeDetailProblems(good, "0.0.2").length, 4);
});

test("the Rust verifier test is found by its last path segment only", () => {
  const listing = `app::updater::service::tests::${VERIFIER_TEST}: test\nother::tests::x_${VERIFIER_TEST}: test\n\n1 test, 0 benchmarks\n`;
  assert.equal(findTest(listing, VERIFIER_TEST), `app::updater::service::tests::${VERIFIER_TEST}`);
  assert.equal(findTest("0 tests, 0 benchmarks\n", VERIFIER_TEST), null);
});

test("post-upload download follows only the redirects the client allows", async () => {
  const first = packageUrl("0.0.2");
  assert.equal(allowedHop(first, true), true);
  assert.equal(allowedHop("https://objects.githubusercontent.com/github-production-release-asset/1?sig=x", false), true);
  assert.equal(allowedHop("https://objects.githubusercontent.com/x", true), false);
  assert.equal(allowedHop("https://evil.example/AgentCD.exe", false), false);
  assert.equal(allowedHop("http://github.com/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe", true), false);
  const body = Buffer.from("published exe");
  const fake = (routes) => async (url) => {
    const route = routes[url];
    if (!route) throw new Error(`unexpected ${url}`);
    return route.location
      ? new Response(null, { status: 302, headers: { location: route.location } })
      : new Response(route.body, { status: 200 });
  };
  const asset = "https://release-assets.githubusercontent.com/asset?sig=1";
  const got = await download(first, body.length, fake({ [first]: { location: asset }, [asset]: { body } }));
  assert.deepEqual(got, { size: body.length, sha256: sha256Hex(body), hops: 1 });
  await assert.rejects(download(first, body.length - 1, fake({ [first]: { body } })), /larger/);
  await assert.rejects(download(first, 10, fake({ [first]: { location: "https://evil.example/x" } })), /refuse/);
});

test("the release tools and the client verifier agree on the contract", () => {
  const manifest = read("src-tauri/src/app/updater/manifest.rs");
  const constant = (name) => new RegExp(`const ${name}: &str =\\s*"([^"]+)";`).exec(manifest)?.[1];
  const product = (name) => {
    const expr = new RegExp(`const ${name}: \\w+ = ([\\d\\s*_]+);`).exec(manifest)?.[1];
    return expr.split("*").reduce((total, part) => total * Number(part.replace(/[_\s]/g, "")), 1);
  };
  assert.equal(constant("RELEASE_PAGE"), RELEASE_PAGE);
  assert.equal(constant("MANIFEST_URL"), MANIFEST_URL);
  assert.equal(constant("DOWNLOAD_PREFIX"), DOWNLOAD_PREFIX);
  assert.equal(constant("PACKAGE_SUFFIX"), `/${EXE_NAME}`);
  assert.equal(product("MANIFEST_LIMIT"), MANIFEST_LIMIT);
  assert.equal(product("PACKAGE_LIMIT"), PACKAGE_LIMIT);
  assert.equal(Number(/notes\.len\(\) > ([\d_]+)/.exec(manifest)?.[1].replace(/_/g, "")), NOTES_LIMIT);
  for (const host of REDIRECT_HOSTS) assert.ok(manifest.includes(`"${host}"`), host);

  const transaction = read("src-tauri/src/app/updater/transaction.rs");
  const fixture = read("tools/update-fixture.rs");
  const event = /format!\("(Local\\\\AgentCD\.UpdateReady\.\{pid\})"\)/.exec(transaction)?.[1];
  assert.ok(event && fixture.includes(event), "ready event name");
  for (const flag of ["AFTER_UPDATE", "UPDATE_FAILED"]) {
    const value = new RegExp(`const ${flag}: &str = "([^"]+)";`).exec(transaction)?.[1];
    assert.ok(value && fixture.includes(`"${value}"`), flag);
  }

  // Every fixture file the Rust tests open is one test-update.mjs provides.
  const updater = new URL("src-tauri/src/app/updater/", root);
  const tests = readdirSync(updater)
    .filter((file) => file.endsWith(".rs"))
    .map((file) => readFileSync(new URL(file, updater), "utf8").split("#[cfg(test)]").slice(1).join("\n"))
    .join("\n");
  assert.ok(tests.includes(`fn ${VERIFIER_TEST}()`) && tests.includes('"AGENTCD_RELEASE_MANIFEST"'), "release verifier test");
  assert.ok(tests.includes('"AGENTCD_UPDATE_FIXTURES"'));
  const provided = ["test-key-public.json", "manifest-url.txt", "node-manifest.json", "node-old-manifest.json", "ready.exe", "crash.exe"];
  const used = new Set([...tests.matchAll(/(?<![.\w])(?:fixtures|root)\.join\("([^"]+)"\)/g)].map((m) => m[1]));
  assert.ok(used.size > 0);
  for (const name of used) assert.ok(provided.includes(name), name);
  const served = read("tools/test-update.mjs");
  for (const name of provided.filter((name) => !name.endsWith(".exe"))) assert.ok(served.includes(`"${name}"`), name);
  assert.ok(served.includes('for (const mode of ["ready", "crash"])') && served.includes("`${mode}.exe`"));
});

test("every workflow action is pinned to a full commit SHA and the default token is read-only", () => {
  const workflows = new URL(".github/workflows/", root);
  for (const file of readdirSync(workflows)) {
    const text = readFileSync(new URL(file, workflows), "utf8");
    const uses = [...text.matchAll(/^\s*(?:-\s*)?uses:\s*(\S+)/gm)].map((m) => m[1]);
    assert.ok(uses.length > 0, file);
    for (const use of uses) assert.match(use, /^[\w.-]+\/[\w.-]+@[0-9a-f]{40}$/, `${file}: ${use}`);
    assert.match(text, /^permissions:\s*\n\s+contents: read\s*$/m, file);
  }
});

test("a clean fixture copy generates its own t1 without copying or touching keys", () => {
  const source = tempDir("source");
  const destination = tempDir("copy");
  for (const directory of ["tools", "src-tauri/src/app/updater", ".update-keys"]) mkdirSync(join(source, directory), { recursive: true });
  writeFileSync(join(source, ".gitignore"), ".update-keys/\n");
  writeFileSync(join(source, ".update-keys/f1.pk8.pem"), "must never be copied");
  const original = '{"t1":"old public key"}\n';
  writeFileSync(join(source, "src-tauri/src/app/updater/test-key-public.json"), original);
  copyFileSync(new URL("./update-keygen.mjs", import.meta.url), join(source, "tools/update-keygen.mjs"));
  prepareUpdateFixture(source, destination, [".gitignore", "tools/update-keygen.mjs", "src-tauri/src/app/updater/test-key-public.json"]);
  assert.equal(readFileSync(join(source, "src-tauri/src/app/updater/test-key-public.json"), "utf8"), original);
  assert.equal(existsSync(join(destination, ".update-keys/f1.pk8.pem")), false);
  assert.equal(existsSync(join(destination, ".update-keys/t1.pk8.pem")), true);
  assert.notEqual(readFileSync(join(destination, "src-tauri/src/app/updater/test-key-public.json"), "utf8"), original);
  assert.throws(() => prepareUpdateFixture(source, destination, [".update-keys/f1.pk8.pem"]));
  assert.throws(() => prepareUpdateFixture(source, destination, ["../outside.txt"]));
});

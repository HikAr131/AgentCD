// Checks a published release from the outside, the way the client will see it:
//   1. downloads the public AgentCD.exe URL from the signed local update.json (following the same
//      redirect hosts the client allows) and compares size and SHA-256;
//   2. unless --assets-only, fetches the raw update.json from GitHub and compares it byte for byte.
//   node tools/verify-update-release.mjs [--assets-only] [--dir artifacts/release/<version>]
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { releaseVersion } from "./release-version.mjs";
import { DOWNLOAD_PREFIX, EXE_NAME, MANIFEST_LIMIT, MANIFEST_URL, REDIRECT_HOSTS, verifyEnvelope } from "./release-manifest.mjs";

const HEADERS = { "User-Agent": "AgentCD-release-check", "Cache-Control": "no-cache" };

// The first hop must be the release download URL; redirects may only go to GitHub's asset hosts.
export function allowedHop(text, first) {
  let url;
  try {
    url = new URL(text);
  } catch {
    return false;
  }
  if (url.protocol !== "https:" || url.port || url.username || url.password || url.hash) return false;
  if (first || url.hostname === "github.com")
    return (
      url.hostname === "github.com" &&
      url.pathname.startsWith(DOWNLOAD_PREFIX) &&
      url.pathname.endsWith(`/${EXE_NAME}`) &&
      !url.search &&
      !url.pathname.includes("%")
    );
  return REDIRECT_HOSTS.includes(url.hostname);
}

export async function download(start, limit, fetchImpl = fetch) {
  let url = start;
  for (let hop = 0; hop <= 5; hop += 1) {
    if (!allowedHop(url, hop === 0)) throw new Error(`The client would refuse ${hop ? "the redirect to " : ""}${url}.`);
    const response = await fetchImpl(url, { redirect: "manual", headers: HEADERS, signal: AbortSignal.timeout(300_000) });
    if ([301, 302, 303, 307, 308].includes(response.status)) {
      const next = response.headers.get("location");
      await response.body?.cancel();
      if (!next) throw new Error(`Redirect without a location from ${url}.`);
      url = new URL(next, url).href;
      continue;
    }
    if (response.status !== 200) throw new Error(`${url} answered HTTP ${response.status}.`);
    const hash = createHash("sha256");
    let size = 0;
    for await (const chunk of response.body) {
      size += chunk.length;
      if (size > limit) throw new Error(`The download is larger than the manifest's ${limit} bytes.`);
      hash.update(chunk);
    }
    return { size, sha256: hash.digest("hex"), hops: hop };
  }
  throw new Error("Too many redirects.");
}

async function main() {
  const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
  const { values } = parseArgs({ options: { "assets-only": { type: "boolean", default: false }, dir: { type: "string" } } });
  const dir = resolve(values.dir ?? join(root, "artifacts", "release", releaseVersion(root)));
  const local = readFileSync(join(dir, "update.json"));
  const keys = JSON.parse(readFileSync(join(root, "src-tauri", "update-keys-public.json"), "utf8"));
  const payload = verifyEnvelope(local, keys);
  let failed = false;
  const report = (ok, text) => {
    console.log(`${ok ? "ok  " : "FAIL"} ${text}`);
    if (!ok) failed = true;
  };
  console.log(`AgentCD ${payload.version}: signed local manifest is valid.`);
  for (const url of payload.package.urls) {
    try {
      const got = await download(url, payload.package.size);
      report(
        got.size === payload.package.size && got.sha256 === payload.package.sha256,
        `${url} (${got.hops} redirect(s)): ${got.size} bytes, sha256 ${got.sha256}`,
      );
    } catch (error) {
      report(false, `${url}: ${error.message}`);
    }
  }
  if (!values["assets-only"]) {
    try {
      const response = await fetch(MANIFEST_URL, { redirect: "error", headers: HEADERS, signal: AbortSignal.timeout(60_000) });
      const body = Buffer.from(await response.arrayBuffer());
      if (response.status !== 200) report(false, `${MANIFEST_URL}: HTTP ${response.status}`);
      else {
        const same = body.length <= MANIFEST_LIMIT && body.equals(local);
        report(same, `${MANIFEST_URL}: ${same ? "identical to" : "differs from"} the local update.json`);
        if (!same) console.log("     raw.githubusercontent.com may serve a cached copy for a few minutes; retry before acting.");
      }
    } catch (error) {
      report(false, `${MANIFEST_URL}: ${error.message}`);
    }
  }
  if (failed) process.exitCode = 1;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url))
  await main().catch((error) => {
    console.error(`FAIL ${error.message}`);
    process.exitCode = 1;
  });

// Update manifest format shared with the client verifier (src-tauri/src/app/updater/manifest.rs):
// envelope {kid, payload, signature}; payload is the raw JSON bytes, signed with Ed25519 as-is.
import { createHash, createPublicKey, sign, verify } from "node:crypto";

export const REPO = "HikAr131/AgentCD";
export const EXE_NAME = "AgentCD.exe";
export const MAC_ZIP_NAME = "AgentCD-macOS.zip";
export const MANIFEST_URL = `https://raw.githubusercontent.com/${REPO}/main/update.json`;
// The client accepts exactly this page (manifest.rs RELEASE_PAGE).
export const RELEASE_PAGE = `https://github.com/${REPO}/releases/latest`;
export const DOWNLOAD_PREFIX = `/${REPO}/releases/download/`;
export const REDIRECT_HOSTS = [
  "release-assets.githubusercontent.com",
  "objects.githubusercontent.com",
  "github-releases.githubusercontent.com",
];
export const MANIFEST_LIMIT = 256 * 1024;
export const PACKAGE_LIMIT = 256 * 1024 * 1024;
export const NOTES_LIMIT = 16384;
export const PRODUCTION_KIDS = ["f1", "f2"];

const SPKI_ED25519 = Buffer.from("302a300506032b6570032100", "hex");

export const packageUrl = (version) => `https://github.com${DOWNLOAD_PREFIX}v${version}/${EXE_NAME}`;
export const sha256Hex = (bytes) => createHash("sha256").update(bytes).digest("hex");

// One note per line. Blank lines, a BOM and a leading "- " or "* " bullet are dropped so the same
// file can also be the GitHub Release description.
export function parseNotes(text) {
  const lines = text
    .replace(/^﻿/, "")
    .split(/\r?\n/)
    .map((line) => line.trim().replace(/^[-*]\s+/, "").trim())
    .filter(Boolean);
  if (!lines.length) throw new Error("The notes file has no notes.");
  const notes = lines.join("\n");
  if (Buffer.byteLength(notes, "utf8") > NOTES_LIMIT) throw new Error(`Notes exceed ${NOTES_LIMIT} bytes.`);
  return notes;
}

export function buildPayload({ version, notes, bytes, published }) {
  if (!bytes.length || bytes.length > PACKAGE_LIMIT) throw new Error("Package size is out of range.");
  const body = {
    format: 1,
    version,
    notes,
    published,
    package: { urls: [packageUrl(version)], size: bytes.length, sha256: sha256Hex(bytes) },
    release_page: RELEASE_PAGE,
  };
  return Buffer.from(`${JSON.stringify(body, null, 2)}\n`);
}

export function rawPublicKey(privateKey) {
  return createPublicKey(privateKey).export({ format: "der", type: "spki" }).subarray(-32).toString("base64");
}

export function publicKeyFromRaw(base64) {
  const raw = Buffer.from(base64, "base64");
  if (raw.length !== 32) throw new Error("Public key is not 32 bytes.");
  return createPublicKey({ key: Buffer.concat([SPKI_ED25519, raw]), format: "der", type: "spki" });
}

export function signEnvelope(payload, privateKey, kid) {
  const signature = sign(null, payload, privateKey);
  return Buffer.from(
    `${JSON.stringify({ kid, payload: payload.toString("base64"), signature: signature.toString("base64") }, null, 2)}\n`,
  );
}

// Mirrors the client's checks; returns the parsed payload. `keys` is update-keys-public.json.
export function verifyEnvelope(bytes, keys, { version } = {}) {
  if (bytes.length > MANIFEST_LIMIT) throw new Error("Manifest is larger than the client accepts.");
  const envelope = JSON.parse(bytes.toString("utf8"));
  const { kid } = envelope;
  if (!PRODUCTION_KIDS.includes(kid) || typeof keys[kid] !== "string") throw new Error(`Untrusted key id ${kid}.`);
  if (typeof envelope.payload !== "string" || typeof envelope.signature !== "string")
    throw new Error("Envelope fields are missing.");
  const payload = Buffer.from(envelope.payload, "base64");
  const signature = Buffer.from(envelope.signature, "base64");
  if (payload.toString("base64") !== envelope.payload || signature.length !== 64)
    throw new Error("Envelope is not canonical base64.");
  if (!verify(null, payload, publicKeyFromRaw(keys[kid]), signature)) throw new Error("Signature verification failed.");
  const body = JSON.parse(payload.toString("utf8"));
  const pkg = body.package ?? {};
  const problems = [];
  if (body.format !== 1) problems.push("format");
  if (typeof body.version !== "string" || !/^\d+\.\d+\.\d+$/.test(body.version)) problems.push("version");
  if (version !== undefined && body.version !== version) problems.push(`version ${body.version} != ${version}`);
  if (typeof body.notes !== "string" || Buffer.byteLength(body.notes, "utf8") > NOTES_LIMIT) problems.push("notes");
  if (!Number.isSafeInteger(pkg.size) || pkg.size <= 0 || pkg.size > PACKAGE_LIMIT) problems.push("package.size");
  if (typeof pkg.sha256 !== "string" || !/^[0-9a-f]{64}$/.test(pkg.sha256)) problems.push("package.sha256");
  if (!Array.isArray(pkg.urls) || pkg.urls.length !== 1 || pkg.urls[0] !== packageUrl(body.version))
    problems.push("package.urls");
  if (body.release_page !== RELEASE_PAGE) problems.push("release_page");
  if (problems.length) throw new Error(`Manifest payload is invalid: ${problems.join(", ")}.`);
  return body;
}

// The production exe must not carry the development update channel (test key t1 or the
// --update-manifest-url switch), as text in either encoding or as raw key bytes.
export function verifyReleaseBytes(bytes, testKey) {
  const markers = [
    ["--update-manifest-url", "--update-manifest-url"],
    ['"t1"', 't1 key id ("t1")'],
    [testKey, "t1 public key"],
  ];
  for (const [text, label] of markers) {
    for (const encoding of ["utf8", "utf16le"])
      if (bytes.includes(Buffer.from(text, encoding)))
        throw new Error(`Release exe contains the development marker ${label} (${encoding}).`);
  }
  if (bytes.includes(Buffer.from(testKey, "base64"))) throw new Error("Release exe contains the t1 public key bytes.");
}

export const sumsLine = (hash, name) => `${hash}  ${name}\n`;

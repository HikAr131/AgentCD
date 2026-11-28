// Generates the Ed25519 update-signing keys. Production: main key f1 and backup key f2, public
// halves in src-tauri/update-keys-public.json. Test (--test): key t1 for the development-only
// update channel. Private keys go to .update-keys/ (git-ignored) and are never overwritten or
// rotated by this script; the owner keeps an offline backup and moves f2 offline.
import { generateKeyPairSync } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const test = args.includes("--test");
if (!test && !args.includes("--production")) throw new Error("Pass --production (f1/f2) or --test (t1).");
const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
const keyDir = join(root, ".update-keys");
if (!readFileSync(join(root, ".gitignore"), "utf8").split(/\r?\n/).includes(".update-keys/"))
  throw new Error("The private key directory must be git-ignored.");
if (existsSync(keyDir) && (!lstatSync(keyDir).isDirectory() || lstatSync(keyDir).isSymbolicLink()))
  throw new Error("Unsafe key directory.");
mkdirSync(keyDir, { recursive: true });
const publicPath = join(root, "src-tauri", test ? "src/app/updater/test-key-public.json" : "update-keys-public.json");
const keys = existsSync(publicPath) ? JSON.parse(readFileSync(publicPath, "utf8")) : {};
for (const kid of test ? ["t1"] : ["f1", "f2"]) {
  const privatePath = join(keyDir, `${kid}.pk8.pem`);
  if (existsSync(privatePath)) {
    if (!keys[kid]) throw new Error(`Existing ${kid} private key has no public record; manual recovery required.`);
    continue;
  }
  if (keys[kid]) throw new Error(`${kid} public key already exists. Refusing to rotate it.`);
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  writeFileSync(privatePath, privateKey.export({ format: "pem", type: "pkcs8" }), { flag: "wx", mode: 0o600 });
  keys[kid] = publicKey.export({ format: "der", type: "spki" }).subarray(-32).toString("base64");
}
mkdirSync(join(publicPath, ".."), { recursive: true });
writeFileSync(publicPath, `${JSON.stringify(keys, null, 2)}\n`);
console.log(
  test
    ? "Test key t1 generated; its private half stays in .update-keys."
    : "f1/f2 generated. Back up .update-keys offline now and move f2.pk8.pem off this machine.",
);

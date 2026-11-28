// Local end-to-end check of the Windows updater (npm run test:update). It never touches GitHub:
//   1. builds the handoff fixtures (ready.exe answers the handoff, crash.exe dies without it);
//   2. serves a manifest signed with the development key t1 for 0.0.2 on 127.0.0.1;
//   3. runs the updater's ignored Rust tests against them;
//   4. unless --skip-host, drives real renames, handoffs, crashes and recovery with host fixtures
//      that link the updater library (tools/update-host-fixture.rs).
// Fixtures live outside the repository (AGENTCD_FIXTURE_DIR, default <system temp>/agentcd-update-fixtures).
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash, createPrivateKey, sign } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import assert from "node:assert/strict";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "node:http";
import { prepareUpdateFixture } from "./prepare-update-fixture.mjs";
import { RELEASE_PAGE } from "./release-manifest.mjs";

const VERIFIER_TEST = "locally_prepared_production_manifest_uses_client_verifier";
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const pause = (ms) => new Promise((done) => setTimeout(done, ms));

function fixtureDir() {
  if (process.env.AGENTCD_FIXTURE_DIR) return resolve(process.env.AGENTCD_FIXTURE_DIR);
  return join(tmpdir(), "agentcd-update-fixtures");
}

// Collects the rlib paths and native search paths of a `--message-format=json` cargo run.
function cargoJson(args, options) {
  return new Promise((done, fail) => {
    const artifacts = new Map();
    const linked = new Set();
    const child = spawn("cargo", [...args, "--message-format=json"], { ...options, stdio: ["ignore", "pipe", "inherit"] });
    let pending = "";
    child.stdout.on("data", (chunk) => {
      pending += chunk;
      const lines = pending.split("\n");
      pending = lines.pop();
      for (const line of lines) {
        let message;
        try {
          message = JSON.parse(line);
        } catch {
          process.stdout.write(`${line}\n`);
          continue;
        }
        if (message.reason === "compiler-artifact") {
          const rlib = message.filenames.find((file) => file.endsWith(".rlib"));
          if (rlib) artifacts.set(message.target.name, rlib);
        } else if (message.reason === "build-script-executed") {
          for (const path of message.linked_paths) linked.add(path);
        } else if (message.message?.rendered) process.stdout.write(message.message.rendered);
      }
    });
    child.on("error", fail);
    child.on("exit", (code) => done({ code, artifacts, linked }));
  });
}

async function main() {
  const root = resolve(fileURLToPath(new URL("..", import.meta.url)));
  const skipHost = process.argv.includes("--skip-host");
  const out = fixtureDir();
  mkdirSync(out, { recursive: true });
  const keyPath = join(root, ".update-keys", "t1.pk8.pem");
  if (!existsSync(keyPath)) {
    // A fresh checkout has no t1: run from a copy that generates its own, leaving this tree alone.
    const files = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: root, encoding: "utf8" })
      .split("\0")
      .filter((file) => file && existsSync(join(root, file)));
    const isolated = prepareUpdateFixture(root, mkdtempSync(join(out, "clean-source-")), files);
    console.log(`Running with isolated test keys at ${isolated}; this checkout's keys are unchanged.`);
    const child = spawnSync(process.execPath, [join(isolated, "tools", "test-update.mjs"), ...process.argv.slice(2)], {
      cwd: isolated,
      stdio: "inherit",
      env: { ...process.env, AGENTCD_FIXTURE_DIR: join(isolated, ".fixtures") },
    });
    if (child.error) throw child.error;
    process.exit(child.status ?? 1);
  }
  const target = resolve(process.env.CARGO_TARGET_DIR || join(root, "target"));
  // The Rust tests' temp dirs go here; one whose relaunched fixture outlives the test stays behind.
  const rustTemp = join(out, "agentcd-rust-tmp");
  rmSync(rustTemp, { recursive: true, force: true });
  mkdirSync(rustTemp);

  for (const mode of ["ready", "crash"])
    execFileSync("rustc", ["--edition=2024", join(root, "tools", "update-fixture.rs"), "--cfg", `fixture_${mode}`, "-o", join(out, `${mode}.exe`)], {
      cwd: root,
      stdio: "inherit",
    });
  let bytes = readFileSync(join(out, "ready.exe"));
  const key = createPrivateKey(readFileSync(keyPath));
  let manifest;
  const server = createServer((req, res) => {
    if (req.url === "/update.json") {
      res.writeHead(200, { "Content-Length": manifest.length });
      res.end(manifest);
    } else if (req.url === "/AgentCD.exe") {
      res.writeHead(200, { "Content-Length": bytes.length });
      res.end(bytes);
    } else if (req.url === "/redirect-evil") {
      res.writeHead(302, { Location: "http://192.0.2.1/AgentCD.exe" });
      res.end();
    } else if (req.url === "/oversize") {
      res.writeHead(200, { "Content-Length": 300000000 });
      res.end();
    } else {
      res.writeHead(404);
      res.end();
    }
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const base = `http://127.0.0.1:${server.address().port}`;
  const envelope = (version) => {
    const payload = Buffer.from(
      `${JSON.stringify(
        {
          format: 1,
          version,
          notes: "Local fixture only",
          unknownField: "must remain compatible",
          package: { urls: [`${base}/AgentCD.exe`], size: bytes.length, sha256: sha256(bytes) },
          release_page: RELEASE_PAGE,
        },
        null,
        2,
      )}\n`,
    );
    return Buffer.from(JSON.stringify({ kid: "t1", payload: payload.toString("base64"), signature: sign(null, payload, key).toString("base64") }));
  };
  manifest = envelope("0.0.2");
  writeFileSync(join(out, "node-manifest.json"), manifest);
  writeFileSync(join(out, "node-old-manifest.json"), envelope("0.0.1"));
  writeFileSync(join(out, "manifest-url.txt"), `${base}/update.json`);
  copyFileSync(join(root, "src-tauri", "src", "app", "updater", "test-key-public.json"), join(out, "test-key-public.json"));

  const env = { ...process.env, TEMP: rustTemp, TMP: rustTemp, CARGO_TARGET_DIR: target, AGENTCD_UPDATE_FIXTURES: out };
  try {
    // Asynchronous on purpose: the fixture server runs on this process's event loop.
    const status = await new Promise((done, fail) => {
      const child = spawn(
        "cargo",
        ["test", "-p", "agentcd", "--lib", "--locked", "updater", "--", "--ignored", "--test-threads=1", "--skip", VERIFIER_TEST],
        { cwd: root, env, stdio: "inherit" },
      );
      child.on("error", fail);
      child.on("exit", done);
    });
    if (status !== 0) throw new Error(`The updater's ignored Rust tests failed (exit ${status}).`);
    if (skipHost) {
      console.log("Host fixture scenarios skipped (--skip-host).");
      return;
    }

    const built = await cargoJson(["build", "-p", "agentcd", "--lib", "--locked"], { cwd: root, env });
    if (built.code !== 0) throw new Error("cargo build of agentcd_lib failed.");
    const rlib = (name) => {
      const path = built.artifacts.get(name);
      if (!path) throw new Error(`Cargo did not report the ${name} artifact.`);
      return path;
    };
    const externs = ["agentcd_lib", "serde_json"].flatMap((name) => ["--extern", `${name}=${rlib(name)}`]);
    const native = [...built.linked].flatMap((path) => ["-L", path]);
    for (const mode of ["ready", "crash"])
      execFileSync(
        "rustc",
        [
          "--edition=2024",
          "-C", "target-feature=+crt-static",
          "-L", `dependency=${join(target, "debug", "deps")}`,
          ...native,
          ...externs,
          join(root, "tools", "update-host-fixture.rs"),
          "--cfg", `fixture_${mode}`,
          "-o", join(out, `host-${mode}.exe`),
        ],
        { cwd: root, stdio: "inherit" },
      );
    const hostReady = readFileSync(join(out, "host-ready.exe"));
    const hostCrash = readFileSync(join(out, "host-crash.exe"));
    const probe = spawnSync(join(out, "host-ready.exe"), ["--fixture-probe-production"], { stdio: "inherit" });
    if (probe.status !== 0) throw new Error("AgentCD is running (its single-instance lock is held). Quit it and run again.");

    const scenarios = join(out, "agentcd-host-scenarios");
    rmSync(scenarios, { recursive: true, force: true });
    mkdirSync(scenarios);
    const fresh = (name) => mkdtempSync(join(scenarios, `${name}-`));
    const launch = (exe, args, scope) => spawn(exe, args, { stdio: "inherit", env: { ...process.env, AGENTCD_FIXTURE_SCOPE: scope } });
    const exitOf = (child) =>
      new Promise((done, fail) => {
        if (child.exitCode !== null) return done(child.exitCode);
        child.on("error", fail);
        child.on("exit", done);
      });
    const run = async (exe, args, scope) => {
      const code = await exitOf(launch(exe, args, scope));
      if (code !== 0) throw new Error(`${exe} ${args.join(" ")} exited ${code}.`);
    };
    const waitFile = async (file, child) => {
      const limit = Date.now() + 10000;
      while (!existsSync(file)) {
        if (child.exitCode !== null) throw new Error(`Fixture exited before ${file}.`);
        if (Date.now() > limit) {
          child.kill();
          throw new Error(`Fixture timed out before ${file}.`);
        }
        await pause(20);
      }
    };
    const payloadFor = (package_) =>
      JSON.stringify({ format: 1, version: "0.0.2", package: { urls: [], size: package_.length, sha256: sha256(package_) }, release_page: "" });

    for (const mode of ["ready", "crash"]) {
      const dir = fresh(mode);
      writeFileSync(join(dir, "AgentCD.exe"), hostReady);
      const next = mode === "ready" ? hostReady : hostCrash;
      writeFileSync(join(dir, "package.exe"), next);
      writeFileSync(join(dir, "payload.json"), payloadFor(next));
      await run(join(dir, "AgentCD.exe"), ["--fixture-install", join(dir, "package.exe"), join(dir, "payload.json")], `AgentCD.Fixture.${mode}.${process.pid}`);
      await pause(1800);
      assert.equal(readFileSync(join(dir, "outcome.txt"), "utf8"), mode === "ready" ? "Ready" : "RolledBack");
      assert.equal(existsSync(join(dir, "AgentCD.old.exe")), false);
      // The ready package has the same bytes as the old exe; new-ready.txt shows the handoff ran.
      assert.equal(readFileSync(join(dir, "AgentCD.exe")).equals(hostReady), true);
      assert.equal(existsSync(join(dir, mode === "ready" ? "new-ready.txt" : "booted.txt")), true);
      assert.equal(existsSync(join(dir, "rolled-back.txt")), mode === "crash");
      console.log(`Running-image ${mode} handoff passed.`);
    }

    {
      const dir = fresh("interrupt");
      writeFileSync(join(dir, "AgentCD.exe"), hostReady);
      const scope = `AgentCD.Fixture.interrupt.${process.pid}`;
      const child = launch(join(dir, "AgentCD.exe"), ["--fixture-interrupt"], scope);
      await waitFile(join(dir, "interrupted.txt"), child);
      child.kill();
      await exitOf(child);
      bytes = hostReady;
      manifest = envelope("0.0.2");
      await run(join(dir, "AgentCD.old.exe"), ["--fixture-service-install", "--update-manifest-url", `${base}/update.json`], scope);
      await pause(1800);
      assert.equal(existsSync(join(dir, "AgentCD.exe")), true);
      assert.equal(existsSync(join(dir, "AgentCD.old.exe")), false);
      assert.equal(readFileSync(join(dir, "outcome.txt"), "utf8"), "Ready");
      assert.equal(existsSync(join(dir, "new-ready.txt")), true);
      console.log("Interruption between renames, startup self-heal and an immediate service update passed.");
    }

    {
      const dir = fresh("after-swap");
      writeFileSync(join(dir, "AgentCD.exe"), hostReady);
      writeFileSync(join(dir, "package.exe"), hostCrash);
      writeFileSync(join(dir, "payload.json"), payloadFor(hostCrash));
      const scope = `AgentCD.Fixture.after-swap.${process.pid}`;
      const interrupted = launch(join(dir, "AgentCD.exe"), ["--fixture-interrupt-after-swap", join(dir, "package.exe"), join(dir, "payload.json")], scope);
      await waitFile(join(dir, "swapped-before-handoff.txt"), interrupted);
      interrupted.kill();
      await exitOf(interrupted);
      assert.equal(await exitOf(launch(join(dir, "AgentCD.exe"), ["--fixture-plain-start"], scope)), 23);
      assert.equal(readFileSync(join(dir, "AgentCD.old.exe")).equals(hostReady), true);
      copyFileSync(join(out, "host-ready.exe"), join(dir, "holder.exe"));
      const holder = launch(join(dir, "holder.exe"), ["--fixture-hold-production"], `AgentCD.Fixture.active.${process.pid}`);
      await waitFile(join(dir, "production-held.txt"), holder);
      try {
        assert.equal(await exitOf(launch(join(dir, "AgentCD.old.exe"), [], scope)), 1);
        assert.equal(readFileSync(join(dir, "AgentCD.exe")).equals(hostCrash), true);
        assert.equal(readFileSync(join(dir, "AgentCD.old.exe")).equals(hostReady), true);
        assert.equal(existsSync(join(dir, "AgentCD.new.exe")), false);
      } finally {
        holder.kill();
        await exitOf(holder);
      }
      const recovering = launch(join(dir, "AgentCD.old.exe"), ["--fixture-wait-ready"], scope);
      await waitFile(join(dir, "recovered-before-ready.txt"), recovering);
      assert.equal(readFileSync(join(dir, "AgentCD.exe")).equals(hostReady), true);
      assert.equal(readFileSync(join(dir, "AgentCD.new.exe")).equals(hostCrash), true);
      assert.equal(existsSync(join(dir, "AgentCD.old.exe")), false);
      writeFileSync(join(dir, "allow-ready.txt"), "continue");
      assert.equal(await exitOf(recovering), 0);
      assert.equal(existsSync(join(dir, "AgentCD.new.exe")), false);
      assert.equal(existsSync(join(dir, "booted.txt")), true);
      console.log("Completed-swap interruption, crashed new version, refusal while AgentCD runs and explicit old recovery passed.");
    }
  } finally {
    server.closeAllConnections();
    await new Promise((done) => server.close(done));
  }
  console.log(`All update fixture checks passed. Fixtures: ${out}`);
}

if (process.env.NODE_TEST_CONTEXT) {
  // `node --test` discovers test-*.mjs; this is a command, not a unit test file.
  const { test } = await import("node:test");
  test("updater fixture pass", { skip: "run npm run test:update" }, () => {});
} else {
  await main();
}

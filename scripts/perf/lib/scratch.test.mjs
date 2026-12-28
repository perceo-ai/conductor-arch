// The scratch daemon is stopped by the number saved when it was started, and
// only while that is still the same process.
//
// This starts and stops processes, so it runs on a build machine only.

import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { once } from "node:events";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { Scratch } from "./scratch.mjs";

test("only the daemon that was started is stopped", { skip: !process.env.GITHUB_ACTIONS }, async (t) => {
  const root = mkdtempSync(join(tmpdir(), "scratch-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  writeFileSync(join(root, "archcar"), "#!/bin/sh\nfor i in $(seq 120); do sleep 1; done\n");
  chmodSync(join(root, "archcar"), 0o755);
  process.env.PERF_BIN_DIR = root;
  const start = async () => {
    const scratch = new Scratch(root, { root });
    scratch.rpc = async () => true;
    await scratch.start();
    return [scratch, scratch.daemon];
  };

  const [first, daemon] = await start();
  // Another run finds the number, but another process has it by now.
  const saved = JSON.parse(readFileSync(first.daemonFile, "utf8"));
  writeFileSync(first.daemonFile, JSON.stringify({ ...saved, started: "someone else" }));
  new Scratch(root, { root }).stop();
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.equal(daemon.exitCode ?? daemon.signalCode, null, "it was not the same process");

  daemon.kill();
  await once(daemon, "exit");

  const [second, again] = await start();
  const ended = once(again, "exit");
  second.stop();
  assert.equal((await ended)[1], "SIGTERM");
  second.stop();
});

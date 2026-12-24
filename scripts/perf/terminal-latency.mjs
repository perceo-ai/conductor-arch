#!/usr/bin/env node
// How fast is a terminal, measured where the apps sit?
//
// Both desktop apps draw a shell the same way: they send keys with
// `send_input` (raw_terminal), wait for `session_screen_updated`, and read the
// screen with `get_session_screen`. This script does exactly that against a
// scratch daemon and reports what a person would feel:
//
//   - key to echo: from sending one key to reading a screen that shows it
//   - a burst of output: how long `seq 1 N` takes to reach its last line, how
//     many screens the daemon announced on the way, and the longest gap
//     between two of them (a gap is a frozen terminal)
//
// The figures are a floor for either app: drawing comes on top.
//
// Usage: node scripts/perf/terminal-latency.mjs [--keys 60] [--lines 200000]
//   PERF_BIN_DIR=<dir with archcar and archductor>  PERF_ROOT=<scratch dir>

import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { createConnection } from "node:net";
import { randomUUID } from "node:crypto";
import { Scratch, stats, fmtMs } from "./lib/scratch.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, "../..");

function arg(name, fallback) {
  const index = process.argv.indexOf(`--${name}`);
  return index < 0 ? fallback : Number(process.argv[index + 1]);
}

const KEYS = arg("keys", 60);
const LINES = arg("lines", 200_000);

const scratch = new Scratch(repoRoot, {
  root: process.env.PERF_ROOT ?? "/tmp/archductor-perf-terminal",
});

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const now = () => Number(process.hrtime.bigint()) / 1e6;

/** The event stream, as the apps hold it open. */
function subscribe(onEvent) {
  const socket = createConnection(scratch.socket);
  let buffer = "";
  socket.on("connect", () => {
    socket.write(`${JSON.stringify({ id: randomUUID(), payload: { type: "subscribe" } })}\n`);
  });
  socket.on("data", (chunk) => {
    buffer += chunk;
    for (;;) {
      const newline = buffer.indexOf("\n");
      if (newline < 0) break;
      const line = buffer.slice(0, newline);
      buffer = buffer.slice(newline + 1);
      try {
        onEvent(JSON.parse(line).payload);
      } catch {
        // A line that is not an event is not ours to judge.
      }
    }
  });
  return socket;
}

async function request(payload) {
  return (await scratch.rpc(payload)).message.payload;
}

async function main() {
  const repo = scratch.reset();
  await scratch.start();
  let events;
  try {
    scratch.cliRun([
      "archcar",
      "add-repository",
      repo,
      "--name",
      "demo",
      "--default-branch",
      "main",
      "--workspace-parent",
      join(scratch.root, "ws"),
    ]);
    scratch.cliRun(["archcar", "create-workspace", "demo", "term", "perf/term"]);

    let session = null;
    let changed = () => {};
    // Counts screens announced, so a change that arrives while a read is in
    // flight is noticed when the read returns rather than waited for.
    let changes = 0;
    const stamps = [];
    events = subscribe((event) => {
      if (event.type === "session_started" && event.kind === "shell") session = event.session_id;
      if (event.type === "session_screen_updated" && event.session_id === session) {
        stamps.push(now());
        changes += 1;
        changed();
      }
    });
    await sleep(200);
    await request({ type: "spawn_session", workspace: "term", kind: "shell" });
    for (let waited = 0; session === null && waited < 100; waited += 1) await sleep(50);
    if (session === null) throw new Error("the shell never started");

    const screen = async () =>
      (await request({ type: "get_session_screen", session_id: session })).screen ?? "";
    const send = (input) =>
      request({ type: "send_input", session_id: session, input, kind: "raw_terminal" });
    /** Read the screen on every change until `seen(screen)`. */
    const until = async (seen, limitMs) => {
      const started = now();
      for (;;) {
        const before = changes;
        if (seen(await screen())) return;
        if (now() - started > limitMs) throw new Error("the screen never showed it");
        // A screen announced during that read is newer than what it returned.
        if (changes !== before) continue;
        await Promise.race([new Promise((resolve) => (changed = resolve)), sleep(250)]);
      }
    };

    // A plain prompt, so nothing but the echo changes the screen.
    await sleep(1500);
    await send("exec /bin/sh\r");
    await sleep(500);
    await send("PS1='$ '; clear\r");
    await until((text) => text.trim() === "$", 10_000);

    // Key to echo. Each key waits a different time first, so the samples
    // cover every phase of whatever the daemon's own rhythm is.
    const echo = [];
    let typed = "";
    for (let key = 0; key < KEYS; key += 1) {
      await sleep(120 + Math.random() * 130);
      const letter = String.fromCharCode(97 + (key % 26));
      typed += letter;
      const expected = `$ ${typed}`;
      const started = now();
      const sent = send(letter);
      await until((text) => text.includes(expected), 5_000);
      echo.push(now() - started);
      await sent;
      if (typed.length >= 40) {
        await send("\u0015");
        typed = "";
        await until((text) => text.trim() === "$", 5_000);
      }
    }
    await send("\u0015clear\r");
    await sleep(400);

    // A burst of output.
    stamps.length = 0;
    const cpuBefore = scratch.cpuSeconds();
    // One clock for all of it: from the command being sent to its last
    // line being read, input delivery included.
    const started = now();
    await send(`seq 1 ${LINES}; echo done-$((40+2))\r`);
    await until((text) => text.includes("done-42"), 120_000);
    const burst = now() - started;
    const during = stamps.filter((stamp) => stamp >= started);
    const gaps = during.slice(1).map((stamp, index) => stamp - during[index]);
    const cpu = scratch.cpuSeconds() - cpuBefore;

    const echoStats = stats(echo);
    console.log(`\nterminal, ${scratch.archcar}\n`);
    console.log(
      `  key to echo (${echoStats.n} keys) : median ${fmtMs(echoStats.median)}  ` +
        `p95 ${fmtMs(echoStats.p95)}  min ${fmtMs(echoStats.min)}  max ${fmtMs(echoStats.max)}`,
    );
    console.log(`  seq 1 ${LINES}            : ${fmtMs(burst)} to the last line`);
    console.log(
      `    screens announced        : ${during.length}  ` +
        `(${(during.length / (burst / 1000)).toFixed(0)}/s)`,
    );
    console.log(
      `    longest gap between two  : ${gaps.length ? fmtMs(Math.max(...gaps)) : "n/a"}  ` +
        `median ${gaps.length ? fmtMs(stats(gaps).median) : "n/a"}`,
    );
    console.log(`    daemon CPU seconds       : ${cpu}`);
    await request({ type: "kill_session", session_id: session });
  } finally {
    events?.destroy();
    scratch.stop();
  }
}

main().catch((error) => {
  console.error(error);
  scratch.stop();
  process.exit(1);
});

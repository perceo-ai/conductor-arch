#!/usr/bin/env node
// How fresh is a workspace's git status, and what does keeping it fresh cost?
//
// Four questions, each answered against a scratch daemon:
//
//   1. Idle cost: with several workspaces open and nothing changing, how many
//      git subprocesses, how much daemon CPU, and how many git-driven events
//      does the daemon spend per minute?
//   2. Freshness: after a file is written in a worktree, how long until
//      `list_workspaces` reports it?
//   3. Large repo: what does one status derivation cost on a big tree, and how
//      long does the same freshness take there?
//   4. Ignored churn: when a build writes thousands of gitignored files, how
//      much refresh work does that cause?
//
// Usage: node scripts/perf/git-status-refresh.mjs [--workspaces 8] [--idle-s 60]
//        [--large-files 40000] [--trials 5]
// PERF_BIN_DIR=/path/to/saved/build measures a different build (the baseline).

import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { createConnection } from "node:net";
import { randomUUID } from "node:crypto";
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { Scratch, stats, fmtMs } from "./lib/scratch.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, "../..");

function arg(name, fallback) {
  const index = process.argv.indexOf(`--${name}`);
  return index < 0 ? fallback : Number(process.argv[index + 1]);
}

const WORKSPACES = arg("workspaces", 8);
const IDLE_SECONDS = arg("idle-s", 60);
const LARGE_FILES = arg("large-files", 40_000);
const TRIALS = arg("trials", 5);
const FRESH_TIMEOUT_MS = 40_000;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const scratch = new Scratch(repoRoot, { root: "/tmp/archductor-perf-git-refresh", countGit: true });

/** Count every event the daemon broadcasts, by type and workspace. */
function subscribe() {
  const events = [];
  const socket = createConnection(scratch.socket);
  let buffer = "";
  socket.on("connect", () => {
    socket.write(`${JSON.stringify({ id: randomUUID(), payload: { type: "subscribe" } })}\n`);
  });
  socket.on("data", (chunk) => {
    buffer += chunk;
    let newline;
    while ((newline = buffer.indexOf("\n")) >= 0) {
      const line = buffer.slice(0, newline);
      buffer = buffer.slice(newline + 1);
      try {
        const message = JSON.parse(line);
        events.push({ at: performance.now(), event: message.payload ?? message });
      } catch {
        // not an event line
      }
    }
  });
  socket.on("error", () => {});
  return {
    events,
    close: () => socket.destroy(),
    gitEventsSince(start) {
      return events.filter(
        ({ at, event }) =>
          at >= start && (event.type === "inventory_changed" || event.type === "workspace_git_changed"),
      ).length;
    },
  };
}

async function changedFiles(workspace) {
  const res = await scratch.rpc({ type: "list_workspaces" });
  const row = res.message.payload.workspaces.find((w) => w.name === workspace);
  return row?.changed_files ?? -1;
}

/** Write a new untracked file and time until the daemon's inventory shows it. */
async function freshness(workspace, worktree, label) {
  const samples = [];
  for (let trial = 0; trial < TRIALS; trial += 1) {
    // Space the trials out by a non-round amount, so a fixed polling tick
    // cannot line up with every write.
    await sleep(1_300 + trial * 700);
    const before = await changedFiles(workspace);
    writeFileSync(join(worktree, `fresh-${label}-${trial}-${Date.now()}.txt`), "new\n");
    const started = performance.now();
    let seen = false;
    while (performance.now() - started < FRESH_TIMEOUT_MS) {
      if ((await changedFiles(workspace)) > before) {
        seen = true;
        break;
      }
      await sleep(50);
    }
    samples.push(seen ? performance.now() - started : FRESH_TIMEOUT_MS);
  }
  return stats(samples);
}

async function idle(subscription, seconds) {
  scratch.resetGitSpawns();
  const cpuBefore = scratch.cpuSeconds();
  const started = performance.now();
  await sleep(seconds * 1000);
  return {
    spawns: scratch.gitSpawns(),
    cpu: scratch.cpuSeconds() - cpuBefore,
    events: subscription.gitEventsSince(started),
  };
}

function git(cwd, ...args) {
  const res = spawnSync("git", ["-C", cwd, ...args], { encoding: "utf8", maxBuffer: 1 << 28 });
  if (res.status !== 0) throw new Error(`git ${args.join(" ")}: ${res.stderr}`);
  return res.stdout;
}

/** A repository with LARGE_FILES tracked files and a gitignored build dir. */
function makeLargeRepo() {
  const repo = join(scratch.root, "large");
  mkdirSync(repo, { recursive: true });
  git(repo, "init", "-q", "--initial-branch", "main");
  git(repo, "config", "user.email", "perf@example.com");
  git(repo, "config", "user.name", "Perf Bench");
  const perDir = 100;
  for (let dir = 0; dir < LARGE_FILES / perDir; dir += 1) {
    const path = join(repo, "src", `mod${dir}`);
    mkdirSync(path, { recursive: true });
    for (let file = 0; file < perDir; file += 1) {
      writeFileSync(join(path, `f${file}.rs`), `// file ${dir}/${file}\nfn f() {}\n`);
    }
  }
  writeFileSync(join(repo, ".gitignore"), "build/\nnode_modules/\n");
  git(repo, "add", "-A");
  git(repo, "commit", "-q", "-m", "seed");
  return repo;
}

function timeMin(fn, n = 5) {
  const samples = [];
  for (let i = 0; i < n; i += 1) {
    const started = performance.now();
    fn();
    samples.push(performance.now() - started);
  }
  return stats(samples);
}

async function rpcTime(request, n = 5) {
  const samples = [];
  for (let i = 0; i < n; i += 1) {
    const started = performance.now();
    await scratch.rpc(request);
    samples.push(performance.now() - started);
  }
  return stats(samples);
}

async function main() {
  const repo = scratch.reset();
  const large = makeLargeRepo();
  await scratch.start();
  const subscription = subscribe();
  try {
    const wsRoot = join(scratch.root, "ws");
    scratch.cliRun(["archcar", "add-repository", repo, "--name", "demo", "--default-branch", "main", "--workspace-parent", wsRoot]);
    for (let i = 1; i <= WORKSPACES; i += 1) {
      scratch.cliRun(["archcar", "create-workspace", "demo", `ws-${i}`, `perf/ws-${i}`]);
    }
    const worktree = (name) =>
      JSON.parse(scratch.sql(`SELECT json_object('p', path) FROM workspaces WHERE name = '${name}'`)).p;

    // Let startup priming and the first refresh pass settle.
    await sleep(20_000);
    console.log(`# git status refresh — ${WORKSPACES} small workspaces, binaries ${scratch.archcar}`);
    const quiet = await idle(subscription, IDLE_SECONDS);
    console.log(
      `idle ${IDLE_SECONDS}s, ${WORKSPACES} workspaces: ${quiet.spawns} git spawns ` +
        `(${((quiet.spawns / IDLE_SECONDS) * 60).toFixed(0)}/min), ` +
        `${quiet.cpu.toFixed(2)}s daemon CPU, ${quiet.events} git-driven events`,
    );

    const small = await freshness("ws-1", worktree("ws-1"), "small");
    console.log(
      `freshness after write (small): median ${fmtMs(small.median)}, min ${fmtMs(small.min)}, max ${fmtMs(small.max)}`,
    );

    // Large repository: two workspaces.
    scratch.cliRun(["archcar", "add-repository", large, "--name", "large", "--default-branch", "main", "--workspace-parent", wsRoot]);
    scratch.cliRun(["archcar", "create-workspace", "large", "big-1", "perf/big-1"]);
    scratch.cliRun(["archcar", "create-workspace", "large", "big-2", "perf/big-2"]);
    const bigTree = worktree("big-1");
    await sleep(20_000);

    const status = timeMin(() => git(bigTree, "status", "--porcelain", "--untracked-files=all"));
    console.log(`large repo (${LARGE_FILES} files): one \`git status\` min ${fmtMs(status.min)}, median ${fmtMs(status.median)}`);
    const changes = await rpcTime({ type: "get_workspace_changes", workspace: "big-1", scope: "uncommitted" });
    console.log(`large repo: get_workspace_changes(uncommitted) median ${fmtMs(changes.median)}`);
    const checks = await rpcTime({ type: "get_checks_summary", workspace: "big-1" });
    console.log(`large repo: get_checks_summary median ${fmtMs(checks.median)}`);

    const bigIdle = await idle(subscription, IDLE_SECONDS);
    console.log(
      `idle ${IDLE_SECONDS}s, ${WORKSPACES + 2} workspaces incl. 2 large: ${bigIdle.spawns} git spawns, ` +
        `${bigIdle.cpu.toFixed(2)}s daemon CPU, ${bigIdle.events} git-driven events`,
    );

    const bigFresh = await freshness("big-1", bigTree, "large");
    console.log(
      `freshness after write (large): median ${fmtMs(bigFresh.median)}, min ${fmtMs(bigFresh.min)}, max ${fmtMs(bigFresh.max)}`,
    );

    // Ignored churn: a build writing thousands of gitignored files.
    await sleep(6_000);
    scratch.resetGitSpawns();
    const cpuBefore = scratch.cpuSeconds();
    const churnStart = performance.now();
    for (let batch = 0; batch < 10; batch += 1) {
      const dir = join(bigTree, "build", `out${batch}`);
      mkdirSync(dir, { recursive: true });
      for (let file = 0; file < 300; file += 1) writeFileSync(join(dir, `o${file}.o`), "bin");
      await sleep(1_000);
    }
    await sleep(10_000);
    console.log(
      `ignored churn (3000 files under build/ over 10s, +10s settle): ${scratch.gitSpawns()} git spawns, ` +
        `${(scratch.cpuSeconds() - cpuBefore).toFixed(2)}s daemon CPU, ` +
        `${subscription.gitEventsSince(churnStart)} git-driven events`,
    );
  } finally {
    subscription.close();
    scratch.stop();
  }
}

main().catch((err) => {
  console.error(err);
  scratch.stop();
  process.exit(1);
});

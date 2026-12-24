// Fake `window.archductor` for the long-chat bench (scripts/perf/long-chat-bench.mjs).
//
// Injected as an init script, so it must be self-contained: no imports, no
// closure over Node values. Config arrives through `window.__BENCH_CONFIG__`,
// set by a one-line init script registered just before this one.
//
// It serves one repository with three workspaces:
//   - "long-chat": one thread of `turns` synthetic turns, each a user message,
//     reasoning, three tool cards (command, file read, diff) and an assistant
//     reply with a fenced code block — the shape a real agent turn projects to.
//   - "short-chat": a 3-turn thread, the "other" workspace a user switches from.
//   - "long-chat-2": a second long thread, to measure what keeping two long
//     histories resident costs.
//
// Responses go through JSON.parse(JSON.stringify(...)) so every pull hands the
// renderer fresh objects, the way the real IPC bridge (structured clone) does.
(() => {
  const cfg = window.__BENCH_CONFIG__ || {};
  const TURNS = cfg.turns ?? 2000;
  const RPC_DELAY_MS = cfg.rpcDelayMs ?? 0;
  const seen = (window.__BENCH_RPC__ = []);
  const unhandled = (window.__BENCH_UNHANDLED__ = []);

  // Deterministic PRNG so every run renders the same chat.
  function rng(seed) {
    let s = seed >>> 0;
    return () => {
      s = (s * 1664525 + 1013904223) >>> 0;
      return s / 4294967296;
    };
  }
  const WORDS =
    "the renderer store projection timeline daemon socket workspace thread turn reply markdown highlight code block memory heap node scroll anchor window measure row height cache evict history fetch slice item event provider session agent tool command diff file patch test build check".split(
      " ",
    );
  function words(r, n) {
    const out = [];
    for (let i = 0; i < n; i++) out.push(WORDS[Math.floor(r() * WORDS.length)]);
    return out.join(" ");
  }
  function codeBlock(r, turn) {
    const lines = [];
    const n = 8 + Math.floor(r() * 18);
    for (let i = 0; i < n; i++) {
      lines.push(
        `  const ${WORDS[Math.floor(r() * WORDS.length)]}${i} = await fetch${i}("${words(r, 2)}", { turn: ${turn}, size: ${Math.floor(r() * 9000)} });`,
      );
    }
    return "```ts\nexport async function step" + turn + "() {\n" + lines.join("\n") + "\n  return null;\n}\n```";
  }
  function terminal(r) {
    const lines = [];
    const n = 10 + Math.floor(r() * 30);
    for (let i = 0; i < n; i++) lines.push(`\u001b[32m✓\u001b[0m ${words(r, 6)} (${Math.floor(r() * 90)}ms)`);
    return lines.join("\n");
  }
  function diff(r, turn) {
    const lines = [`diff --git a/src/file${turn}.ts b/src/file${turn}.ts`, `--- a/src/file${turn}.ts`, `+++ b/src/file${turn}.ts`, "@@ -1,12 +1,14 @@"];
    for (let i = 0; i < 14; i++) lines.push((i % 3 === 0 ? "+" : i % 3 === 1 ? "-" : " ") + words(r, 7));
    return lines.join("\n");
  }

  function makeThread(threadId, turns, label) {
    const r = rng(threadId * 7919);
    const items = [];
    let seq = 0;
    const push = (render_class, title, body, extra = {}) => {
      seq += 1;
      items.push({
        id: `t${threadId}-i${seq}`,
        sequence: seq,
        render_class,
        role_label: render_class === "user_chat" ? "user" : "assistant",
        title,
        body,
        status: "complete",
        stream_state: "complete",
        timeline_seq: seq,
        ...extra,
      });
    };
    for (let t = 0; t < turns; t++) {
      // One marker near the start of the thread, far outside the newest rows
      // the renderer fetches: find-in-chat only reaches it by pulling older
      // history in (scripts/perf/find-in-chat-smoke.mjs).
      const early = t === 1 ? `EARLY-ONLY-NEEDLE-${label} ` : "";
      push("user_chat", "", `Turn ${t}: ${early}${words(r, 12 + Math.floor(r() * 20))}?`);
      push("reasoning_card", "Thinking", words(r, 30 + Math.floor(r() * 40)));
      push("command_card", "Ran `pnpm vitest run src/lib`", terminal(r));
      push("file_card", `Read src/lib/file${t}.ts`, words(r, 80));
      push("diff_card", `Edited src/lib/file${t}.ts`, diff(r, t));
      const last = t === turns - 1;
      push(
        "assistant_chat",
        "",
        `## Step ${t}\n\n${words(r, 40)}.\n\n- ${words(r, 8)}\n- ${words(r, 8)}\n- \`${words(r, 1)}\` ${words(r, 6)}\n\n${codeBlock(r, t)}\n\n${words(r, 30)}.` +
          (last ? `\n\nEND-OF-CHAT-${label}` : ""),
      );
    }
    return items;
  }

  const workspaces = [
    { name: "long-chat", thread: 101, turns: TURNS },
    { name: "short-chat", thread: 201, turns: 3 },
    { name: "long-chat-2", thread: 301, turns: TURNS },
  ];
  const projections = new Map();
  function projection(threadId) {
    if (!projections.has(threadId)) {
      const ws = workspaces.find((w) => w.thread === threadId);
      projections.set(threadId, JSON.stringify(ws ? makeThread(threadId, ws.turns, ws.name) : []));
    }
    return projections.get(threadId);
  }
  // Messages the daemon stores alongside the projection: user prompts and the
  // assistant replies, which is what `get_chat_snapshot` returns.
  function messages(threadId) {
    const items = JSON.parse(projection(threadId));
    return items
      .filter((i) => i.render_class === "user_chat" || i.render_class === "assistant_chat")
      .map((i, idx) => ({
        id: threadId * 100000 + idx,
        thread_id: threadId,
        role: i.render_class === "user_chat" ? "user" : "assistant",
        content: i.body,
        created_at: "1766300000",
      }));
  }

  const now = String(Math.floor(Date.now() / 1000));
  const thread = (w) => ({
    id: w.thread,
    provider: "claude",
    title: `Chat in ${w.name}`,
    status: "idle",
    model: null,
    effort_mode: null,
    fast_mode: false,
    updated_at: now,
  });
  const summary = (w, i) => ({
    id: i + 1,
    name: w.name,
    repository_name: "bench-repo",
    path: `/tmp/bench/${w.name}`,
    branch: `bench/${w.name}`,
    base_ref: "main",
    status: "active",
    open_todos: 0,
    active_sessions: 0,
    run_running: false,
    changed_files: 0,
    diff_additions: 0,
    diff_deletions: 0,
    updated_at: now,
  });
  const clone = (v) => JSON.parse(JSON.stringify(v));

  function respond(p) {
    switch (p.type) {
      case "get_inventory_snapshot":
        return {
          type: "inventory_snapshot",
          repositories: [
            {
              id: 1,
              name: "bench-repo",
              root_path: "/tmp/bench/repo",
              default_branch: "main",
              remote_name: "origin",
              active_workspaces: workspaces.length,
              total_workspaces: workspaces.length,
            },
          ],
          workspaces: workspaces.map(summary),
          chat_threads: Object.fromEntries(workspaces.map((w) => [w.name, [thread(w)]])),
        };
      case "list_workspaces":
        return { type: "workspaces", workspaces: workspaces.map(summary) };
      case "list_repositories":
        return { type: "repositories", repositories: [] };
      case "get_setup_readiness":
        return { type: "setup_readiness", report: { rows: [], feedback: "", complete: true } };
      case "list_layout_presets":
        return { type: "layout_presets", presets: [] };
      case "list_chat_threads": {
        const w = workspaces.find((x) => x.name === p.workspace);
        return { type: "chat_threads", workspace: p.workspace, threads: w ? [thread(w)] : [] };
      }
      case "get_chat_snapshot":
        return {
          type: "chat_snapshot",
          snapshot: {
            thread_id: p.thread_id,
            messages: messages(p.thread_id),
            events: [],
            provider_events: [],
            queued_inputs: [],
          },
        };
      case "get_chat_projection": {
        // Main's projection pull is windowed: `limit` is a count of top-level
        // rows, and `total_top_level` tells the client how many there are.
        const all = JSON.parse(projection(p.thread_id));
        const top = all.filter((i) => i.parent_id == null);
        const limit = p.limit == null ? top.length : Math.max(0, p.limit);
        const kept = limit >= top.length ? all : all.slice(all.indexOf(top[top.length - limit]));
        return {
          type: "chat_projection",
          thread_id: p.thread_id,
          items: kept,
          total_top_level: top.length,
          active_subagent_count: 0,
          leading_user_turn: top.length > 0 && top[0].render_class === "user_chat",
        };
      }
      case "list_provider_interactions":
        return { type: "provider_interactions", interactions: [] };
      case "get_chat_plan":
        return { type: "chat_plan", thread_id: p.thread_id, plan_mode: false };
      case "get_settings":
        return { type: "settings", scope: "repository", toml: "" };
      case "list_background_tasks":
        return { type: "background_tasks", tasks: [] };
      case "list_agent_providers":
        return { type: "agent_providers", providers: [] };
      case "list_workspace_files":
        return { type: "workspace_files", workspace: p.workspace, files: [] };
      default:
        unhandled.push(p.type);
        return { type: "error", message: `bench: unhandled ${p.type}` };
    }
  }

  const noop = () => () => {};
  const ok = async () => ({ ok: true });
  window.archductor = {
    async request(payload) {
      seen.push(payload.type);
      if (RPC_DELAY_MS) await new Promise((r) => setTimeout(r, RPC_DELAY_MS));
      return clone(respond(payload));
    },
    async requestLocal(payload) {
      return this.request(payload);
    },
    ensureEvents: ok,
    onEvent: noop,
    onWindowFocus: noop,
    onUpdateReady: noop,
    window: { minimize() {}, toggleMaximize() {}, close() {} },
    selectFolder: async () => null,
    listGithubRepos: async () => ({ ok: true, repos: [] }),
    listGithubWork: async () => ({ ok: true, items: [] }),
    pathExists: async () => ({ exists: true }),
    clientsList: async () => ({ ok: true, activeId: null, clients: [] }),
    clientsAdd: async () => ({ ok: true, activeId: null, clients: [] }),
    clientsActivate: async () => ({ ok: true, activeId: null, clients: [] }),
    clientsRemove: async () => ({ ok: true, activeId: null, clients: [] }),
    clientsRename: async () => ({ ok: true, activeId: null, clients: [] }),
    listWorkspaceFiles: async () => ({ ok: true, files: [] }),
    repoAvatar: async () => ({ ok: false, error: "bench" }),
    openExternal: ok,
    fileAccessOpenSettings: ok,
    fileAccessRevealDaemon: ok,
    fileAccessRestartDaemon: ok,
    openWorkspaceApp: ok,
    checkForUpdates: async () => ({ ok: true, currentVersion: "0.0.0", updateAvailable: false }),
    updateState: async () => null,
    installUpdate: ok,
    pairingQr: async () => ({ ok: false, error: "bench" }),
    remoteGet: async () => ({ ok: true, address: null, source: null }),
    remoteSet: async () => ({ ok: false, error: "bench" }),
    remoteClear: ok,
  };
})();

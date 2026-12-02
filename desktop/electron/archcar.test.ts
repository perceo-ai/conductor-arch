import { EventEmitter } from "node:events";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  ArchcarBridge,
  endpointPath,
  envFromUnit,
  serviceEndpointPath,
  serviceNotReadyError,
  serviceOwnsEndpoint,
  serviceUnitPath,
  remoteHandlerBlock,
  parseClients,
  upsertClient,
  clientIdFrom,
  type ClientsFile,
  resolveRemoteConfig,
  parseSshAddress,
  isSshAddress,
  sshArgs,
  sshFailureHint,
} from "./archcar";

// Resolution order for server-hosted execution: environment variables win,
// then the remote profile shared with the CLI, then the local daemon (null).

const none = () => null;

// Mirrors the Rust tests in crates/core/src/archcar/remote.rs. The two parsers
// read the same saved profile, so a disagreement would send the app and the CLI
// to different daemons.
describe("ssh addresses", () => {
  it("parses user, host, port, and an explicit program", () => {
    expect(parseSshAddress("ssh://deploy@build.internal:2222/opt/bin/archductor")).toEqual({
      destination: "deploy@build.internal",
      port: 2222,
      program: "/opt/bin/archductor",
    });
    expect(parseSshAddress("ssh://devbox")).toEqual({
      destination: "devbox",
      port: null,
      program: "archductor",
    });
  });

  it("does not mistake an IPv6 literal for a port", () => {
    expect(parseSshAddress("ssh://[fe80::1]")).toEqual({
      destination: "[fe80::1]",
      port: null,
      program: "archductor",
    });
  });

  it("leaves a host:port address to the TCP transport", () => {
    expect(parseSshAddress("devbox:7420")).toBeNull();
    expect(isSshAddress("devbox:7420")).toBe(false);
    expect(isSshAddress("  ssh://devbox  ")).toBe(true);
  });

  it("throws on a malformed ssh address rather than falling back", () => {
    // Falling through to TCP would demand a token the user never supplied.
    expect(() => parseSshAddress("ssh://")).toThrow(/host/);
    expect(() => parseSshAddress("ssh://host:notaport")).toThrow(/port/);
  });

  it("builds ssh args that disable the pty and prompts", () => {
    const args = sshArgs({ destination: "deploy@host", port: 2222, program: "archductor" });

    expect(args).toContain("-T");
    expect(args).toContain("BatchMode=yes");
    expect(args).toContain("2222");
    expect(args.slice(-5)).toEqual([
      "deploy@host",
      "archductor",
      "archcar",
      "stdio-proxy",
      "--quiet",
    ]);
  });
});

describe("resolveRemoteConfig", () => {
  it("resolves an ssh:// profile with no token", () => {
    // Only the TCP transport needs a token, so a blank one here is complete
    // rather than half-written.
    const config = resolveRemoteConfig(
      {},
      () => JSON.stringify({ address: "ssh://deploy@host", token: "" }),
      none,
    );

    expect(config?.address).toBe("ssh://deploy@host");
    expect(config?.ssh).toEqual({
      destination: "deploy@host",
      port: null,
      program: "archductor",
    });
  });

  it("keeps ssh clients in the saved list even though they have no token", () => {
    // Requiring a token here dropped ssh clients, so the switcher showed
    // "This machine" while every request went to the remote daemon.
    const file = parseClients(
      JSON.stringify({
        active_id: "ssh-root-192-168-68-110",
        clients: [
          { id: "ssh-root-192-168-68-110", label: "perceo-control", address: "ssh://root@192.168.68.110", token: "" },
          { id: "tcp-box", label: "tcp box", address: "box:7420", token: "tok" },
          { id: "broken", label: "broken", address: "other:7420", token: "" },
        ],
      }),
      null,
    );

    expect(file.clients.map((c) => c.id)).toEqual(["ssh-root-192-168-68-110", "tcp-box"]);
    expect(file.active_id).toBe("ssh-root-192-168-68-110");
  });

  it("adopts a tokenless ssh profile when no client list exists", () => {
    const file = parseClients(null, JSON.stringify({ address: "ssh://deploy@host", token: "" }));

    expect(file.clients).toHaveLength(1);
    expect(file.clients[0]?.address).toBe("ssh://deploy@host");
    expect(file.active_id).toBe(file.clients[0]?.id);
  });

  it("resolves an ssh:// address from the environment without a token", () => {
    const config = resolveRemoteConfig({ ARCHDUCTOR_ARCHCAR_REMOTE: "ssh://devbox" }, none, none);

    expect(config?.ssh?.destination).toBe("devbox");
    expect(config?.token).toBe("");
  });
});

describe("resolveRemoteConfig", () => {
  it("returns null with no environment and no profile", () => {
    expect(resolveRemoteConfig({}, none, none)).toBeNull();
  });

  it("prefers the environment over the profile", () => {
    const config = resolveRemoteConfig(
      { ARCHDUCTOR_ARCHCAR_REMOTE: "devbox:7420", ARCHDUCTOR_ARCHCAR_TOKEN: "env-tok" },
      () => JSON.stringify({ address: "other:1", token: "profile-tok" }),
      none,
    );
    expect(config).toEqual({ address: "devbox:7420", token: "env-tok" });
  });

  it("falls back to the local token file when only the address is in the env", () => {
    const config = resolveRemoteConfig(
      { ARCHDUCTOR_ARCHCAR_REMOTE: "devbox:7420" },
      none,
      () => "file-tok\n",
    );
    expect(config).toEqual({ address: "devbox:7420", token: "file-tok" });
  });

  it("throws when the env names a remote but no token exists anywhere", () => {
    expect(() =>
      resolveRemoteConfig({ ARCHDUCTOR_ARCHCAR_REMOTE: "devbox:7420" }, none, none),
    ).toThrow(/token/);
  });

  it("uses the saved profile when the environment is silent", () => {
    const config = resolveRemoteConfig(
      {},
      () => JSON.stringify({ address: "devbox:7420", token: "profile-tok" }),
      none,
    );
    expect(config).toEqual({ address: "devbox:7420", token: "profile-tok" });
  });

  it("treats malformed or incomplete profiles as absent", () => {
    expect(resolveRemoteConfig({}, () => "not json", none)).toBeNull();
    expect(
      resolveRemoteConfig({}, () => JSON.stringify({ address: " ", token: "x" }), none),
    ).toBeNull();
  });
});

describe("endpointPath", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("prefers an explicit endpoint override", () => {
    vi.stubEnv("ARCHDUCTOR_ARCHCAR_ENDPOINT", "/tmp/custom-archcar.sock");
    expect(endpointPath()).toBe("/tmp/custom-archcar.sock");
  });

  it("uses the core-compatible short socket path when the state path is too long", () => {
    vi.stubEnv("XDG_STATE_HOME", `/tmp/${"deep/".repeat(30)}state`);
    vi.stubEnv("XDG_RUNTIME_DIR", "/tmp/runtime");

    const endpoint = endpointPath();

    expect(endpoint).toMatch(/^\/tmp\/runtime\/archcar-[0-9a-f]{16}\.sock$/);
    expect(Buffer.byteLength(endpoint)).toBeLessThan(100);
  });

  it("matches core when XDG_RUNTIME_DIR is empty", () => {
    vi.stubEnv("XDG_STATE_HOME", `/tmp/${"deep/".repeat(30)}state`);
    vi.stubEnv("XDG_RUNTIME_DIR", "");

    expect(endpointPath()).toMatch(/^archcar-[0-9a-f]{16}\.sock$/);
  });

  it("falls back to temp when XDG_RUNTIME_DIR is absent", () => {
    vi.stubEnv("XDG_STATE_HOME", `/tmp/${"deep/".repeat(30)}state`);
    // Force the var genuinely absent. `unstubAllEnvs()` restores the *real*
    // process env, and a Linux desktop/CI session has XDG_RUNTIME_DIR set
    // (e.g. /run/user/<uid>), so the "absent" branch never ran and the
    // endpoint resolved under /run/user instead of the temp fallback.
    vi.stubEnv("XDG_RUNTIME_DIR", undefined);

    expect(endpointPath()).toMatch(
      new RegExp(`^${escapeRegExp(path.join(os.tmpdir(), "archductor"))}/archcar-[0-9a-f]{16}\\.sock$`),
    );
  });
});

describe("installed background service", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("names the unit archductor installs on each platform", () => {
    expect(serviceUnitPath("darwin", "/Users/u")).toBe(
      "/Users/u/Library/LaunchAgents/ai.perceo.archductor.archcar.plist",
    );
    expect(serviceUnitPath("linux", "/home/u")).toBe(
      "/home/u/.config/systemd/user/archductor-archcar.service",
    );
    expect(serviceUnitPath("win32", "C:\\Users\\u")).toBeNull();
  });

  it("falls back to the HOME-derived endpoint for a missing unit or one without a pinned state dir", () => {
    expect(serviceEndpointPath(null, "/Users/u")).toBe(
      "/Users/u/.local/state/archductor/archcar.sock",
    );
    // A unit written before `service install` pinned the XDG base dirs.
    const oldUnit = "[Service]\nExecStart=/usr/bin/archcar\nEnvironment=PATH=/usr/bin\n";
    expect(serviceEndpointPath(oldUnit, "/home/u")).toBe(
      "/home/u/.local/state/archductor/archcar.sock",
    );
  });

  // The unit text below is what `systemd_unit`/`launchd_plist` in
  // crates/core/src/service.rs write for a pinned XDG_STATE_HOME.
  it("serves the XDG_STATE_HOME a systemd unit pins, not the HOME default", () => {
    const unit =
      "[Service]\nType=simple\nExecStart=/usr/bin/archcar\n" +
      'Environment=XDG_CONFIG_HOME="/home/u/.config"\n' +
      'Environment=XDG_STATE_HOME="/custom/xdg-state"\n' +
      "Restart=always\n";
    expect(envFromUnit(unit, "XDG_STATE_HOME")).toBe("/custom/xdg-state");
    expect(serviceEndpointPath(unit, "/home/u")).toBe("/custom/xdg-state/archductor/archcar.sock");
    // A client resolving its own endpoint under the same inherited
    // XDG_STATE_HOME now agrees with the service, so it waits.
    const unitPath = "/home/u/.config/systemd/user/archductor-archcar.service";
    const client = "/custom/xdg-state/archductor/archcar.sock";
    const serviceEndpoint = serviceEndpointPath(unit, "/home/u");
    expect(serviceEndpoint).not.toBeNull();
    expect(serviceOwnsEndpoint(client, unitPath, true, serviceEndpoint!)).toBe(true);
  });

  it("serves the XDG_STATE_HOME a launchd plist pins", () => {
    const plist = [
      "    <key>EnvironmentVariables</key>",
      "    <dict>",
      "        <key>XDG_STATE_HOME</key>",
      "        <string>/Users/u/state &amp; more &lt;x&gt;</string>",
      "    </dict>",
    ].join("\n");
    expect(envFromUnit(plist, "XDG_STATE_HOME")).toBe("/Users/u/state & more <x>");
    expect(serviceEndpointPath(plist, "/Users/u")).toBe(
      "/Users/u/state & more <x>/archductor/archcar.sock",
    );
  });

  it("resolves a deep pinned state dir's socket from the pinned runtime dir", () => {
    const deep = `/tmp/${"very-long-path-component".repeat(8)}`;
    const pinnedRuntime =
      `Environment=XDG_STATE_HOME="${deep}"\n` + 'Environment=XDG_RUNTIME_DIR="/run/user/1000"\n';
    expect(serviceEndpointPath(pinnedRuntime, "/home/u")).toMatch(
      /^\/run\/user\/1000\/archcar-[0-9a-f]{16}\.sock$/,
    );
    // Same socket as a client under that runtime dir computes for itself.
    vi.stubEnv("ARCHDUCTOR_ARCHCAR_ENDPOINT", undefined);
    vi.stubEnv("XDG_STATE_HOME", deep);
    vi.stubEnv("XDG_RUNTIME_DIR", "/run/user/1000");
    expect(serviceEndpointPath(pinnedRuntime, "/home/u")).toBe(endpointPath());
    // No runtime dir recorded: the daemon's socket depends on its temp dir.
    expect(serviceEndpointPath(`Environment=XDG_STATE_HOME="${deep}"\n`, "/home/u")).toBeNull();
  });

  it("never resolves a deep HOME fallback from this process's runtime dir", () => {
    // No unit, or one without XDG_STATE_HOME, falls back to the HOME-derived
    // state dir. Too deep for a direct socket, its hashed socket would depend
    // on whichever XDG_RUNTIME_DIR resolves it, so nothing is claimed.
    const deepHome = `/home/${"very-long-path-component".repeat(8)}`;
    const oldUnit = "[Service]\nExecStart=/usr/bin/archcar\n";
    const resolveUnder = (runtime: string | undefined) => {
      vi.stubEnv("XDG_RUNTIME_DIR", runtime);
      return [serviceEndpointPath(null, deepHome), serviceEndpointPath(oldUnit, deepHome)];
    };
    expect(resolveUnder("/run/user/1000")).toEqual([null, null]);
    expect(resolveUnder(undefined)).toEqual([null, null]);
    // A shallow HOME keeps the direct socket, unchanged.
    expect(serviceEndpointPath(oldUnit, "/home/u")).toBe(
      "/home/u/.local/state/archductor/archcar.sock",
    );
  });

  it("unquotes systemd escapes the way the Rust writer quotes them", () => {
    const unit = 'Environment=XDG_STATE_HOME="/a\\\\b/\\"q\\"/c\\td\\ne"\n';
    expect(envFromUnit(unit, "XDG_STATE_HOME")).toBe('/a\\b/"q"/c\td\ne');
    // Unquoted values pass through; absent keys are null.
    expect(envFromUnit("Environment=XDG_STATE_HOME=/plain\n", "XDG_STATE_HOME")).toBe("/plain");
    expect(envFromUnit("Environment=PATH=/bin\n", "XDG_STATE_HOME")).toBeNull();
  });

  it("waits for the service only when it is installed and owns this endpoint", () => {
    const unit = "/Users/u/Library/LaunchAgents/ai.perceo.archductor.archcar.plist";
    const own = "/Users/u/.local/state/archductor/archcar.sock";
    expect(serviceOwnsEndpoint(own, unit, true, own)).toBe(true);
    // No service installed: keep spawning.
    expect(serviceOwnsEndpoint(own, unit, false, own)).toBe(false);
    // A dev instance on its own state dir.
    expect(serviceOwnsEndpoint("/tmp/dev/archcar.sock", unit, true, own)).toBe(false);
    // No supported service manager.
    expect(serviceOwnsEndpoint(own, null, true, own)).toBe(false);
  });

  it("tells the user to check the service rather than spawning", () => {
    const err = serviceNotReadyError("/u/unit.plist", "/u/archcar.sock", 20_000);
    expect(err.message).toContain("archductor service status");
    expect(err.message).toContain("within 20s");
  });
});

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

describe("ArchcarBridge remote transport", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it("sends the token line before the request and never spawns a sidecar", async () => {
    // Fake daemon: expect "<token>\n" then one envelope line, answer it.
    const seen: string[] = [];
    const server = net.createServer((socket) => {
      let buf = "";
      socket.setEncoding("utf8");
      socket.on("data", (chunk: string) => {
        buf += chunk;
        let idx: number;
        while ((idx = buf.indexOf("\n")) >= 0) {
          const line = buf.slice(0, idx);
          buf = buf.slice(idx + 1);
          seen.push(line);
          if (seen.length === 2) {
            const envelope = JSON.parse(line) as { id: string };
            socket.write(
              JSON.stringify({ id: envelope.id, payload: { type: "ack" } }) + "\n",
            );
          }
        }
      });
    });
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    const port = (server.address() as net.AddressInfo).port;

    vi.stubEnv("ARCHDUCTOR_ARCHCAR_REMOTE", `127.0.0.1:${port}`);
    vi.stubEnv("ARCHDUCTOR_ARCHCAR_TOKEN", "test-token");

    const bridge = new ArchcarBridge();
    const res = await bridge.request<{ type: string }, { type: string }>({ type: "doctor" });

    expect(res).toEqual({ type: "ack" });
    expect(seen[0]).toBe("test-token");
    expect(JSON.parse(seen[1]).payload).toEqual({ type: "doctor" });

    server.close();
  });
});

// Client-filesystem handlers must refuse while a remote daemon owns the
// workspaces: the paths in the UI belong to the daemon's machine, not this one.

describe("remoteHandlerBlock", () => {
  it("allows the handler through when no remote is configured", () => {
    expect(remoteHandlerBlock(null, "Opening the folder")).toBeNull();
  });

  it("blocks with the action, the address, and the way back", () => {
    const block = remoteHandlerBlock(
      { address: "devbox:7420", token: "tok" },
      "Opening the folder",
    );
    expect(block?.ok).toBe(false);
    expect(block?.error).toContain("Opening the folder");
    expect(block?.error).toContain("devbox:7420");
    expect(block?.error).toContain("Settings");
  });

  it("never leaks the token into the message shown to the user", () => {
    const block = remoteHandlerBlock({ address: "devbox:7420", token: "s3cret" }, "Opening");
    expect(block?.error).not.toContain("s3cret");
  });
});

// The saved-client list mirrors crates/core/src/archcar/remote.rs. `clients.json`
// is the list, `remote.json` is the selection, and these two files must agree
// with the Rust side or the CLI and the app will disagree about where requests go.

describe("parseClients", () => {
  it("returns an empty list with no files", () => {
    expect(parseClients(null, null)).toEqual({ clients: [] });
  });

  it("adopts a pre-existing single profile so upgrading keeps the connection", () => {
    const file = parseClients(null, JSON.stringify({ address: "devbox:7420", token: "tok" }));
    expect(file.clients).toEqual([
      { id: "devbox-7420", label: "devbox:7420", address: "devbox:7420", token: "tok" },
    ]);
    expect(file.active_id).toBe("devbox-7420");
  });

  it("ignores the old profile once real clients exist", () => {
    const raw = JSON.stringify({
      active_id: "a",
      clients: [{ id: "a", label: "A", address: "a:1", token: "t" }],
    });
    const file = parseClients(raw, JSON.stringify({ address: "old:1", token: "old" }));
    expect(file.clients).toHaveLength(1);
    expect(file.clients[0].address).toBe("a:1");
  });

  it("drops incomplete clients and forgets an active id with no match", () => {
    const raw = JSON.stringify({
      active_id: "ghost",
      clients: [
        { id: "a", label: "A", address: "", token: "t" },
        { id: "b", label: "B", address: "b:1", token: "  " },
        { id: "c", label: "C", address: "c:1", token: "t" },
      ],
    });
    const file = parseClients(raw, null);
    expect(file.clients.map((c) => c.id)).toEqual(["c"]);
    expect(file.active_id).toBeUndefined();
  });

  it("falls back to the local daemon on a malformed list rather than throwing", () => {
    expect(parseClients("not json", null)).toEqual({ clients: [] });
  });
});

describe("upsertClient", () => {
  it("refreshes a known address instead of duplicating it", () => {
    const file: ClientsFile = { clients: [] };
    const first = upsertClient(file, "Devbox", "devbox:7420", "old");
    const again = upsertClient(file, undefined, "devbox:7420", "new");

    expect(again).toBe(first);
    expect(file.clients).toHaveLength(1);
    expect(file.clients[0].token).toBe("new");
    expect(file.clients[0].label).toBe("Devbox");
  });

  it("slugifies labels and keeps ids unique, matching the Rust slug rules", () => {
    const file: ClientsFile = { clients: [] };
    upsertClient(file, "My Devbox!", "a:1", "t");
    upsertClient(file, "My Devbox!", "b:2", "t");
    upsertClient(file, "  ", "c:3", "t");

    expect(file.clients.map((c) => c.id)).toEqual(["my-devbox", "my-devbox-2", "c-3"]);
    expect(file.clients[2].label).toBe("c:3");
  });
});

describe("clientIdFrom", () => {
  it("matches the Rust slug for the shapes we generate ids from", () => {
    expect(clientIdFrom("Devbox")).toBe("devbox");
    expect(clientIdFrom("devbox:7420")).toBe("devbox-7420");
    expect(clientIdFrom("My Devbox!")).toBe("my-devbox");
    expect(clientIdFrom("!!!")).toBe("client");
  });
});

describe("sshFailureHint", () => {
  // BatchMode=yes means ssh refuses an unknown host instead of prompting, so
  // this is the first thing every new machine hits. Kept in step with
  // `ssh_failure_hint` in crates/core/src/archcar/remote.rs.
  it("explains an unknown host key with the command that fixes it", () => {
    const hint = sshFailureHint("Host key verification failed.", "arch@buildbox", 2222);

    expect(hint).toContain("ssh-keyscan -p 2222 buildbox");
    expect(hint).toContain("ssh -p 2222 arch@buildbox");
    expect(hint).toContain("BatchMode");
  });

  it("leaves the port out of the suggested commands when there is none", () => {
    const hint = sshFailureHint("Host key verification failed.", "buildbox", null);

    expect(hint).toContain("ssh-keyscan buildbox");
    expect(hint).not.toContain("-p ");
  });

  it("suggests an explicit path when archductor is missing on the far side", () => {
    const hint = sshFailureHint("bash: archductor: command not found", "arch@buildbox", null);

    expect(hint).toContain("ssh://arch@buildbox/");
  });

  it("invents no advice for an unrecognized failure", () => {
    expect(sshFailureHint("Connection reset by peer", "buildbox", null)).toBeNull();
  });
});

describe("local daemon spawn", () => {
  // The daemon is never up when the app launches, so every start runs
  // `spawn(archcarBinary())`. On a machine where archcar is neither bundled in
  // `resources/bin` nor on PATH that spawn emits `'error'` with ENOENT — and
  // with no listener attached Node turns an EventEmitter 'error' into an
  // uncaught exception, which in the Electron main process means the native
  // "A JavaScript error occurred in the main process" dialog and an immediate
  // exit. The app died on launch instead of opening its window and saying what
  // was missing.
  //
  // In vitest the same unhandled 'error' surfaces as an unhandled error that
  // fails the file, so this test covers the crash as well as the message.
  it("reports a missing archcar binary instead of raising an unhandled error", async () => {
    const saved = {
      bin: process.env.ARCHDUCTOR_ARCHCAR_BIN,
      remote: process.env.ARCHDUCTOR_ARCHCAR_REMOTE,
      token: process.env.ARCHDUCTOR_ARCHCAR_TOKEN,
      state: process.env.XDG_STATE_HOME,
    };
    // A remote profile on the developer's machine would take a different code
    // path entirely, so point the profile lookup at an empty directory.
    process.env.XDG_STATE_HOME = fs.mkdtempSync(path.join(os.tmpdir(), "archcar-spawn-"));
    delete process.env.ARCHDUCTOR_ARCHCAR_REMOTE;
    delete process.env.ARCHDUCTOR_ARCHCAR_TOKEN;
    process.env.ARCHDUCTOR_ARCHCAR_BIN = path.join(
      process.env.XDG_STATE_HOME,
      "archcar-does-not-exist",
    );

    try {
      const bridge = new ArchcarBridge(
        path.join(process.env.XDG_STATE_HOME, "archcar.sock"),
      );
      const failure = await bridge
        .request({ type: "list_workspaces" })
        .then(() => null, (err: Error) => err);

      expect(failure).toBeInstanceOf(Error);
      // Naming the binary is the point: "archcar did not come up at <socket>"
      // describes a symptom the user cannot act on.
      expect(failure!.message).toContain("archcar-does-not-exist");
      expect(failure!.message).toMatch(/not found/i);
    } finally {
      for (const [key, value] of [
        ["ARCHDUCTOR_ARCHCAR_BIN", saved.bin],
        ["ARCHDUCTOR_ARCHCAR_REMOTE", saved.remote],
        ["ARCHDUCTOR_ARCHCAR_TOKEN", saved.token],
        ["XDG_STATE_HOME", saved.state],
      ] as const) {
        if (value === undefined) delete process.env[key];
        else process.env[key] = value;
      }
    }
  });
});

describe("spawned daemon tracking", () => {
  // The pid outlives the process it names. If the daemon exits on its own and
  // the OS hands that number to something else, a later "Restart daemon" would
  // SIGTERM an unrelated process.
  it("forgets a spawned daemon once it has exited", async () => {
    const { killSpawnedDaemon, trackSpawnedDaemon } = await import("./archcar.js");
    const exited = new EventEmitter() as EventEmitter & { pid?: number };
    exited.pid = 999999;

    trackSpawnedDaemon(exited as never);
    exited.emit("exit", 0, null);

    expect(killSpawnedDaemon()).toBe(false);
  });
});


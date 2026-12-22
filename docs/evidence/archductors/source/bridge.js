(() => {
  window.__rpcErrors = [];
  const request = async (p) => {
    if (p.type === "get_setup_readiness") return { type: "setup_readiness", report: { rows: [], feedback: "", complete: true } };
    const r = await fetch("/rpc", { method: "POST", body: JSON.stringify(p) });
    const out = await r.json();
    if (out && out.type === "error") window.__rpcErrors.push(p.type + ": " + out.message);
    return out;
  };
  const noop = () => () => {};
  window.archductor = {
    request, requestLocal: request, requestClient: async (_c, p) => request(p),
    ensureEvents: async () => ({ ok: true }), onEvent: noop, onEventsReconnected: noop, onWindowFocus: noop,
    window: { minimize() {}, toggleMaximize() {}, close() {} },
    selectFolder: async () => null, listGithubRepos: async () => ({ ok: true, repos: [] }), listGithubWork: async () => ({ ok: true, items: [] }),
    pathExists: async () => ({ exists: true }), clientsList: async () => ({ ok: true, clients: [], activeId: null }),
    clientsAdd: async () => ({ ok: true, clients: [] }), clientsDiscoverTailscale: async () => ({ ok: true, peers: [] }),
    clientsActivate: async () => ({ ok: true, clients: [] }), clientsRemove: async () => ({ ok: true, clients: [] }), clientsRename: async () => ({ ok: true, clients: [] }),
    listWorkspaceFiles: async () => ({ ok: true, files: [] }), repoAvatar: async () => ({ ok: false, error: "smoke" }),
    openExternal: async () => ({ ok: true }), fileAccessOpenSettings: async () => ({ ok: true }), fileAccessRevealDaemon: async () => ({ ok: true }), fileAccessRestartDaemon: async () => ({ ok: true }),
    openWorkspaceApp: async () => ({ ok: true }), notify: async () => ({ ok: true }), doNotDisturb: async () => false,
    checkForUpdates: async () => ({ ok: true, currentVersion: "smoke", updateAvailable: false }), updateState: async () => null,
    installUpdate: async () => ({ ok: true }), onUpdateReady: noop, pairingQr: async () => ({ ok: false, error: "smoke" }),
    remoteGet: async () => ({ ok: true, address: null, source: null }), remoteSet: async () => ({ ok: false, error: "smoke" }), remoteClear: async () => ({ ok: true }),
  };
})();

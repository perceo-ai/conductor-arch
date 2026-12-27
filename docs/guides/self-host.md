# Self-host the daemon behind HTTPS

One box on the internet, one DNS name, automatic certificates, and the
daemon plus its MCP server on a single address you can reach from anywhere —
no tailnet, no VPN. The credential is a [named access
token](remote-daemon.md#named-tokens) you mint per client and can revoke
alone.

What you need: a Linux host with Docker, a DNS name pointing at it, and
ports 80/443 reachable (Caddy uses them to obtain and renew the
certificate).

## Bring it up

```sh
git clone https://github.com/perceo-ai/conductor-arch
cd conductor-arch/packaging/docker
ARCHDUCTOR_DOMAIN=archductor.example.com docker compose up -d --build
```

The compose file builds the daemon image from the repository and starts two
containers: `archcar` (the daemon, HTTP on an internal network only) and
`caddy` (TLS termination, automatic certificates for `ARCHDUCTOR_DOMAIN`).
The daemon never has a public port of its own.

Check it:

```sh
curl https://archductor.example.com/healthz
```

## Mint credentials

```sh
docker compose exec archcar archductor token create --name phone --level read
docker compose exec archcar archductor token create --name me --level full
docker compose exec archcar archductor token list
docker compose exec archcar archductor token revoke phone
```

New tokens are read-only unless you say otherwise; only `full` can run code
or feed an agent. The daemon enforces the level on every request.

## Point clients at it

- **Anything HTTP** (scripts, your own tools):
  `curl https://<domain>/rpc -H "Authorization: Bearer $TOKEN" --data
  '{"type":"list_workspaces"}'`. `{"type":"subscribe"}` streams events.
- **MCP clients** (e.g. a claude.ai custom connector): the server URL is
  `https://<domain>/mcp` with the token as the bearer. A `read` token can
  list and inspect; prompting an agent needs `full`.
- **MCP clients that use OAuth**: give them the same `https://<domain>/mcp`
  URL and pick OAuth; the daemon runs the flow itself. The browser lands on
  an authorize page that names where the code will be sent, where you
  paste one of your tokens and choose the level to grant (default `read`,
  never above the pasted token's own), and the client gets a new revocable
  token at that level (`archductor token list` shows it as
  `oauth:<client>:…`). The grant dies with the token that approved it —
  rotating the shared token included — and `archductor token clients` /
  `archductor token remove-client <id>` manage the registered clients.

## Give it work

Repositories and worktrees live inside the container's volumes. Add a
repository from inside:

```sh
docker compose exec archcar git clone https://github.com/you/app /home/archductor/app
docker compose exec archcar archductor repo add /home/archductor/app
```

Agents (`claude`, `codex`, …) and their logins are not in the base image —
the daemon can manage workspaces without them, but sessions need them.
Extend the image with the CLIs you use and log them in once inside the
volume-backed home, or drive the daemon as a pure control plane from
clients that run agents elsewhere.

## Operate it

- **Backup**: the three named volumes (`archductor-home`, `archductor-data`,
  `archductor-state`) are everything.
- **Update**: `git pull && docker compose up -d --build`.
- **Raw TCP transport** (for the CLI/desktop/phone clients): uncomment the
  `ARCHDUCTOR_ARCHCAR_LISTEN` lines in `compose.yaml` — and treat that port
  as cleartext: keep it on a network you trust, exactly as
  [the remote-daemon guide](remote-daemon.md) says.
- The daemon's own HTTP listener stays loopback/internal; only Caddy faces
  the internet.

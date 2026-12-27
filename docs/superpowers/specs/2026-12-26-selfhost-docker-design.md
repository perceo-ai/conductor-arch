# Self-hosted daemon: Docker with automatic certificates

Date: 2026-12-26. Step 3 of the remote-access track
(`2026-12-26-remote-access-tokens-design.md`).

## Intent

A deployment the owner can run on any Docker host: the daemon and MCP on one
public HTTPS address, certificates obtained and renewed automatically,
credentials minted inside the box.

## Goals

- One `docker compose up` with a domain name: `archcar` (built from the
  repository, HTTP face on the internal network only) behind `caddy`
  (ports 80/443, ACME, renewal).
- All daemon state in named volumes (home, data, state) so backup is the
  volume list.
- CI builds the image and smokes the live container (healthz, bearer auth,
  level refusal, MCP round trip) on runners — this Mac neither builds the
  image nor exposes anything.

## Non-goals

- Agent CLIs in the base image (image stays small; the guide says to extend
  it or use the daemon as a control plane).
- Publishing the image to a registry; `--build` from the clone is the v1.
- TLS in the daemon itself (Caddy terminates; decided in step 2).

## Approaches considered

1. **Compose with Caddy (chosen).** Caddy's automatic HTTPS is the whole
   certificate story in ~5 lines; `flush_interval -1` keeps the NDJSON
   event stream unbuffered. Trade-off: one more container.
2. **Daemon-native TLS (rustls + ACME).** No proxy, but a certificate stack
   inside a daemon that otherwise has zero TLS code; rejected in step 2.
3. **Traefik / nginx + certbot.** More moving parts (or manual renewal) for
   the same result.

## Decided defaults (changeable)

- Runtime image: `debian:trixie-slim` + git, gh, curl, ca-certificates;
  non-root `archductor` user.
- Builder: `rust:1-trixie`; `rust-toolchain.toml` still pins the toolchain.
- The daemon publishes no host port; only Caddy does. The raw TCP transport
  is present but commented out in the compose file.
- `.dockerignore` at the repository root keeps the context to what cargo
  reads.

## Left to the builder

`packaging/docker/` (Dockerfile, compose.yaml, Caddyfile),
`docs/guides/self-host.md`, and `.github/workflows/docker-image.yml` (the
build-and-smoke lane, path-filtered to those files).

# One HTTP address for the daemon and MCP

Date: 2026-12-26. Step 2 of the remote-access track
(`2026-12-26-remote-access-tokens-design.md`); same manager-confirmed plan.

## Intent

One address a web MCP client (or anything speaking HTTP) can reach, serving
the daemon protocol and MCP, authenticated by the step-1 named tokens as
bearers, with the same server-side access levels.

## Goals

- `POST /rpc`: a bare `ArchcarRequest` in, the bare `ArchcarResponse` out;
  `subscribe` answers a close-delimited NDJSON event stream.
- `POST /mcp`: MCP streamable-HTTP style — one JSON-RPC message per POST,
  202 for notifications. Enough for MCP clients that POST (claude.ai custom
  connectors); `GET /mcp` SSE is not implemented.
- `GET /healthz`, unauthenticated, giving nothing away.
- `Authorization: Bearer <token>` checked against the same legacy + named
  tokens, re-read per request; levels enforced server-side before dispatch.
- MCP tool calls enforce the bearer's level **in the MCP layer**, on the
  request each call builds, because the in-daemon bridge dials the daemon's
  own local socket (which is `full`).

## Non-goals

- TLS in the daemon. The HTTPS part of "one HTTPS address" is the
  certificate-managing proxy of the self-hosting step (step 3); the daemon
  warns when the HTTP listener leaves loopback.
- CLI/desktop/phone clients speaking HTTP (they have the TCP/SSH
  transports); comes with a later step if wanted.
- HTTP keep-alive, pipelining, chunked request bodies, JSON-RPC batches:
  one request per connection, `Connection: close`, refused with clear
  statuses instead of misread.

## Approaches considered

1. **Hand-rolled HTTP/1.1 on std (chosen).** The daemon is synchronous,
   thread-per-connection, zero async deps; two POST routes and a health
   check do not justify axum+tokio. Hard caps on head and body size;
   chunked refused. Trade-off: a proxy in front is expected for anything
   beyond loopback (which step 3 provides anyway).
2. **axum/hyper.** Real HTTP, but drags an async runtime into a sync
   codebase for two routes.
3. **Separate MCP gateway process.** Keeps the daemon untouched but adds a
   second service to install, update, and secure.

## Decided defaults (changeable)

- Listener is `ARCHDUCTOR_ARCHCAR_HTTP` env only (bare port = loopback);
  no state file, no `service install` flag yet — step 3 sets the env on
  the container service.
- One request per connection, `Connection: close`.
- `/healthz` unauthenticated.
- Stdio MCP servers keep `full` access (their caller holds the local
  socket); only the HTTP face assigns a token's level.

## Left to the builder

Request/response shapes live in `core/src/archcar/http.rs` (wire) and the
`handle_http_*` functions in `server.rs` (routing, auth, dispatch).

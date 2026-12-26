# Remote access without the tailnet: named scoped tokens, HTTPS, self-hosting

Date: 2026-12-26. Owner request, step order set by the manager agent.

## Intent

Let clients reach an archcar daemon and its MCP tools from outside a
trusted network, with a credential the owner can hand to someone and take
back from that someone alone. Then make the daemon self-hostable behind one
HTTPS address, and add OAuth on top for clients that require it.

## Goals

- Named access tokens: each with its own name, access level, optional
  expiry, and individual revocation.
- Server-side enforcement of access levels; lower levels are refused, with
  tests proving it.
- One HTTPS address serving both the daemon protocol and MCP (step 2).
- A self-hostable Docker deployment with automatic certificates (step 3).
- OAuth on top of the same tokens (step 4).

## Non-goals

- Replacing the SSH transport or the legacy shared token; both keep working
  unchanged. The owner's already-paired iPhone must keep working.
- Per-repository scoping (noted as possible future work).
- TLS inside the daemon itself for the raw TCP transport (step 2 puts TLS at
  an HTTP gateway instead).

## Anti-goals

- A "read-only" credential that can still make an agent run code. Anything
  that sends text into an agent session, starts one, or approves a tool call
  is code execution and needs the `full` level.

## Approaches considered

1. **Named scoped tokens first, OAuth as a layer on top (chosen).** Smallest
   reviewable steps; tokens work for CLI, phone, and MCP alike; OAuth later
   mints/validates the same tokens. Trade-off: two credential kinds exist
   during the transition (legacy shared + named).
2. **OAuth-only from the start.** One identity story, but needs an issuer,
   browser flows on every client, and breaks the paired phone. Too big for
   one step and worse for headless clients.
3. **Keep the single token, add only TLS.** Least work, but revocation stays
   all-or-nothing and nothing can be handed to another person safely.

The manager agent confirmed approach 1 with read-only as the default level
for new tokens.

## Access levels

Three levels, ordered `read < manage < full`. A connection's level comes
from the credential that authenticated it; the local socket and the SSH
transport are `full` (filesystem/sshd already gate them). Every
`ArchcarRequest` variant is classified by an exhaustive match, so adding an
RPC without choosing its level fails to compile.

- **read**: pure reads, plus `Subscribe` (the event stream). Exception:
  `GetRemoteAccess` is `full` — its reply contains the legacy token.
- **manage**: coordination that cannot execute code or feed an agent's
  input: workspace and chat lifecycle (create/rename/archive/restore/
  delete), todos, tasks, summaries (save/delete), review comments, context
  attachments, checkpoints (create/compare/delete), layout presets, stopping
  things (kill/interrupt/stop script/run/spotlight, cancel background task,
  remove queued input), notification device registration.
- **full**: everything else. Notably: starting sessions and sending or
  queueing input, approving provider interactions, plan/approval mode that
  loosens approvals, run/setup/check/spotlight starts, background task
  starts, `WriteWorkspaceFile`, checkpoint restore, git/GitHub mutations
  (commit runs hooks; push/PR/merge touch remotes), repository add/clone/
  remove, import from remote, settings writes, prompt-pack selection, skill
  install/sync, MCP registration writes, service/update administration,
  token administration, `DraftSummary`/`RefreshSummary` (they run an agent).

The drawn line, documented so it can be argued with: writing stored
metadata that an agent may later read (a summary, a task) is `manage`;
putting text into an agent's input path or authorizing its tools is `full`.

## Token store

- `$XDG_STATE_HOME/archductor/archcar.tokens.json`, owner-only (0600), next
  to the legacy `archcar.token`.
- Entry: `id` (uuid), `name`, `token` (plaintext, same as the legacy file —
  the file is owner-only and whoever reads it owns the machine anyway),
  `level`, `created_ms`, `expires_ms` (optional).
- Revoke = delete the entry. Takes effect at the next handshake; an
  already-authenticated connection keeps its stream (documented; same as
  legacy rotation today).
- Expiry is checked at the handshake.
- The TCP handshake is unchanged on the wire: first line is the token; the
  daemon matches it against the legacy token (level `full`) and then the
  named tokens. Old clients notice nothing.

## RPCs and CLI

New requests (level `full`): `ListAccessTokens`, `CreateAccessToken { name,
level, expires_in_days? }`, `RevokeAccessToken { name_or_id }`. Create
returns the token once; list never shows token bodies (only a suffix hint).

CLI: `archductor token create --name <n> [--level read|manage|full]
[--expires-days <d>]`, `archductor token list`, `archductor token revoke
<name>`. `archductor service token` (legacy) is unchanged.

A refused request answers with the normal error envelope naming the needed
level, before dispatch.

## Decided defaults (changeable)

- New tokens default to `read` and no expiry.
- Tokens stored plaintext in an owner-only file, like the legacy token.
- Local socket and SSH stay `full`.
- `GetSettings` stays `read`.
- Revoking a named token does not clear notification-device registrations
  (legacy rotation still does).

## Left to the builder

Exact per-variant table lives in `required_access` in `protocol.rs` with the
rationale comments; desktop (Rune) token-management UI ships in a follow-up
step and is reported incomplete until then.

## Later steps (own designs when reached)

2. HTTPS gateway: one address terminating TLS, carrying the daemon protocol
   and MCP over HTTP, authenticated by these same tokens as bearers.
3. Docker self-hosting with automatic certificates.
4. OAuth issuing/validating these tokens.

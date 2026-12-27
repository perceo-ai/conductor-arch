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
transport are `full` (filesystem/sshd already gate them).

Revised after an independent review found a read token could obtain the
full-access token (via settings/file/log reads) and a manage token could
cause code to run (via lifecycle requests that run setup/archive scripts
and hooks). The classification is now **default-deny name lists**: every
request tag is on an explicit `read` or `manage` list or it is `full`, a
source-scan test fails when a new `ArchcarRequest` variant is added without
classifying and documenting it, and the owner-facing per-request table
lives in [docs/access-levels.md](../../access-levels.md).

After the third review the approach inverted — reviewing a wide surface
request-by-request kept finding leaks:

- **read**: a short allowlist with a reason per entry — daemon version
  and health, repository and workspace listings, session and check
  status, and the event stream filtered to status events. Below `full`,
  replies and events are *rebuilt* (`guest.rs`) from purpose-made shapes
  holding only ids, names, status, counts and timestamps; a field not
  copied there cannot leak. Events not on the guest list are not sent.
- **manage**: read plus `add_todo` and `add_review_comment` — notes for
  the owner, not fed to agents automatically and with no MCP tool; the
  replies echo ids and timestamps, not the text.
- **full**: everything else, and anything unclassified — including
  everything that used to be `manage` (stopping, spend knobs, lifecycle,
  metadata). `docs/access-levels.md` lists what the owner might widen.

A canary test plants a secret in every text field of a seeded store and
asserts no reply or event below `full` carries it, with the request list
taken from the code so new allowlist entries are forced through it.

Two more guards: responses and events to sub-`full` connections pass
through secret redaction (`redact_json_value`) — a second layer, not the
protection itself: what a level should not see is withheld by
classification — and an open subscription re-checks its credential between
events, so revoking a token also ends its live streams. The token store is
written under a lock, atomically, born 0600. `subscribe` no longer drains
the queued-input backlog below `full` (that starts agents), and
`get_session_status` below `full` only peeks at registered sessions (a
restore can terminate orphaned processes).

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

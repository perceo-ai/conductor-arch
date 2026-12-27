# OAuth on top of the named tokens

Date: 2026-12-26. Step 4 (last) of the remote-access track
(`2026-12-26-remote-access-tokens-design.md`).

## Intent

Some MCP clients (claude.ai custom connectors among them) authenticate with
OAuth, not a pasted bearer. Give the HTTP face a minimal OAuth 2.1
authorization server whose only job is to mint the step-1 named tokens
through a browser approval, so OAuth adds a flow, not a second credential
system.

## Goals

- MCP-spec discovery: `/.well-known/oauth-protected-resource` and
  `/.well-known/oauth-authorization-server` (both also with path suffixes),
  and a `WWW-Authenticate` header on `/mcp` 401s.
- Dynamic client registration (`POST /oauth/register`, RFC 7591, public
  clients, auth method `none`).
- Authorization-code grant with PKCE S256 only. The authorize page is the
  human step: the owner pastes an **existing** access token (named or
  legacy) and chooses the level to grant. After the security review the
  consent page shows the level explicitly: the grant is the chosen level,
  default `read`, capped at the pasted credential's own, and refresh never
  raises it.
- The issued access token **is** a named token (`oauth:<client>:<suffix>`),
  so `archductor token list` shows it, `token revoke` kills it, levels are
  enforced by the machinery steps 1–2 already test, and expiry is the
  normal expiry.
- Refresh grant that rotates both halves (OAuth 2.1 public clients): each
  refresh revokes the replaced access token and invalidates the used
  refresh secret, and requires the grant's `client_id`. After the second
  security review, a grant is also tied to the credential that approved
  it — `approved_by_id` — so revoking or expiring the pasted token severs
  the grant, revokes what it minted, and caps every minted token's expiry
  at the parent's (to the millisecond, so a one-day token can still
  approve). After the third review: a grant the shared token approved is
  tied to that exact value (its SHA-256), so rotation ends it; an
  OAuth-minted token is refused as an approver; revoke and refresh share
  one lock and a refresh whose access token is gone is refused; at the
  64-client registration cap the oldest grantless registration is evicted,
  and `list_oauth_clients`/`remove_oauth_client` manage the registry.
  Codes are burned by failed exchanges too, and the stores are written
  under a lock, atomically.

## Non-goals

- Confidential clients, client secrets, scopes beyond the granted level,
  consent screens with account systems, ID tokens/OIDC.
- OAuth for the raw TCP transport (HTTP only).

## Approaches considered

1. **Tiny built-in authorization server minting named tokens (chosen).**
   One state file, no new protocol surface beyond five routes; revocation
   and levels stay in one place. Trade-off: we own ~400 lines of OAuth.
2. **External IdP (Auth0 etc.).** Offloads the protocol but binds a
   self-hosted box to a third party and still needs a mapping onto local
   levels.
3. **Bearer-only, no OAuth.** Rejected: the clients that motivated this
   require the flow.

## Decided defaults (changeable)

- Access tokens from OAuth expire in 30 days; refresh grants live until
  revoked (revoking the access token also severs its refresh grant).
- Approval = pasting an existing token; there is no password or account.
- Issuer/origin from `ARCHDUCTOR_ARCHCAR_PUBLIC_URL` when set, else the
  request's `Host` (+ `X-Forwarded-Proto`), which is right behind Caddy.
- PKCE S256 required (`plain` refused); `sha2` is the one new dependency.
- Auth codes: single-use, 10 minutes.

## Left to the builder

`core/src/archcar/oauth.rs` (store, metadata, DCR, approval, exchange,
refresh, PKCE, form/query parsing) and the routes in `server.rs`.

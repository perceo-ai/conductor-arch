//! A minimal OAuth 2.1 authorization server whose only product is the named
//! access tokens of `remote.rs`.
//!
//! The flow exists for MCP clients that cannot take a pasted bearer: they
//! discover this server through the well-known documents, register
//! dynamically, and run an authorization-code + PKCE flow. The human step is
//! the authorize page, where the owner pastes an *existing* credential (a
//! named token or the legacy one); the grant inherits exactly that
//! credential's access level. The access token the client ends up with is
//! itself a named token (`oauth:<client>:<suffix>`), so listing, revocation,
//! expiry and level enforcement are the ones the rest of the daemon already
//! has — OAuth here adds a flow, not a second credential system.
//!
//! Deliberately not implemented: confidential clients, scopes beyond the
//! inherited level, `plain` PKCE, OIDC.

use std::path::PathBuf;

use anyhow::{Context, Result};
use base64::Engine as _;
use sha2::Digest as _;
use uuid::Uuid;

use super::access::AccessLevel;
use super::remote::{self, NamedToken};
use crate::paths::AppPaths;

/// Public origin override for the discovery documents, e.g.
/// `https://archductor.example.com`. Without it the request's own
/// `Host`/`X-Forwarded-Proto` decide, which is right behind a proxy.
pub const PUBLIC_URL_ENV: &str = "ARCHDUCTOR_ARCHCAR_PUBLIC_URL";

/// How long an authorization code may sit unredeemed.
const CODE_TTL_MS: u64 = 10 * 60 * 1000;

/// The expiry of access tokens this server mints (capped further by the
/// approving credential's own expiry).
pub const ACCESS_TOKEN_DAYS: u32 = 30;

/// Registration is unauthenticated; these bounds keep the store finite.
const MAX_REGISTERED_CLIENTS: usize = 64;
const MAX_REDIRECT_URIS: usize = 8;
const MAX_REDIRECT_URI_BYTES: usize = 512;

pub fn store_path(paths: &AppPaths) -> PathBuf {
    paths.state_dir.join("archcar.oauth.json")
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OauthClient {
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub created_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuthCode {
    pub code: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub level: AccessLevel,
    /// The credential the owner pasted, by name — only for the audit trail.
    pub approved_by: String,
    /// The pasted named token's id; `None` means the legacy shared token.
    /// The grant lives and dies with this credential.
    #[serde(default)]
    pub approved_by_id: Option<String>,
    /// When the approving credential itself expires; minted tokens and the
    /// grant never outlive it.
    #[serde(default)]
    pub parent_expires_ms: Option<u64>,
    pub created_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RefreshGrant {
    pub secret: String,
    pub client_id: String,
    pub level: AccessLevel,
    /// The named token currently answering for this grant; rotated (revoked
    /// and re-minted) on every refresh.
    pub access_token_id: String,
    /// The id of the credential that approved the grant (`None` = legacy
    /// shared token). Revoking or expiring that credential severs the grant.
    #[serde(default)]
    pub approved_by_id: Option<String>,
    /// The approving credential's own expiry; the grant refuses to refresh
    /// past it.
    #[serde(default)]
    pub parent_expires_ms: Option<u64>,
    pub created_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OauthStore {
    #[serde(default)]
    pub clients: Vec<OauthClient>,
    #[serde(default)]
    pub codes: Vec<AuthCode>,
    #[serde(default)]
    pub refresh_grants: Vec<RefreshGrant>,
}

pub fn load_store(paths: &AppPaths) -> Result<OauthStore> {
    let path = store_path(paths);
    let contents = match std::fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(OauthStore::default()),
        Err(err) => {
            return Err(err).with_context(|| format!("read oauth store {}", path.display()))
        }
    };
    serde_json::from_str(&contents).with_context(|| format!("parse oauth store {}", path.display()))
}

pub fn save_store(paths: &AppPaths, store: &OauthStore) -> Result<()> {
    std::fs::create_dir_all(&paths.state_dir)
        .with_context(|| format!("create archcar state dir {}", paths.state_dir.display()))?;
    let path = store_path(paths);
    remote::write_owner_only_atomic(
        &path,
        &format!("{}\n", serde_json::to_string_pretty(store)?),
    )
    .with_context(|| format!("write oauth store {}", path.display()))
}

/// Serializes every read-modify-write of the OAuth store in this process:
/// two simultaneous exchanges of the same code must not both succeed, and a
/// refresh racing a revoke must not write the revoked grant back.
static OAUTH_STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_oauth_store() -> std::sync::MutexGuard<'static, ()> {
    OAUTH_STORE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether the credential that approved a grant still exists and has not
/// expired. A grant must not outlive its parent.
fn parent_still_valid(paths: &AppPaths, approved_by_id: Option<&str>) -> bool {
    match approved_by_id {
        Some(id) => remote::load_named_tokens(paths)
            .unwrap_or_default()
            .iter()
            .any(|token| token.id == id && !token.expired(now_ms())),
        None => remote::read_token(&remote::token_path(paths))
            .ok()
            .flatten()
            .map(|token| !token.is_empty())
            .unwrap_or(false),
    }
}

/// Days a minted access token may live: the standard 30, but never past the
/// approving credential's own expiry. `None` when the parent is already
/// expired.
fn capped_token_days(parent_expires_ms: Option<u64>) -> Option<u32> {
    let Some(parent_expires_ms) = parent_expires_ms else {
        return Some(ACCESS_TOKEN_DAYS);
    };
    let now = now_ms();
    if parent_expires_ms <= now {
        return None;
    }
    let day_ms = 24 * 60 * 60 * 1000;
    // Floor: a minted token must never outlive the credential that approved
    // it, so a parent within a day of expiry can no longer mint.
    let days_left = (parent_expires_ms - now) / day_ms;
    if days_left == 0 {
        return None;
    }
    Some(u32::try_from(days_left.min(u64::from(ACCESS_TOKEN_DAYS))).unwrap_or(ACCESS_TOKEN_DAYS))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

// --- Discovery -------------------------------------------------------------

/// RFC 8414 authorization-server metadata.
pub fn authorization_server_metadata(origin: &str) -> serde_json::Value {
    serde_json::json!({
        "issuer": origin,
        "authorization_endpoint": format!("{origin}/oauth/authorize"),
        "token_endpoint": format!("{origin}/oauth/token"),
        "registration_endpoint": format!("{origin}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": ["read", "manage", "full"],
    })
}

/// RFC 9728 protected-resource metadata: the resource and its authorization
/// server are the same origin.
pub fn protected_resource_metadata(origin: &str) -> serde_json::Value {
    serde_json::json!({
        "resource": origin,
        "authorization_servers": [origin],
        "bearer_methods_supported": ["header"],
    })
}

// --- Dynamic client registration (RFC 7591) --------------------------------

pub fn register_client(paths: &AppPaths, body: &[u8]) -> Result<serde_json::Value> {
    let request: serde_json::Value =
        serde_json::from_slice(body).context("unparseable registration request")?;
    let redirect_uris: Vec<String> = request
        .get("redirect_uris")
        .and_then(|value| value.as_array())
        .map(|uris| {
            uris.iter()
                .filter_map(|uri| uri.as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    anyhow::ensure!(
        !redirect_uris.is_empty(),
        "registration needs at least one redirect_uri"
    );
    anyhow::ensure!(
        redirect_uris.iter().all(|uri| is_acceptable_redirect(uri)),
        "redirect_uris must be https:// or http://localhost or http://127.0.0.1"
    );
    anyhow::ensure!(
        redirect_uris.len() <= MAX_REDIRECT_URIS,
        "at most {MAX_REDIRECT_URIS} redirect_uris"
    );
    anyhow::ensure!(
        redirect_uris
            .iter()
            .all(|uri| uri.len() <= MAX_REDIRECT_URI_BYTES),
        "a redirect_uri may be at most {MAX_REDIRECT_URI_BYTES} bytes"
    );
    let client = OauthClient {
        client_id: Uuid::new_v4().simple().to_string(),
        client_name: request
            .get("client_name")
            .and_then(|value| value.as_str())
            .unwrap_or("client")
            .chars()
            .take(64)
            .collect(),
        redirect_uris,
        created_ms: now_ms(),
    };
    let _guard = lock_oauth_store();
    let mut store = load_store(paths)?;
    // Registration is unauthenticated, so it is bounded: no login means no
    // right to grow the store without limit.
    anyhow::ensure!(
        store.clients.len() < MAX_REGISTERED_CLIENTS,
        "this daemon already has {MAX_REGISTERED_CLIENTS} registered clients; revoke some first"
    );
    store.clients.push(client.clone());
    save_store(paths, &store)?;
    Ok(serde_json::json!({
        "client_id": client.client_id,
        "client_name": client.client_name,
        "redirect_uris": client.redirect_uris,
        "token_endpoint_auth_method": "none",
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
    }))
}

/// A loopback redirect is how native clients listen; anything else must be
/// https. Plain-http redirects to the network would hand codes to the wire.
/// The host is parsed and compared exactly: `http://localhost.example.com`
/// is the network, not loopback.
fn is_acceptable_redirect(uri: &str) -> bool {
    if uri.starts_with("https://") {
        return true;
    }
    let Some(rest) = uri.strip_prefix("http://") else {
        return false;
    };
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    if authority.contains('@') {
        return false;
    }
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        match bracketed.split_once(']') {
            Some((host, port)) if port.is_empty() || port.starts_with(':') => host,
            _ => return false,
        }
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    )
}

// --- The authorize page -----------------------------------------------------

/// What `GET /oauth/authorize` must carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizeParams {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: Option<String>,
    pub code_challenge: String,
}

/// Validate the query of an authorize request against the registry. Errors
/// here render as a page, never as a redirect: an unvalidated redirect URI
/// must not learn anything.
pub fn validate_authorize(paths: &AppPaths, query: &str) -> Result<AuthorizeParams> {
    let params = parse_urlencoded(query);
    let get = |key: &str| params.get(key).map(String::as_str).unwrap_or("");
    anyhow::ensure!(
        get("response_type") == "code",
        "response_type must be `code`"
    );
    anyhow::ensure!(
        get("code_challenge_method") == "S256",
        "code_challenge_method must be `S256`"
    );
    anyhow::ensure!(!get("code_challenge").is_empty(), "missing code_challenge");
    let store = load_store(paths)?;
    let client = store
        .clients
        .iter()
        .find(|client| client.client_id == get("client_id"))
        .context("unknown client_id; register first")?;
    let redirect_uri = get("redirect_uri");
    anyhow::ensure!(
        client
            .redirect_uris
            .iter()
            .any(|registered| registered == redirect_uri),
        "redirect_uri is not one this client registered"
    );
    Ok(AuthorizeParams {
        client_id: client.client_id.clone(),
        redirect_uri: redirect_uri.to_owned(),
        state: params.get("state").cloned(),
        code_challenge: get("code_challenge").to_owned(),
    })
}

/// The approval page: the owner pastes an existing credential. The hidden
/// fields round-trip the validated request.
/// The host a redirect URI sends the code to, for the consent page: the
/// owner should see where the authorization will land, not just the
/// client's self-chosen name.
fn redirect_host(redirect_uri: &str) -> &str {
    let rest = redirect_uri
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(redirect_uri);
    &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())]
}

pub fn authorize_page(params: &AuthorizeParams, client_name: &str, error: Option<&str>) -> String {
    let error = error
        .map(|error| format!("<p class=\"error\">{}</p>", escape_html(error)))
        .unwrap_or_default();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Authorize \
         {client}</title><style>body{{font-family:system-ui;max-width:28rem;margin:4rem \
         auto;padding:0 1rem}}input[type=password]{{width:100%;padding:.5rem}}button{{margin-top:1rem;padding:.5rem \
         1.5rem}}.error{{color:#b00}}</style></head><body><h1>Authorize {client}</h1><p>This \
         client asks to use your Archductor daemon. If you authorize it, the code will be \
         sent to <strong>{redirect_host}</strong>. Paste one of your access tokens \
         (<code>archductor token list</code> names them) and choose the level to grant; the \
         client gets a new revocable token at <strong>the chosen level, never above the pasted \
         token's own</strong>.</p>{error}<form method=\"post\" \
         action=\"/oauth/authorize\"><input type=\"hidden\" name=\"client_id\" \
         value=\"{client_id}\"><input type=\"hidden\" name=\"redirect_uri\" \
         value=\"{redirect_uri}\"><input type=\"hidden\" name=\"state\" value=\"{state}\"><input \
         type=\"hidden\" name=\"code_challenge\" value=\"{challenge}\"><input \
         type=\"password\" name=\"token\" placeholder=\"paste an access token\" autofocus \
         required><label for=\"level\" style=\"display:block;margin-top:1rem\">Access level to \
         grant</label><select name=\"level\" id=\"level\"><option value=\"read\" \
         selected>read &#8212; observe only</option><option value=\"manage\">manage &#8212; \
         also stop and coordinate</option><option value=\"full\">full &#8212; run code and \
         feed agents</option></select><button \
         type=\"submit\">Authorize</button></form></body></html>",
        client = escape_html(client_name),
        redirect_host = escape_html(redirect_host(&params.redirect_uri)),
        client_id = escape_html(&params.client_id),
        redirect_uri = escape_html(&params.redirect_uri),
        state = escape_html(params.state.as_deref().unwrap_or("")),
        challenge = escape_html(&params.code_challenge),
        error = error,
    )
}

/// The owner submitted the form. On success: the redirect URL carrying the
/// code. On a bad pasted token: `Ok(Err(page))` — re-render, never redirect.
pub fn approve_authorize(
    paths: &AppPaths,
    form: &str,
) -> Result<std::result::Result<String, String>> {
    let fields = parse_urlencoded(form);
    let get = |key: &str| fields.get(key).map(String::as_str).unwrap_or("");
    // Re-validate everything against the registry: the form is client input.
    let query = encode_urlencoded(&[
        ("response_type", "code"),
        ("code_challenge_method", "S256"),
        ("client_id", get("client_id")),
        ("redirect_uri", get("redirect_uri")),
        ("state", get("state")),
        ("code_challenge", get("code_challenge")),
    ]);
    let params = validate_authorize(paths, &query)?;
    let client_name = client_name(paths, &params.client_id)?;

    let legacy = remote::ensure_token(paths)?;
    let named = remote::load_named_tokens(paths)?;
    let pasted = get("token").trim();
    let level = (!pasted.is_empty())
        .then(|| remote::credential_level(pasted, &legacy, &named))
        .flatten();
    let Some(level) = level else {
        return Ok(Err(authorize_page(
            &params,
            &client_name,
            Some("that token did not authenticate; paste a current one"),
        )));
    };
    // The grant is what the owner chose on the consent page, defaulting to
    // read, and never above the pasted token's own level.
    let chosen = AccessLevel::parse(get("level")).unwrap_or(AccessLevel::Read);
    let level = chosen.min(level);
    let parent = named.iter().find(|token| token.token == pasted);
    let approved_by = parent
        .map(|token| token.name.clone())
        .unwrap_or_else(|| "the shared token".to_owned());

    let code = AuthCode {
        code: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
        client_id: params.client_id.clone(),
        redirect_uri: params.redirect_uri.clone(),
        code_challenge: params.code_challenge.clone(),
        level,
        approved_by,
        approved_by_id: parent.map(|token| token.id.clone()),
        parent_expires_ms: parent.and_then(|token| token.expires_ms),
        created_ms: now_ms(),
    };
    let _guard = lock_oauth_store();
    let mut store = load_store(paths)?;
    prune_codes(&mut store);
    store.codes.push(code.clone());
    save_store(paths, &store)?;

    let mut redirect = format!(
        "{}{}code={}",
        params.redirect_uri,
        if params.redirect_uri.contains('?') {
            "&"
        } else {
            "?"
        },
        code.code
    );
    if let Some(state) = &params.state {
        if !state.is_empty() {
            redirect.push_str("&state=");
            redirect.push_str(&percent_encode(state));
        }
    }
    Ok(Ok(redirect))
}

fn client_name(paths: &AppPaths, client_id: &str) -> Result<String> {
    Ok(load_store(paths)?
        .clients
        .iter()
        .find(|client| client.client_id == client_id)
        .map(|client| client.client_name.clone())
        .unwrap_or_else(|| "client".to_owned()))
}

fn prune_codes(store: &mut OauthStore) {
    let now = now_ms();
    store
        .codes
        .retain(|code| now.saturating_sub(code.created_ms) < CODE_TTL_MS);
}

// --- The token endpoint ------------------------------------------------------

/// `POST /oauth/token`. Mints (or rotates) a named token and answers the
/// standard token response. Errors are OAuth error JSON, status 400.
pub fn token_endpoint(
    paths: &AppPaths,
    form: &str,
) -> std::result::Result<serde_json::Value, serde_json::Value> {
    let fields = parse_urlencoded(form);
    let get = |key: &str| fields.get(key).map(String::as_str).unwrap_or("");
    match get("grant_type") {
        "authorization_code" => exchange_code(paths, &fields).map_err(oauth_error),
        "refresh_token" => refresh(paths, &fields).map_err(oauth_error),
        other => Err(serde_json::json!({
            "error": "unsupported_grant_type",
            "error_description": format!("`{other}` is not supported"),
        })),
    }
}

fn oauth_error(err: anyhow::Error) -> serde_json::Value {
    serde_json::json!({ "error": "invalid_grant", "error_description": err.to_string() })
}

fn exchange_code(
    paths: &AppPaths,
    fields: &std::collections::BTreeMap<String, String>,
) -> Result<serde_json::Value> {
    let get = |key: &str| fields.get(key).map(String::as_str).unwrap_or("");
    let _guard = lock_oauth_store();
    let mut store = load_store(paths)?;
    prune_codes(&mut store);
    let position = store
        .codes
        .iter()
        .position(|code| code.code == get("code"))
        .context("unknown or expired code")?;
    // Single-use whatever happens next: the code is removed and the store
    // saved *before* any check, so a failed exchange burns it too.
    let code = store.codes.remove(position);
    save_store(paths, &store)?;
    anyhow::ensure!(code.client_id == get("client_id"), "client_id mismatch");
    anyhow::ensure!(
        code.redirect_uri == get("redirect_uri"),
        "redirect_uri mismatch"
    );
    verify_pkce(get("code_verifier"), &code.code_challenge)?;
    anyhow::ensure!(
        parent_still_valid(paths, code.approved_by_id.as_deref()),
        "the credential that approved this grant is gone"
    );

    let client_name = store
        .clients
        .iter()
        .find(|client| client.client_id == code.client_id)
        .map(|client| client.client_name.clone())
        .unwrap_or_else(|| "client".to_owned());
    let access = mint_access_token(paths, &client_name, code.level, code.parent_expires_ms)?;
    let grant = RefreshGrant {
        secret: format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()),
        client_id: code.client_id,
        level: code.level,
        access_token_id: access.id.clone(),
        approved_by_id: code.approved_by_id.clone(),
        parent_expires_ms: code.parent_expires_ms,
        created_ms: now_ms(),
    };
    store.refresh_grants.push(grant.clone());
    save_store(paths, &store)?;
    Ok(token_response(&access, Some(&grant.secret)))
}

fn refresh(
    paths: &AppPaths,
    fields: &std::collections::BTreeMap<String, String>,
) -> Result<serde_json::Value> {
    let get = |key: &str| fields.get(key).map(String::as_str).unwrap_or("");
    let secret = get("refresh_token");
    anyhow::ensure!(!secret.is_empty(), "missing refresh_token");
    let _guard = lock_oauth_store();
    let mut store = load_store(paths)?;
    let index = store
        .refresh_grants
        .iter()
        .position(|grant| grant.secret == secret)
        .context("unknown refresh_token (its access token may have been revoked)")?;
    let (client_id, level, old_id, approved_by_id, parent_expires_ms) = {
        let grant = &store.refresh_grants[index];
        (
            grant.client_id.clone(),
            grant.level,
            grant.access_token_id.clone(),
            grant.approved_by_id.clone(),
            grant.parent_expires_ms,
        )
    };
    // A public client must name itself, and the grant is bound to it.
    anyhow::ensure!(get("client_id") == client_id, "client_id mismatch");
    if !parent_still_valid(paths, approved_by_id.as_deref()) {
        // The approving credential is gone: the grant dies with it.
        store.refresh_grants.remove(index);
        let _ = remote::revoke_named_token(paths, &old_id);
        save_store(paths, &store)?;
        anyhow::bail!("the credential that approved this grant is gone");
    }
    let client_name = store
        .clients
        .iter()
        .find(|client| client.client_id == client_id)
        .map(|client| client.client_name.clone())
        .unwrap_or_else(|| "client".to_owned());
    let access = mint_access_token(paths, &client_name, level, parent_expires_ms)?;
    // Rotate both halves, per OAuth 2.1 for public clients: the old access
    // token dies with the refresh that replaces it, and the refresh secret
    // itself is single-use.
    let _ = remote::revoke_named_token(paths, &old_id)?;
    let grant = &mut store.refresh_grants[index];
    grant.access_token_id = access.id.clone();
    grant.secret = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let rotated_secret = grant.secret.clone();
    save_store(paths, &store)?;
    Ok(token_response(&access, Some(&rotated_secret)))
}

/// Everything a token's revocation implies for OAuth, called by the daemon
/// after a successful `revoke_access_token`:
///
/// - the grant *answering* with that token dies (or revocation would last
///   one refresh), and
/// - every grant and pending code the token *approved* dies with it, their
///   minted access tokens revoked — anyone the token let in is out when the
///   token is.
pub fn forget_grants_for_token(paths: &AppPaths, token_id: &str) -> Result<()> {
    let _guard = lock_oauth_store();
    let mut store = load_store(paths)?;
    let before_grants = store.refresh_grants.len();
    let before_codes = store.codes.len();
    let mut orphaned_access_ids = Vec::new();
    store.refresh_grants.retain(|grant| {
        if grant.access_token_id == token_id {
            return false;
        }
        if grant.approved_by_id.as_deref() == Some(token_id) {
            orphaned_access_ids.push(grant.access_token_id.clone());
            return false;
        }
        true
    });
    store
        .codes
        .retain(|code| code.approved_by_id.as_deref() != Some(token_id));
    for access_id in &orphaned_access_ids {
        let _ = remote::revoke_named_token(paths, access_id);
    }
    if store.refresh_grants.len() != before_grants || store.codes.len() != before_codes {
        save_store(paths, &store)?;
    }
    Ok(())
}

fn mint_access_token(
    paths: &AppPaths,
    client_name: &str,
    level: AccessLevel,
    parent_expires_ms: Option<u64>,
) -> Result<NamedToken> {
    let days = capped_token_days(parent_expires_ms)
        .context("the credential that approved this grant has expired")?;
    let slug: String = client_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(24)
        .collect();
    let slug = if slug.is_empty() {
        "client".to_owned()
    } else {
        slug
    };
    let suffix = Uuid::new_v4().simple().to_string();
    let name = format!("oauth:{slug}:{}", &suffix[..8]);
    remote::create_named_token(paths, &name, level, Some(days))
}

fn token_response(access: &NamedToken, refresh: Option<&str>) -> serde_json::Value {
    let expires_in = access
        .expires_ms
        .map(|expires_ms| expires_ms.saturating_sub(now_ms()) / 1000)
        .unwrap_or(u64::from(ACCESS_TOKEN_DAYS) * 24 * 60 * 60);
    let mut response = serde_json::json!({
        "access_token": access.token,
        "token_type": "Bearer",
        "expires_in": expires_in,
        "scope": access.level.as_str(),
    });
    if let Some(refresh) = refresh {
        response["refresh_token"] = serde_json::Value::String(refresh.to_owned());
    }
    response
}

fn verify_pkce(verifier: &str, challenge: &str) -> Result<()> {
    anyhow::ensure!(
        (43..=128).contains(&verifier.len()),
        "code_verifier must be 43..=128 characters"
    );
    let digest = sha2::Sha256::digest(verifier.as_bytes());
    let computed = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    anyhow::ensure!(computed == challenge, "PKCE verification failed");
    Ok(())
}

// --- Tiny www-form-urlencoded helpers ----------------------------------------

pub fn parse_urlencoded(input: &str) -> std::collections::BTreeMap<String, String> {
    input
        .split('&')
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = percent_decode(key);
            (!key.is_empty()).then(|| (key, percent_decode(value)))
        })
        .collect()
}

fn encode_urlencoded(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", percent_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' => {
                let decoded = bytes
                    .get(index + 1..index + 3)
                    .and_then(|hex| std::str::from_utf8(hex).ok())
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                match decoded {
                    Some(byte) => {
                        out.push(byte);
                        index += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn paths_in(dir: &Path) -> AppPaths {
        AppPaths {
            config_dir: dir.join("config"),
            data_dir: dir.join("data"),
            state_dir: dir.join("state"),
            cache_dir: dir.join("cache"),
            database_path: dir.join("data/archductor.db"),
            logs_dir: dir.join("state/logs"),
        }
    }

    fn register(paths: &AppPaths, redirect: &str) -> String {
        let body = serde_json::json!({
            "client_name": "Test Client",
            "redirect_uris": [redirect],
        });
        register_client(paths, body.to_string().as_bytes()).unwrap()["client_id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn challenge_for(verifier: &str) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(sha2::Sha256::digest(verifier.as_bytes()))
    }

    #[test]
    fn urlencoded_round_trips() {
        let parsed = parse_urlencoded("a=1&b=two%20words&c=x%2By&d=plus+space");
        assert_eq!(parsed["a"], "1");
        assert_eq!(parsed["b"], "two words");
        assert_eq!(parsed["c"], "x+y");
        assert_eq!(parsed["d"], "plus space");
    }

    #[test]
    fn registration_refuses_cleartext_network_redirects() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        let body = serde_json::json!({ "redirect_uris": ["http://evil.example/cb"] });
        assert!(register_client(&paths, body.to_string().as_bytes()).is_err());
        register(&paths, "http://127.0.0.1:7777/cb");
        register(&paths, "https://claude.ai/api/mcp/auth_callback");
    }

    #[test]
    fn the_whole_code_flow_mints_a_named_token_with_the_pasted_tokens_level() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        let pasted =
            remote::create_named_token(&paths, "owner-manage", AccessLevel::Manage, None).unwrap();
        let client_id = register(&paths, "https://client.example/cb");
        let verifier = "a".repeat(43);
        let challenge = challenge_for(&verifier);

        // The authorize request validates against the registry…
        let query = format!(
            "response_type=code&code_challenge_method=S256&client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&state=xyz&code_challenge={challenge}"
        );
        validate_authorize(&paths, &query).unwrap();
        // …a wrong redirect_uri does not.
        assert!(
            validate_authorize(&paths, &query.replace("client.example", "attacker.example"))
                .is_err()
        );

        // A bad pasted token re-renders the page instead of redirecting.
        let form = format!(
            "client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&state=xyz&code_challenge={challenge}&token=wrong"
        );
        assert!(approve_authorize(&paths, &form).unwrap().is_err());

        // The real one redirects with a code. Asking for `full` with a
        // `manage` token grants `manage`: the consent choice never raises
        // the pasted credential's own level.
        let form = format!(
            "client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&state=xyz&code_challenge={challenge}&token={}&level=full",
            pasted.token
        );
        let redirect = approve_authorize(&paths, &form).unwrap().unwrap();
        assert!(
            redirect.starts_with("https://client.example/cb?code="),
            "{redirect}"
        );
        assert!(redirect.ends_with("&state=xyz"), "{redirect}");
        let code = redirect
            .split("code=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap()
            .to_owned();

        // A wrong verifier is refused — and burns the code (review 2, item
        // 8): the right verifier afterwards must fail too, or an attacker
        // gets retries against a stolen code.
        let bad = format!(
            "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&code_verifier={}",
            "b".repeat(43)
        );
        assert!(token_endpoint(&paths, &bad).is_err());
        let good_after_bad = format!(
            "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&code_verifier={verifier}"
        );
        assert!(
            token_endpoint(&paths, &good_after_bad).is_err(),
            "a code that failed an exchange must be spent"
        );

        let redirect = approve_authorize(&paths, &form).unwrap().unwrap();
        let code = redirect
            .split("code=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap()
            .to_owned();
        let good = format!(
            "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&code_verifier={verifier}"
        );
        let response = token_endpoint(&paths, &good).unwrap();
        assert_eq!(response["token_type"], "Bearer");
        assert_eq!(response["scope"], "manage");
        let access_token = response["access_token"].as_str().unwrap().to_owned();
        let refresh_secret = response["refresh_token"].as_str().unwrap().to_owned();

        // The access token is a named token at the inherited level.
        let named = remote::load_named_tokens(&paths).unwrap();
        let minted = named
            .iter()
            .find(|token| token.token == access_token)
            .expect("the access token is a named token");
        assert_eq!(minted.level, AccessLevel::Manage);

        // The consent page names the levels it offers, defaulting to read.
        let page = authorize_page(
            &validate_authorize(&paths, &query).unwrap(),
            "Example",
            None,
        );
        assert!(page.contains("name=\"level\""), "{page}");
        assert!(
            page.contains("value=\"read\" selected"),
            "read must be the default: {page}"
        );

        // Omitting the level grants read, not the pasted token's level.
        let read_form = format!(
            "client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&state=xyz&code_challenge={challenge}&token={}",
            pasted.token
        );
        let redirect = approve_authorize(&paths, &read_form).unwrap().unwrap();
        let code = redirect
            .split("code=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap()
            .to_owned();
        let good = format!(
            "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&code_verifier={verifier}"
        );
        let response = token_endpoint(&paths, &good).unwrap();
        assert_eq!(response["scope"], "read");
        assert!(
            minted.name.starts_with("oauth:test-client:"),
            "{}",
            minted.name
        );
        assert!(minted.expires_ms.is_some());

        // A refresh without the grant's client_id is refused (review 2,
        // item 10).
        assert!(token_endpoint(
            &paths,
            &format!("grant_type=refresh_token&refresh_token={refresh_secret}")
        )
        .is_err());

        // Refresh rotates both halves: new access token, new refresh secret.
        let response = token_endpoint(
            &paths,
            &format!(
                "grant_type=refresh_token&refresh_token={refresh_secret}&client_id={client_id}"
            ),
        )
        .unwrap();
        let rotated = response["access_token"].as_str().unwrap().to_owned();
        let rotated_refresh = response["refresh_token"].as_str().unwrap().to_owned();
        assert_ne!(rotated, access_token);
        assert_ne!(rotated_refresh, refresh_secret);
        // The spent refresh secret is dead (review 2, item 10).
        assert!(token_endpoint(
            &paths,
            &format!(
                "grant_type=refresh_token&refresh_token={refresh_secret}&client_id={client_id}"
            ),
        )
        .is_err());
        // Refresh never raises the level: the rotated token carries the
        // grant's level, unchanged.
        assert_eq!(response["scope"], "manage");
        let named = remote::load_named_tokens(&paths).unwrap();
        assert!(named.iter().any(|token| token.token == rotated));
        assert!(!named.iter().any(|token| token.token == access_token));
        assert_eq!(
            named
                .iter()
                .find(|token| token.token == rotated)
                .unwrap()
                .level,
            AccessLevel::Manage
        );

        // Revoking the rotated token severs the refresh grant.
        let rotated_id = named
            .iter()
            .find(|token| token.token == rotated)
            .unwrap()
            .id
            .clone();
        remote::revoke_named_token(&paths, &rotated_id).unwrap();
        forget_grants_for_token(&paths, &rotated_id).unwrap();
        assert!(token_endpoint(
            &paths,
            &format!(
                "grant_type=refresh_token&refresh_token={rotated_refresh}&client_id={client_id}"
            ),
        )
        .is_err());
    }

    /// Review 2, item 9: the loopback allowance must compare the host
    /// exactly, not by prefix.
    #[test]
    fn loopback_redirects_are_matched_by_exact_host() {
        assert!(is_acceptable_redirect("https://client.example/cb"));
        assert!(is_acceptable_redirect("http://localhost/cb"));
        assert!(is_acceptable_redirect("http://localhost:8080/cb"));
        assert!(is_acceptable_redirect("http://127.0.0.1:49152/cb"));
        assert!(is_acceptable_redirect("http://[::1]:8080/cb"));
        assert!(!is_acceptable_redirect("http://localhost.example.com/cb"));
        assert!(!is_acceptable_redirect("http://127.0.0.1.example.com/cb"));
        assert!(!is_acceptable_redirect("http://user@localhost/cb"));
        assert!(!is_acceptable_redirect("http://192.168.1.4/cb"));
        assert!(!is_acceptable_redirect("ftp://localhost/cb"));
    }

    /// Review 2 minors: registration is bounded, and the consent page shows
    /// where the code will be sent.
    #[test]
    fn registration_is_bounded_and_consent_names_the_redirect_host() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        remote::ensure_token(&paths).unwrap();

        // Too many redirect URIs in one registration.
        let uris: Vec<String> = (0..9)
            .map(|index| format!("https://client.example/cb{index}"))
            .collect();
        let body = serde_json::json!({ "client_name": "Big", "redirect_uris": uris });
        assert!(register_client(&paths, body.to_string().as_bytes()).is_err());

        // The client count is capped.
        for index in 0..super::MAX_REGISTERED_CLIENTS {
            let body = serde_json::json!({
                "client_name": format!("c{index}"),
                "redirect_uris": ["https://client.example/cb"],
            });
            register_client(&paths, body.to_string().as_bytes()).unwrap();
        }
        let body = serde_json::json!({
            "client_name": "one-too-many",
            "redirect_uris": ["https://client.example/cb"],
        });
        assert!(register_client(&paths, body.to_string().as_bytes()).is_err());

        // The consent page names the redirect host, not just the client.
        let params = AuthorizeParams {
            client_id: "x".to_owned(),
            redirect_uri: "https://client.example/cb".to_owned(),
            state: None,
            code_challenge: "c".to_owned(),
        };
        let page = authorize_page(&params, "Innocuous Name", None);
        assert!(page.contains("client.example"), "{page}");
    }

    /// Review 2, item 11: a grant dies with the credential that approved
    /// it — revoking the pasted token cuts off the OAuth client it let in,
    /// and a short-lived pasted token cannot mint a longer-lived one.
    #[test]
    fn a_grant_dies_with_the_credential_that_approved_it() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        remote::ensure_token(&paths).unwrap();
        // The pasted credential expires in 3 days.
        let pasted =
            remote::create_named_token(&paths, "short", AccessLevel::Manage, Some(3)).unwrap();

        let registration = serde_json::json!({
            "client_name": "Client",
            "redirect_uris": ["https://client.example/cb"],
        });
        let client = register_client(&paths, registration.to_string().as_bytes()).unwrap();
        let client_id = client["client_id"].as_str().unwrap().to_owned();
        let verifier = "a".repeat(43);
        let challenge = challenge_for(&verifier);

        let form = format!(
            "client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&code_challenge={challenge}&token={}&level=manage",
            pasted.token
        );
        let redirect = approve_authorize(&paths, &form).unwrap().unwrap();
        let code = redirect
            .split("code=")
            .nth(1)
            .unwrap()
            .split('&')
            .next()
            .unwrap()
            .to_owned();
        let exchange = format!(
            "grant_type=authorization_code&code={code}&client_id={client_id}&redirect_uri=https%3A%2F%2Fclient.example%2Fcb&code_verifier={verifier}"
        );
        let response = token_endpoint(&paths, &exchange).unwrap();
        let access_token = response["access_token"].as_str().unwrap().to_owned();
        let refresh_secret = response["refresh_token"].as_str().unwrap().to_owned();

        // The minted token expires no later than the pasted one.
        let named = remote::load_named_tokens(&paths).unwrap();
        let minted = named
            .iter()
            .find(|token| token.token == access_token)
            .unwrap()
            .clone();
        assert!(
            minted.expires_ms.unwrap() <= pasted.expires_ms.unwrap(),
            "minted {:?} outlives pasted {:?}",
            minted.expires_ms,
            pasted.expires_ms
        );

        // Revoking the pasted token severs the grant it approved and
        // revokes the token it minted.
        remote::revoke_named_token(&paths, &pasted.id).unwrap();
        forget_grants_for_token(&paths, &pasted.id).unwrap();
        let named = remote::load_named_tokens(&paths).unwrap();
        assert!(
            !named.iter().any(|token| token.token == access_token),
            "the minted access token survived its parent's revocation"
        );
        assert!(
            token_endpoint(
                &paths,
                &format!(
                    "grant_type=refresh_token&refresh_token={refresh_secret}&client_id={client_id}"
                ),
            )
            .is_err(),
            "the grant survived its parent's revocation"
        );
    }

    #[test]
    fn metadata_names_the_endpoints_on_the_given_origin() {
        let metadata = authorization_server_metadata("https://d.example");
        assert_eq!(metadata["issuer"], "https://d.example");
        assert_eq!(metadata["token_endpoint"], "https://d.example/oauth/token");
        assert_eq!(
            protected_resource_metadata("https://d.example")["authorization_servers"][0],
            "https://d.example"
        );
    }
}

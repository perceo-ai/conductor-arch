//! A minimal HTTP/1.1 face for the daemon: one address that serves the RPC
//! protocol (`POST /rpc`), the MCP server (`POST /mcp`), and a health check
//! (`GET /healthz`), authenticated by the same access tokens as the TCP
//! transport, carried as `Authorization: Bearer <token>`.
//!
//! This module is only the wire layer — request parsing and response
//! serialization over a byte stream, with hard caps. Routing, authentication
//! and dispatch live in `server.rs`, next to the state they need. The server
//! speaks exactly one request per connection (`Connection: close`), which
//! keeps parsing honest and is plenty for RPC-sized exchanges; a reverse
//! proxy in front pools connections if it cares.
//!
//! Like the TCP listener, this is cleartext. TLS belongs to whatever sits in
//! front (the self-hosting step puts a certificate-managing proxy there);
//! the daemon warns when the address is not loopback.

use std::io::{self, BufRead, Write};
use std::net::SocketAddr;

use anyhow::Result;

/// Environment override for the HTTP listener address. Same grammar as the
/// TCP listener: a bare port binds loopback.
pub const HTTP_LISTEN_ENV: &str = "ARCHDUCTOR_ARCHCAR_HTTP";

/// The request line plus all headers must fit here. Generous for curl, tiny
/// for a hostile peer.
const MAX_HEAD_BYTES: usize = 16 * 1024;

/// Bodies are JSON requests; the largest legitimate one is a chat attachment
/// (base64 of [`crate::chat_attachments::MAX_CHAT_ATTACHMENT_BYTES`]).
const MAX_BODY_BYTES: usize = 24 * 1024 * 1024;

/// What a request may carry before it has proven a valid credential: enough
/// for any OAuth form or JSON-RPC handshake, far too small to be a useful
/// memory or bandwidth lever. The full limit applies only once the bearer
/// in the head authenticates.
const MAX_UNAUTHENTICATED_BODY_BYTES: usize = 64 * 1024;

/// Where the daemon should serve HTTP, if anywhere. Environment only for
/// now: the self-hosting deployment sets it on the service, and nothing
/// else writes it yet.
pub fn configured_http_addr() -> Option<Result<SocketAddr>> {
    std::env::var(HTTP_LISTEN_ENV)
        .ok()
        .map(|value| super::remote::parse_listen_addr(&value))
}

/// One parsed request. Only what the daemon routes on is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    /// What followed `?` in the request target, percent-encoded as sent.
    pub query: String,
    /// The `Authorization: Bearer` credential, when one was sent.
    pub bearer: Option<String>,
    /// `Host`, as sent; with `forwarded_proto` it reconstructs the public
    /// origin for the OAuth discovery documents.
    pub host: Option<String>,
    pub forwarded_proto: Option<String>,
    pub body: Vec<u8>,
}

/// A request the parser refused, already shaped as the reply to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRefusal {
    pub status: u16,
    pub reason: &'static str,
    pub message: String,
}

impl HttpRefusal {
    fn new(status: u16, reason: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            reason,
            message: message.into(),
        }
    }
}

/// Read one request off the stream. `Err(io)` is a dead or silent peer;
/// `Ok(Err(refusal))` is a live peer that sent something unservable.
/// Read one request. `authorize` is consulted with the head's bearer before
/// the body is read: an unauthenticated request may carry at most
/// [`MAX_UNAUTHENTICATED_BODY_BYTES`], so no one spends the daemon's memory
/// without a credential.
pub fn read_request<R: BufRead>(
    reader: &mut R,
    authorize: impl Fn(Option<&str>) -> bool,
) -> io::Result<std::result::Result<HttpRequest, HttpRefusal>> {
    let mut head = Vec::new();
    // Read the head byte-wise up to the blank line, bounded. A BufRead makes
    // this cheap, and stopping exactly at the boundary leaves the body
    // unconsumed for the length-bounded read below.
    loop {
        let mut byte = [0_u8; 1];
        match reader.read(&mut byte)? {
            0 => {
                if head.is_empty() {
                    // The peer connected and said nothing: not worth a reply.
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "no request"));
                }
                return Ok(Err(HttpRefusal::new(
                    400,
                    "Bad Request",
                    "request ended inside the header section",
                )));
            }
            _ => head.push(byte[0]),
        }
        if head.ends_with(b"\r\n\r\n") || head.ends_with(b"\n\n") {
            break;
        }
        if head.len() > MAX_HEAD_BYTES {
            return Ok(Err(HttpRefusal::new(
                431,
                "Request Header Fields Too Large",
                format!("the request head exceeds {MAX_HEAD_BYTES} bytes"),
            )));
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Ok(Err(HttpRefusal::new(
            400,
            "Bad Request",
            format!("unparseable request line `{request_line}`"),
        )));
    };

    let (path, query) = match path.split_once('?') {
        Some((path, query)) => (path, query),
        None => (path, ""),
    };
    let mut bearer = None;
    let mut host = None;
    let mut forwarded_proto = None;
    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "authorization" => {
                bearer = value
                    .strip_prefix("Bearer ")
                    .or_else(|| value.strip_prefix("bearer "))
                    .map(|token| token.trim().to_owned());
            }
            "host" => host = Some(value.to_owned()),
            "x-forwarded-proto" => forwarded_proto = Some(value.to_owned()),
            "content-length" => match value.parse::<usize>() {
                Ok(length) => content_length = Some(length),
                Err(_) => {
                    return Ok(Err(HttpRefusal::new(
                        400,
                        "Bad Request",
                        format!("unparseable Content-Length `{value}`"),
                    )));
                }
            },
            "transfer-encoding" => {
                chunked = value.to_ascii_lowercase().contains("chunked");
            }
            _ => {}
        }
    }
    // Chunked bodies would need a decoder nobody sending JSON needs; refuse
    // them rather than misread them.
    if chunked {
        return Ok(Err(HttpRefusal::new(
            411,
            "Length Required",
            "send a Content-Length body; chunked requests are not supported",
        )));
    }
    let content_length = content_length.unwrap_or(0);
    let body_limit = if authorize(bearer.as_deref()) {
        MAX_BODY_BYTES
    } else {
        MAX_UNAUTHENTICATED_BODY_BYTES
    };
    if content_length > body_limit {
        return Ok(Err(HttpRefusal::new(
            413,
            "Content Too Large",
            format!("the body exceeds {body_limit} bytes"),
        )));
    }
    let mut body = vec![0_u8; content_length];
    if content_length > 0 {
        if let Err(err) = reader.read_exact(&mut body) {
            if err.kind() == io::ErrorKind::UnexpectedEof {
                return Ok(Err(HttpRefusal::new(
                    400,
                    "Bad Request",
                    "the body ended before Content-Length was satisfied",
                )));
            }
            return Err(err);
        }
    }
    Ok(Ok(HttpRequest {
        method: method.to_owned(),
        path: path.to_owned(),
        query: query.to_owned(),
        bearer,
        host,
        forwarded_proto,
        body,
    }))
}

fn reason_for(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "",
    }
}

/// Write one complete response and signal the close.
pub fn respond<W: Write>(
    writer: &mut W,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    respond_with_headers(writer, status, content_type, &[], body)
}

/// [`respond`], with extra headers (`WWW-Authenticate`, `Location`).
pub fn respond_with_headers<W: Write>(
    writer: &mut W,
    status: u16,
    content_type: &str,
    extra: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    write!(
        writer,
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reason_for(status),
        body.len()
    )?;
    for (name, value) in extra {
        write!(writer, "{name}: {value}\r\n")?;
    }
    writer.write_all(b"\r\n")?;
    writer.write_all(body)?;
    writer.flush()
}

/// Write the head of a streaming response; the caller then writes NDJSON
/// lines until the peer hangs up. Close-delimited, which every proxy
/// understands.
pub fn respond_stream_head<W: Write>(writer: &mut W) -> io::Result<()> {
    write!(
        writer,
        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
    )?;
    writer.flush()
}

/// Reply to a refusal the parser produced.
pub fn respond_refusal<W: Write>(writer: &mut W, refusal: &HttpRefusal) -> io::Result<()> {
    let body = serde_json::json!({ "type": "error", "message": refusal.message }).to_string();
    respond(writer, refusal.status, "application/json", body.as_bytes())
}

/// The public origin for the OAuth discovery documents: the operator's
/// override first, else what the request itself says, which behind the
/// self-hosting proxy is the public name.
pub fn request_origin(request: &HttpRequest) -> String {
    if let Ok(origin) = std::env::var(super::oauth::PUBLIC_URL_ENV) {
        let origin = origin.trim().trim_end_matches('/');
        if !origin.is_empty() {
            return origin.to_owned();
        }
    }
    let proto = request.forwarded_proto.as_deref().unwrap_or("http");
    let host = request.host.as_deref().unwrap_or("127.0.0.1");
    format!("{proto}://{host}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn parse(raw: &str) -> std::result::Result<HttpRequest, HttpRefusal> {
        parse_authorized(raw, |_| true)
    }

    fn parse_authorized(
        raw: &str,
        authorize: impl Fn(Option<&str>) -> bool,
    ) -> std::result::Result<HttpRequest, HttpRefusal> {
        read_request(&mut BufReader::new(raw.as_bytes()), authorize).unwrap()
    }

    /// Review 2 minor: a 24 MB body could be read before authentication.
    /// Without a credential the body cap is 64 KB, refused from the head's
    /// Content-Length, before any body byte is read.
    #[test]
    fn an_unauthenticated_body_is_capped_small() {
        let refusal = parse_authorized(
            "POST /rpc HTTP/1.1\r\nHost: x\r\nContent-Length: 1048576\r\n\r\n",
            |bearer| bearer.is_some(),
        )
        .unwrap_err();
        assert_eq!(refusal.status, 413);

        // The same length with a valid bearer is allowed through.
        let raw = format!(
            "POST /rpc HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer good\r\nContent-Length: 70000\r\n\r\n{}",
            "x".repeat(70000)
        );
        let request = parse_authorized(&raw, |bearer| bearer == Some("good")).unwrap();
        assert_eq!(request.body.len(), 70000);

        // And with a wrong bearer it is refused at the small cap.
        let refusal = parse_authorized(
            "POST /rpc HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer bad\r\nContent-Length: 70000\r\n\r\n",
            |bearer| bearer == Some("good"),
        )
        .unwrap_err();
        assert_eq!(refusal.status, 413);
    }

    #[test]
    fn a_post_with_a_bearer_and_a_body_parses() {
        let request = parse(
            "POST /rpc HTTP/1.1\r\nHost: x\r\nauthorization: Bearer secret-token\r\nContent-Length: 2\r\n\r\n{}",
        )
        .unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/rpc");
        assert_eq!(request.bearer.as_deref(), Some("secret-token"));
        assert_eq!(request.body, b"{}");
    }

    #[test]
    fn a_get_without_a_body_parses() {
        let request = parse("GET /healthz HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/healthz");
        assert_eq!(request.bearer, None);
        assert!(request.body.is_empty());
    }

    #[test]
    fn an_oversized_body_is_refused_before_it_is_read() {
        let refusal = parse("POST /rpc HTTP/1.1\r\nContent-Length: 999999999\r\n\r\n").unwrap_err();
        assert_eq!(refusal.status, 413);
    }

    #[test]
    fn a_chunked_request_is_refused_not_misread() {
        let refusal =
            parse("POST /rpc HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n").unwrap_err();
        assert_eq!(refusal.status, 411);
    }

    #[test]
    fn a_truncated_body_is_a_bad_request_not_a_hang() {
        let refusal = parse("POST /rpc HTTP/1.1\r\nContent-Length: 10\r\n\r\n{}").unwrap_err();
        assert_eq!(refusal.status, 400);
    }

    #[test]
    fn an_unbounded_header_section_is_cut_off() {
        let mut raw = String::from("POST /rpc HTTP/1.1\r\n");
        for index in 0..2000 {
            raw.push_str(&format!("X-Pad-{index}: {}\r\n", "y".repeat(64)));
        }
        raw.push_str("\r\n");
        let refusal = parse(&raw).unwrap_err();
        assert_eq!(refusal.status, 431);
    }

    #[test]
    fn responses_carry_length_and_close() {
        let mut out = Vec::new();
        respond(&mut out, 200, "application/json", b"{}").unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
        assert!(text.contains("Content-Length: 2\r\n"), "{text}");
        assert!(text.contains("Connection: close\r\n"), "{text}");
        assert!(text.ends_with("\r\n\r\n{}"), "{text}");
    }
}

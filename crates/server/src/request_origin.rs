//! Who may call the local server: this machine's own programs and the app's own window.
//!
//! The server has no login. It listens on the loopback address, which keeps other machines out
//! but not the pages open in the operator's browser: a browser sends a page's requests to
//! `127.0.0.1` like to any other address. [`guard`] is the outermost layer of the router, so it
//! covers every route, the WebSocket ones included (a browser applies no cross-origin rule to a
//! WebSocket: only the server can refuse it).
//!
//! What is let through:
//!
//! * `Host` names this machine (`127.0.0.1`, `localhost`, `[::1]`) or the address the server was
//!   told to listen on. A web address that was pointed at `127.0.0.1` keeps its own name in
//!   `Host`, so it is refused.
//! * `Origin`, which a browser puts on every WebSocket and every cross-site write, is absent (the
//!   app, the command line and the MCP server send none) or is the app window's own
//!   ([`APP_ORIGINS`]). Another page on this machine (a preview of a client's app on another port)
//!   is refused like any other page.
//! * `Sec-Fetch-Site`, which a browser puts on a request with no `Origin` (an image, a link, a
//!   frame), does not say that another site made the request.

use axum::extract::Request;
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;

/// The origin of the desktop app's window, per platform (Dioxus serves the app from its own
/// scheme on macOS and Linux and from a reserved name on Windows and Android).
pub const APP_ORIGINS: [&str; 3] = [
    "dioxus://index.html",
    "http://dioxus.index.html",
    "https://dioxus.index.html",
];

/// Why a request was refused. The text names no route and nothing of the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Host,
    Origin,
    Site,
}

impl Refused {
    fn sentence(self) -> &'static str {
        match self {
            Self::Host => {
                "This server answers only requests addressed to this computer (127.0.0.1 or \
                 localhost)."
            }
            Self::Origin | Self::Site => {
                "This server answers only the Camerata app, its command line and its MCP server, \
                 not a web page."
            }
        }
    }
}

/// The host of `authority` without its port, lower case, brackets of an IPv6 address kept.
fn host_name(authority: &str) -> String {
    let authority = authority.trim();
    let host = match authority.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((inside, _)) => return format!("[{}]", inside.to_ascii_lowercase()),
            None => authority,
        },
        None => authority.split(':').next().unwrap_or(authority),
    };
    host.to_ascii_lowercase()
}

/// Whether `authority` (a `Host` value) names this machine or `bound`, the host the server was
/// told to listen on.
fn host_is_ours(authority: &str, bound: Option<&str>) -> bool {
    let host = host_name(authority);
    matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]")
        || bound.is_some_and(|b| !b.is_empty() && host == host_name(b))
}

/// The decision, from the request's headers alone. `bound` is the address the server listens on
/// (`host:port`), when it is known.
pub fn check(uri: &Uri, headers: &HeaderMap, bound: Option<&str>) -> Result<(), Refused> {
    // A header that is not plain text is not one of ours.
    let text = |v: &axum::http::HeaderValue| v.to_str().unwrap_or("?").to_string();
    // A request with neither a `Host` nor an address in its request line was not made by a
    // browser, which always sends one.
    let mut named: Vec<String> = headers.get_all(header::HOST).iter().map(text).collect();
    named.extend(uri.authority().map(|a| a.as_str().to_string()));
    if named.iter().any(|h| !host_is_ours(h, bound)) {
        return Err(Refused::Host);
    }
    let origins: Vec<String> = headers.get_all(header::ORIGIN).iter().map(text).collect();
    if !origins.is_empty() {
        return if origins.iter().all(|o| APP_ORIGINS.contains(&o.as_str())) {
            Ok(())
        } else {
            Err(Refused::Origin)
        };
    }
    let another_site = headers
        .get_all("sec-fetch-site")
        .iter()
        .any(|v| !matches!(v.as_bytes(), b"none" | b"same-origin"));
    if another_site {
        return Err(Refused::Site);
    }
    Ok(())
}

/// The layer: [`check`], then the route. A refusal is a `403` and the route never runs.
pub async fn guard(bound: Option<std::sync::Arc<str>>, req: Request, next: Next) -> Response {
    match check(req.uri(), req.headers(), bound.as_deref()) {
        Ok(()) => next.run(req).await,
        Err(why) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": why.sentence(), "refused": "not_the_app" })),
        )
            .into_response(),
    }
}

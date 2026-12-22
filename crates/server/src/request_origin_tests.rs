//! The local server answers this machine's own programs and the app's window, never a web page.

#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

use crate::request_origin::APP_ORIGINS;
use crate::AppState;

const PAGE: &str = "https://page.example";

async fn status_of(method: &str, uri: &str, headers: &[(&str, &str)]) -> StatusCode {
    let mut req = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    crate::router(AppState::seeded())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

/// The status line a real server gives a WebSocket opening request on `path` with `headers`.
async fn websocket_status_line(path: &str, headers: &str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, crate::router(AppState::seeded()))
            .await
            .unwrap();
    });
    let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{headers}\r\n"
    );
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    let mut byte = [0u8; 1];
    while !answer.ends_with(b"\r\n") {
        assert_eq!(socket.read(&mut byte).await.unwrap(), 1, "no answer");
        answer.push(byte[0]);
    }
    server.abort();
    String::from_utf8(answer).unwrap().trim_end().to_string()
}

#[tokio::test]
async fn a_web_page_cannot_open_the_terminal_socket() {
    for origin in [PAGE, "http://localhost:3000", "null"] {
        let line =
            websocket_status_line("/api/terminal/ws", &format!("Origin: {origin}\r\n")).await;
        assert_eq!(line, "HTTP/1.1 403 Forbidden", "origin {origin}");
    }
}

#[tokio::test]
async fn a_web_page_cannot_read_or_write_through_the_server() {
    for method in ["GET", "POST", "DELETE"] {
        for uri in ["/api/health", "/api/projects", "/api/settings"] {
            assert_eq!(
                status_of(method, uri, &[("origin", PAGE)]).await,
                StatusCode::FORBIDDEN,
                "{method} {uri}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_pointed_at_this_machine_is_refused() {
    for host in [
        "page.example",
        "page.example:8787",
        "127.0.0.1.page.example:8787",
        "localhost.page.example",
        "192.0.2.7:8787",
        "",
    ] {
        assert_eq!(
            status_of("GET", "/api/health", &[("host", host)]).await,
            StatusCode::FORBIDDEN,
            "host {host:?}"
        );
    }
}

/// A browser sends no `Origin` with an image, a link or a frame, but says another site asked.
#[tokio::test]
async fn a_request_another_site_made_without_an_origin_is_refused() {
    for site in ["cross-site", "same-site"] {
        assert_eq!(
            status_of("GET", "/api/health", &[("sec-fetch-site", site)]).await,
            StatusCode::FORBIDDEN,
            "{site}"
        );
    }
}

#[tokio::test]
async fn the_app_the_command_line_and_the_mcp_server_are_answered() {
    for host in [
        "127.0.0.1:8787",
        "localhost:8787",
        "LOCALHOST",
        "[::1]:8787",
    ] {
        assert_eq!(
            status_of("GET", "/api/health", &[("host", host)]).await,
            StatusCode::OK,
            "host {host}"
        );
    }
    for origin in APP_ORIGINS {
        let headers = [
            ("host", "127.0.0.1:8787"),
            ("origin", origin),
            ("sec-fetch-site", "cross-site"),
        ];
        assert_eq!(
            status_of("GET", "/api/health", &headers).await,
            StatusCode::OK,
            "origin {origin}"
        );
    }
    assert_eq!(status_of("GET", "/api/health", &[]).await, StatusCode::OK);
}

/// A server told to listen on another address answers requests addressed to it by that name.
#[test]
fn the_address_the_server_listens_on_is_its_own_name() {
    let check = |host: &str, bound: Option<&str>| {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("host", host.parse().unwrap());
        crate::request_origin::check(&"/api/health".parse().unwrap(), &headers, bound)
    };
    assert!(check("192.0.2.7:8787", Some("192.0.2.7:8787")).is_ok());
    assert!(check("192.0.2.8:8787", Some("192.0.2.7:8787")).is_err());
    assert!(check("192.0.2.7:8787", None).is_err());
    assert!(check("page.example", Some("0.0.0.0:8787")).is_err());
}

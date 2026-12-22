//! Requests that the reader of the app side (#1640) does not list, because no server of the app is
//! called that way: the plain modules of Node, a few older libraries and sockets.

use std::collections::BTreeSet;

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::code::{Code, Shown, HOLE};
use super::scan::{Scan, What};
use crate::client_server::syntax::{At, Value};

const PACKAGES: &[&str] = &[
    "http",
    "https",
    "http2",
    "needle",
    "request",
    "request-promise",
    "superagent",
    "undici",
];
const NAMES: &[&str] = &[
    "connect", "default", "del", "delete", "get", "head", "patch", "pipeline", "post", "put",
    "request", "stream",
];
const SOCKETS: &[&str] = &["WebSocket", "EventSource"];
const SOCKET_PACKAGES: &[&str] = &["ws", "reconnecting-websocket", "eventsource"];

/// Whether `at` is such a request.
pub(super) fn call(scan: &mut Scan<'_, '_, '_>, at: At) -> bool {
    let code = scan.code;
    if scan.known.calls.contains_key(&at) {
        return false;
    }
    let Some(origin) = code.child(at, "function").and_then(|f| code.origin(f)) else {
        return false;
    };
    let package = origin.specifier;
    let package = package.strip_prefix("node:").unwrap_or(package);
    let name = origin.direct.as_ref().and_then(|path| path.last());
    if !PACKAGES.contains(&package) || !name.is_some_and(|n| NAMES.contains(n)) {
        return false;
    }
    goes_out(scan, at, code.arguments(at));
    true
}

/// `new WebSocket("wss://live.example")`
pub(super) fn opened(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let Some(class) = code.child(at, "constructor") else {
        return;
    };
    let is_socket = match code.program.value(class) {
        Value::Global(_) => SOCKETS.contains(&code.text(class)),
        Value::Outside(outside) => SOCKET_PACKAGES.contains(&outside.specifier),
        _ => false,
    };
    if is_socket {
        goes_out(scan, at, code.arguments(at).into_iter().take(1).collect());
    }
}

/// The hosts that the address of a call starts with, when each text it may be has one.
pub(super) fn hosts(code: Code<'_, '_>, at: At) -> Vec<String> {
    let Some(first) = code.arguments(at).first().copied() else {
        return Vec::new();
    };
    let address = code.field(first, "url").unwrap_or(first);
    let texts = code.texts(address);
    let host = |text: &Shown| {
        let (scheme, rest) = text.text().split_once("://")?;
        // Without the sign after it the host may go on in the next piece.
        let (host, _) = rest.split_once(['/', '?', '#'])?;
        let is_shown = matches!(scheme, "http" | "https") && !host.contains(HOLE);
        (is_shown && !host.is_empty()).then(|| host.to_string())
    };
    let shown: Option<BTreeSet<String>> = texts.iter().map(host).collect();
    shown.unwrap_or_default().into_iter().collect()
}

fn goes_out(scan: &mut Scan<'_, '_, '_>, at: At, arguments: Vec<At>) {
    let code = scan.code;
    // `needle("get", address)`: the address is the first text that is one.
    let shown: Vec<Address> = arguments.iter().flat_map(|a| addresses(code, *a)).collect();
    let reason = NotDeterminedReason::AddressBuiltAtRunTime;
    if shown.is_empty() {
        scan.not_shown(at, LinkKind::Calls, reason, PartKind::Endpoint, None);
    }
    for address in shown {
        match address {
            Address::Host(host) => scan.uses(at, LinkKind::Calls, What::Host(host)),
            // Said with the addresses that stand in the code and in no call.
            Address::Own(path) if path.starts_with("/api/") => {}
            Address::Own(path) => {
                let reason = NotDeterminedReason::ActionNotShown;
                let path = path.split(['?', '#', HOLE]).next().map(str::to_string);
                scan.not_shown(at, LinkKind::Calls, reason, PartKind::Endpoint, path);
            }
        }
    }
}

enum Address {
    Host(String),
    /// A path of the app itself.
    Own(String),
}

fn addresses(code: Code<'_, '_>, argument: At) -> Vec<Address> {
    // `https.request({ hostname: "api.example", path: "/x" })`
    let field = code
        .field(argument, "hostname")
        .or_else(|| code.field(argument, "host"));
    if let Some(field) = field {
        let hosts = code.texts(field).into_iter().filter_map(|t| t.whole());
        return hosts.map(Address::Host).collect();
    }
    let read = |text: &str| {
        if text.starts_with('/') {
            return Some(Address::Own(text.to_string()));
        }
        let (scheme, rest) = text.split_once("://")?;
        if !matches!(scheme, "http" | "https" | "ws" | "wss") {
            return None;
        }
        let host = rest.split(['/', '?', '#']).next()?;
        (!host.contains(HOLE) && !host.is_empty()).then(|| Address::Host(host.to_string()))
    };
    let texts = code.texts(argument);
    texts.iter().filter_map(|t| read(t.text())).collect()
}

//! The outside services that a request names by its address: `fetch("https://api.resend.com/...")`.
//! The company is found by its host in the table of [`super::outside`], and a host that is not in it
//! is shown by its name. A request whose address the code puts together is said to be not shown.
//!
//! In JavaScript and TypeScript `links/` follows the requests. What is read here is only kept for the
//! requests that it does not know.

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartKind};

use super::build::{Builder, Gap};
use super::code_text::CodeText;
use super::outside;
use super::services::Services;

/// Functions that take the address as their first value.
const FUNCTIONS: &[&str] = &[
    "$.ajax",
    "$.get",
    "$.getJSON",
    "$.post",
    "$fetch",
    "EventSource",
    "WebSocket",
    "axios",
    "fetch",
    "got",
    "ky",
    "navigator.sendBeacon",
    "ofetch",
    "urlopen",
];
/// Libraries whose methods do.
const LIBRARIES: &[&str] = &[
    "axios",
    "got",
    "http",
    "https",
    "httpx",
    "ky",
    "needle",
    "requests",
    "superagent",
    "undici",
    "urllib.request",
];
const METHODS: &[&str] = &[
    "delete", "get", "head", "patch", "post", "put", "request", "stream", "urlopen",
];
/// The words that may stand before the address: `requests.request("GET", url)`.
const VERBS: &[&str] = &["DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT"];
/// What makes a client that later requests go through, with the field for the address.
const CLIENTS: &[(&str, &str)] = &[
    ("axios.create", "baseURL"),
    ("ky.create", "prefixUrl"),
    ("got.extend", "prefixUrl"),
    ("httpx.Client", "base_url"),
    ("httpx.AsyncClient", "base_url"),
    ("aiohttp.ClientSession", "base_url"),
    ("requests.Session", "base_url"),
];

/// Where a request goes, as far as the code shows it.
#[derive(Debug, PartialEq, Eq)]
enum Address {
    Host(String),
    /// An address of the app itself.
    Own,
    NotShown,
}

pub(super) fn read(
    path: &str,
    code: &CodeText,
    python: bool,
    services: &Services,
    map: &mut Builder,
) {
    for open in code.find("(", false) {
        map.work.add(1);
        let name = callee(code, open);
        // `links` follows the calls of JavaScript, but no `xhr.open`.
        let is_xhr = name.ends_with(".open");
        let client = CLIENTS.iter().find(|(client, _)| *client == name);
        let address = if let Some((_, field)) = client {
            base_address(code, open, field)
        } else if is_request(&name) {
            requested(code, open)
        } else if is_xhr {
            // `xhr.open("GET", url)` asks for something, `window.open(url)` shows a page.
            if verb(code, code.next(open + 1)).is_none() {
                continue;
            }
            requested(code, open)
        } else if is_on_a_client(&name) {
            // `client.get(id)` may be anything, so only a whole address tells of a request.
            match requested(code, open) {
                Address::NotShown => continue,
                shown => shown,
            }
        } else {
            continue;
        };
        let at = CodeSpot::new(path, code.line(open));
        let shown = match address {
            Address::Own if is_xhr && !python => {
                map.gap(Gap {
                    service: services.of(path),
                    part_kind: Some(PartKind::Endpoint),
                    at: Some(at),
                    ..Gap::new(NotDeterminedReason::ActionNotShown)
                });
                continue;
            }
            Address::Own => continue,
            Address::Host(host) => outside::named_by(&host),
            Address::NotShown => None,
        };
        if let Some(name) = shown {
            if python {
                outside::part(&name, at, services.of(path), map);
            } else {
                map.hosts.push((name, at));
            }
        } else if python || is_xhr {
            map.gap(Gap {
                service: services.of(path),
                part_kind: Some(PartKind::OutsideService),
                at: Some(at),
                ..Gap::new(NotDeterminedReason::AddressBuiltAtRunTime)
            });
        }
    }
}

fn is_request(name: &str) -> bool {
    let name = ["window.", "globalThis.", "self."]
        .iter()
        .find_map(|object| name.strip_prefix(object))
        .unwrap_or(name);
    FUNCTIONS.contains(&name)
        || name.rsplit_once('.').is_some_and(|(library, method)| {
            LIBRARIES.contains(&library) && METHODS.contains(&method)
        })
}

/// A method of requests on something of any name: `session.get(`.
fn is_on_a_client(name: &str) -> bool {
    let method = name.rsplit_once('.').map(|(_, method)| method);
    method.is_some_and(|m| METHODS.contains(&m))
}

/// The address in the arguments that open at `open`: the first one, the one after the verb or the
/// field `url`.
fn requested(code: &CodeText, open: usize) -> Address {
    let at = code.next(open + 1);
    if code.chars.get(at) == Some(&'{') {
        return base_address(code, open, "url");
    }
    if let Some(verb) = verb(code, at) {
        let comma = code.next(at + verb.len() + 2);
        return address(code, code.next(comma + 1));
    }
    address(code, at)
}

/// The verb in quotes at `at`, in capitals or not.
fn verb(code: &CodeText, at: usize) -> Option<&'static str> {
    let is_it = |verb: &&&str| {
        let mut signs = code.chars.iter().skip(at + 1);
        let same = |c: char| signs.next().is_some_and(|s| s.eq_ignore_ascii_case(&c));
        verb.chars().all(same) && matches!(signs.next(), Some('"' | '\'' | '`'))
    };
    let is_text = code.quoted.get(at) == Some(&true);
    VERBS.iter().find(is_it).copied().filter(|_| is_text)
}

/// The name before the bracket at `open`: `axios.get` in `axios.get<Order>(`.
fn callee(code: &CodeText, open: usize) -> String {
    const LONGEST: usize = 80;
    let mut end = open;
    if end > 0 && code.chars[end - 1] == '>' {
        let mut depth = 0usize;
        for at in (open.saturating_sub(LONGEST)..open).rev() {
            match code.chars[at] {
                '>' => depth += 1,
                '<' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                end = at;
                break;
            }
        }
    }
    let fits = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.');
    let mut start = end;
    while start > 0 && end - start < LONGEST && fits(code.chars[start - 1]) {
        start -= 1;
    }
    // `def fetch(` and `function fetch(` make one.
    let before: String = code.chars[start.saturating_sub(9)..start].iter().collect();
    let word = before.split_whitespace().next_back();
    if before.ends_with(' ') && matches!(word, Some("def" | "function")) {
        return String::new();
    }
    code.chars[start..end].iter().collect()
}

/// The address that the text at `at` gives.
fn address(code: &CodeText, at: usize) -> Address {
    let Some(first) = code.chars.get(at) else {
        return Address::NotShown;
    };
    // `f"https://..."`
    let is_prefix = matches!(first, 'f' | 'r' | 'b') && code.quoted.get(at + 1) == Some(&true);
    let quote = at + usize::from(is_prefix);
    if code.quoted.get(quote) != Some(&true) {
        return Address::NotShown;
    }
    let is_formatted = is_prefix || code.chars[quote] == '`';
    let end = code.chars[quote];
    let text: String = code.chars[quote + 1..]
        .iter()
        .take(400)
        .take_while(|c| **c != end && **c != '\n')
        .collect();
    if text.starts_with('/') {
        return Address::Own;
    }
    let Some((scheme, rest)) = text.split_once("://") else {
        return Address::NotShown;
    };
    if !matches!(scheme, "http" | "https" | "ws" | "wss") {
        return Address::NotShown;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // `https://shop.${region}` goes on after what is shown.
    let is_open = is_formatted && host.contains(['{', '$']);
    // So does `"https://shop." + region`, unless the text itself ends the host.
    let ends_here = host.len() < rest.len() || {
        let after = code.next(quote + 1 + text.chars().count() + 1);
        matches!(
            code.chars.get(after),
            None | Some(',' | ')' | '}' | ']' | ';')
        )
    };
    if host.is_empty() || is_open || !ends_here {
        return Address::NotShown;
    }
    if is_near(host) {
        return Address::Own;
    }
    Address::Host(host.to_string())
}

/// Whether a host stands on the same machine or in the same network: `localhost:3000`,
/// `http://api:8000` of a compose file. What answers there is no outside service.
pub(super) fn is_near(host: &str) -> bool {
    let host = host.rsplit('@').next().unwrap_or(host).to_ascii_lowercase();
    let name = host.split(':').next().unwrap_or(&host);
    let ends = [".localhost", ".local", ".internal"];
    host.starts_with('[')
        || !name.contains('.')
        || name.starts_with("127.")
        || name == "0.0.0.0"
        || ends.iter().any(|end| name.ends_with(end))
}

/// The address in the settings of a client. One with none there takes it at each request, so what it
/// talks to is not shown.
fn base_address(code: &CodeText, open: usize, field: &str) -> Address {
    const LONGEST: usize = 2_000;
    let mut depth = 0usize;
    for at in (open..code.chars.len()).take(LONGEST) {
        if code.quoted[at] {
            continue;
        }
        match code.chars[at] {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {
                let before = code.chars[at - 1];
                let is_name = before.is_alphanumeric() || matches!(before, '_' | '$' | '.');
                let is_field = !is_name
                    && field
                        .chars()
                        .enumerate()
                        .all(|(i, c)| code.chars.get(at + i) == Some(&c) && !code.quoted[at + i]);
                let after = code.next(at + field.chars().count());
                if is_field && matches!(code.chars.get(after), Some(':' | '=')) {
                    return address(code, code.next(after + 1));
                }
            }
        }
    }
    Address::NotShown
}

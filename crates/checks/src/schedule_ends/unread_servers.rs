//! Servers that stand in the same app and are not read. Each may answer the address of a
//! schedule, so nothing is called missing while one is there.

use super::form::{Open, Why};
use super::frameworks::Known;
use crate::client_server::server::others;
use crate::client_server::server::packages::{below, within, Packages};
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::syntax::is_ecma;
use crate::client_server::Place;
use crate::model_calls::skipped;

/// What a Python file imports when it answers requests. `client_server` knows only some of them.
const PYTHON: [&str; 13] = [
    "aiohttp",
    "bottle",
    "connexion",
    "django",
    "falcon",
    "fastapi",
    "flask",
    "http.server",
    "litestar",
    "quart",
    "robyn",
    "sanic",
    "starlette",
];

/// The unread servers of the app in `folder`. `apps` are the folders of the servers that are
/// read: what lies in one of them below `folder` is deployed apart from it. `known` is the one that
/// [`super::frameworks`] has read by the places of its files.
pub(super) fn read(
    files: &[(String, String)],
    folder: &str,
    apps: &[&str],
    known: Option<Known>,
) -> Vec<Open> {
    let own: Vec<(String, String)> = files
        .iter()
        .filter(|(path, _)| {
            !skipped(path)
                && !apps
                    .iter()
                    .any(|a| *a != folder && within(a, folder) && within(path, a))
        })
        // From here on the folder of the app is the top.
        .filter_map(|(path, text)| Some((below(path, folder)?.to_string(), text.clone())))
        .collect();
    let mut found = Vec::new();
    let mut add = |below: Pattern, file: &str| {
        let place = if folder.is_empty() {
            Place::top(file)
        } else {
            Place::top(&format!("{folder}/{file}"))
        };
        found.push(Open {
            below,
            except: Vec::new(),
            why: Why::OtherServer,
            place: Some(place),
        });
    };
    for server in others::read(&own, &Packages::read(&own), skipped) {
        if known.is_none_or(|k| k.name() != server.name) {
            add(Pattern::default(), &server.file);
        }
    }
    for (path, text) in &own {
        let ending = path.rsplit('.').next().unwrap_or_default();
        // The host runs each file in `api` as a function of its own.
        let is_function = path.starts_with("api/")
            && matches!(
                ending,
                "ts" | "js" | "mts" | "mjs" | "cjs" | "py" | "go" | "rb" | "rs" | "php"
            );
        if is_function && known == Some(Known::Functions) && is_ecma(path) {
            continue;
        } else if is_function {
            add(Pattern(vec![Part::Text("api".to_string())]), path);
        } else if ending == "py" && answers_requests(text) {
            add(Pattern::default(), path);
        }
    }
    found
}

fn answers_requests(text: &str) -> bool {
    text.lines().any(|line| {
        let mut words = line.split_whitespace();
        let is_import = matches!(words.next(), Some("from" | "import"));
        let module = words.next().unwrap_or_default().trim_end_matches(',');
        is_import
            && PYTHON.iter().any(|name| {
                module
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            })
    })
}

//! Supabase edge functions: each folder of `supabase/functions` is one address.
//!
//! Read 2026-12-22 on https://supabase.com/docs/guides/functions/routing and
//! https://supabase.com/docs/guides/functions/function-configuration: a function answers at its
//! folder's name and everything below it, a folder that starts with `_` is shared code, routes
//! inside a function start with its name, and `entrypoint` in the settings names another file.
//! What follows the name counts as answered unless every route inside is read.

use std::collections::{BTreeMap, HashSet};

use super::handler;
use super::packages::package_name;
use super::pattern::{Part, Pattern};
use super::reply::Style;
use super::routers::{Key, Routers};
use super::{guard, Methods, OpenReason, Opening, Route};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_FOLLOW, MAX_ROUTES};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::Place;
use crate::extract::nesting::toml_guard;
use crate::extract::resolver::{directory_of, normalize_join, without_jsonc};

/// The functions of one Supabase project.
#[derive(Debug)]
pub(crate) struct Functions {
    /// The `supabase` folder.
    pub(crate) folder: String,
    pub(crate) routes: Vec<Route>,
    pub(crate) opens: Vec<Opening>,
    pub(crate) over_limit: usize,
}

/// What the files say about one project.
#[derive(Debug, Default)]
struct Project<'s> {
    /// The file behind each function. A function that is only named has none.
    functions: BTreeMap<String, Option<&'s str>>,
    /// The settings file, when it does not parse.
    unread: Option<&'s str>,
}

const ENTRY: [&str; 5] = [
    "index.ts",
    "index.js",
    "index.tsx",
    "index.jsx",
    "index.mjs",
];

/// Every Supabase project of the repository. Routers a function answers with are added to `used`.
pub(crate) fn read<'s>(
    program: &Program<'s>,
    files: &[(String, String)],
    skipped: impl Fn(&str) -> bool,
    routers: &Routers<'_, 's>,
    used: &mut HashSet<Key<'s>>,
) -> Vec<Functions> {
    projects(files, skipped)
        .into_iter()
        .filter(|(_, p)| !p.functions.is_empty())
        .map(|(folder, project)| {
            let mut found = Functions {
                folder: folder.to_string(),
                routes: Vec::new(),
                opens: Vec::new(),
                over_limit: 0,
            };
            if let Some(path) = project.unread {
                let place = Some(Place::top(path));
                found
                    .opens
                    .push(Opening::new(Pattern::default(), OpenReason::NotRead, place));
            }
            for (name, path) in &project.functions {
                if found.routes.len() >= MAX_ROUTES {
                    found.over_limit += 1;
                    continue;
                }
                let file = path.and_then(|p| program.file_at(p));
                let read = file.filter(|f| program.module(*f).is_some());
                match read {
                    Some(file) => function(program, routers, name, file, &mut found, used),
                    None => found.routes.push(Route::unread_handler(
                        everything(name),
                        Methods::NotShown,
                        Place::top(path.unwrap_or(folder)),
                    )),
                }
            }
            found
        })
        .collect()
}

fn projects<'s>(
    files: &'s [(String, String)],
    skipped: impl Fn(&str) -> bool,
) -> BTreeMap<&'s str, Project<'s>> {
    let mut found: BTreeMap<&str, Project<'_>> = BTreeMap::new();
    for (path, _) in files.iter().filter(|(p, _)| !skipped(p)) {
        let Some((folder, inner)) = in_functions(path) else {
            continue;
        };
        if let Some((name, file)) = inner.split_once('/') {
            if ENTRY.contains(&file) && !name.starts_with('_') {
                let project = found.entry(folder).or_default();
                project.functions.insert(name.to_string(), Some(path));
            }
        }
    }
    for (path, text) in files {
        let folder = directory_of(path);
        let is_project = folder == "supabase" || folder.ends_with("/supabase");
        let is_toml = path.ends_with("/config.toml");
        if !is_project || !(is_toml || path.ends_with("/config.jsonc")) {
            continue;
        }
        let settings: Option<serde_json::Value> = if is_toml {
            toml_guard::from_str(text).ok()
        } else {
            serde_json::from_str(&without_jsonc(text)).ok()
        };
        let project = found.entry(folder).or_default();
        let Some(settings) = settings else {
            project.unread = Some(path);
            continue;
        };
        let named = settings.get("functions").and_then(|f| f.as_object());
        for (name, settings) in named.into_iter().flatten() {
            let entry = settings.get("entrypoint").and_then(|e| e.as_str());
            // `path must be relative to config.toml`.
            let file = entry.map(|e| normalize_join(folder, e)).and_then(|e| {
                files
                    .iter()
                    .find(|(path, _)| *path == e)
                    .map(|(path, _)| path.as_str())
            });
            if entry.is_some() {
                project.functions.insert(name.clone(), file);
            } else {
                project.functions.entry(name.clone()).or_default();
            }
        }
    }
    found
}

/// The `supabase` folder around a file of a function, and the path below `functions`.
fn in_functions(path: &str) -> Option<(&str, &str)> {
    let at = match path.strip_prefix("supabase/functions/") {
        Some(_) => 0,
        None => path.find("/supabase/functions/")? + 1,
    };
    let end = at + "supabase".len();
    Some((path.get(..end)?, path.get(end + "/functions/".len()..)?))
}

/// The name of the function and everything below it.
fn everything(name: &str) -> Pattern {
    Pattern(vec![Part::Text(name.to_string()), Part::ManyOrNone])
}

fn function<'s>(
    program: &Program<'s>,
    routers: &Routers<'_, 's>,
    name: &str,
    file: FileId,
    found: &mut Functions,
    used: &mut HashSet<Key<'s>>,
) {
    let all_served = served(program, file);
    let served = all_served
        .first()
        .copied()
        .flatten()
        .map(|s| inside_wrapper(program, s));
    let app = served.and_then(|s| fetch_of(program, s));
    // A handler beside the app, or a second one, may answer more than the app does.
    let answers_more = all_served.len() > 1 || !all_served.is_empty() && app.is_none();
    let mut apps = routers.apps_in(file);
    apps.extend(app);
    let mut any = false;
    for app in apps {
        let Some(server) = routers.inside(app, used) else {
            continue;
        };
        any = true;
        found.over_limit += server.over_limit;
        for route in server.routes {
            match below(name, &route.pattern) {
                Some(pattern) => found.routes.push(Route { pattern, ..route }),
                // It is not reached at this address, unless the code changes the address first.
                None => found.opens.push(Opening::new(
                    Pattern(vec![Part::Text(name.to_string())]),
                    OpenReason::NotRead,
                    Some(route.place),
                )),
            }
        }
        for opening in server.opens {
            let below = below(name, &opening.below)
                .unwrap_or_else(|| Pattern(vec![Part::Text(name.to_string())]));
            found.opens.push(Opening { below, ..opening });
        }
    }
    if any {
        if answers_more {
            found.opens.push(Opening::new(
                Pattern(vec![Part::Text(name.to_string())]),
                OpenReason::NotRead,
                Some(Place::top(program.path(file))),
            ));
        }
        return;
    }
    let route = match served {
        Some(handler) => {
            let (needs, gives) = handler::fields(program, handler, Style::Web, &[]);
            let plain = match program.value(handler) {
                Value::Code(f) if is_function(program.kind(f)) => Some(f),
                _ => None,
            };
            Route {
                pattern: everything(name),
                methods: match plain.map(|f| guard::methods(program, f, Style::Web)) {
                    // The request a browser sends ahead is always fine.
                    Some(Methods::Of(mut all)) => {
                        all.insert("OPTIONS".to_string());
                        Methods::Of(all)
                    }
                    Some(methods) => methods,
                    None => Methods::NotShown,
                },
                place: Place::of(program, plain.unwrap_or(handler)),
                needs,
                gives,
            }
        }
        None => Route {
            pattern: everything(name),
            methods: Methods::NotShown,
            place: Place::top(program.path(file)),
            needs: Fields::not_shown(),
            gives: Fields::not_shown(),
        },
    };
    found.routes.push(route);
}

/// What a function answers with: `Deno.serve(handler)`, `serve(handler)` of the standard library
/// or `export default { fetch }`. One entry for each, `None` where the handler is not shown.
fn served(program: &Program<'_>, file: FileId) -> Vec<Option<At>> {
    let Some(module) = program.module(file) else {
        return vec![None];
    };
    let mut found = Vec::new();
    for node in &module.calls {
        let Some(callee) = module.tree.child(*node, "function") else {
            continue;
        };
        let is_serve = match program.value(At { file, node: callee }) {
            Value::Global(path) => path == ["Deno", "serve"],
            Value::Outside(o) => o.path == ["serve"],
            _ => false,
        };
        if is_serve {
            found.push(given_to_serve(program, file, &module.arguments(*node)));
        }
    }
    if !found.is_empty() {
        return found;
    }
    match program.exported(file, "default") {
        Value::Code(object) if program.kind(object) == "object" => {
            vec![match setting(program, object, "fetch") {
                Slot::Code(at) => Some(at),
                _ => None,
            }]
        }
        // `export default app`.
        Value::Code(at) => vec![Some(at)],
        Value::Absent => Vec::new(),
        _ => vec![None],
    }
}

/// The handler in `Deno.serve({ port }, handler)` and `Deno.serve({ handler })`.
fn given_to_serve(program: &Program<'_>, file: FileId, given: &[NodeId]) -> Option<At> {
    let first = At {
        file,
        node: *given.first()?,
    };
    let is_object = matches!(program.value(first), Value::Code(o) if program.kind(o) == "object");
    match (is_object, given.get(1)) {
        (false, _) => Some(first),
        (true, Some(second)) => Some(At {
            file,
            node: *second,
        }),
        (true, None) => match setting(program, first, "handler") {
            Slot::Code(at) => Some(at),
            _ => None,
        },
    }
}

/// The handler inside `withSupabase({ auth: "user" }, handler)`. It checks who asks and refuses no
/// method (read 2026-12-22 on https://github.com/supabase/server).
fn inside_wrapper(program: &Program<'_>, served: At) -> At {
    let mut at = served;
    for _ in 0..MAX_FOLLOW {
        let Value::Code(call) = program.value(at) else {
            break;
        };
        let Some(module) = program.module(call.file) else {
            break;
        };
        let file = call.file;
        let callee = module.tree.child(call.node, "function");
        let is_wrapper = callee.is_some_and(|node| {
            matches!(program.value(At { file, node }), Value::Outside(o)
                if package_name(o.specifier) == "@supabase/server"
                    && o.path.last() == Some(&"withSupabase"))
        });
        match module.arguments(call.node).get(1) {
            Some(node) if is_wrapper => at = At { file, node: *node },
            _ => break,
        }
    }
    at
}

/// The app behind `app.fetch`, `(req) => app.fetch(req)` and `app` itself.
fn fetch_of(program: &Program<'_>, served: At) -> Option<At> {
    let module = program.module(served.file)?;
    let tree = &module.tree;
    let here = |node| At {
        file: served.file,
        node,
    };
    let node = module.bare(served.node);
    match tree.kind(node) {
        "member_expression" => {
            let is_fetch = tree
                .child(node, "property")
                .is_some_and(|p| tree.text(p) == "fetch");
            return tree.child(node, "object").filter(|_| is_fetch).map(here);
        }
        "identifier" | "new_expression" => {
            let is_hono = |at: At| {
                let made = program.module(at.file)?;
                let constructor = made.tree.child(at.node, "constructor")?;
                let file = at.file;
                match program.value(At {
                    file,
                    node: constructor,
                }) {
                    Value::Outside(o) => (package_name(o.specifier) == "hono").then_some(at),
                    _ => None,
                }
            };
            if let Value::Code(made) = program.value(here(node)) {
                if program.kind(made) == "new_expression" {
                    return is_hono(made);
                }
            }
        }
        _ => {}
    }
    let Value::Code(function) = program.value(here(node)) else {
        return None;
    };
    if !is_function(program.kind(function)) {
        return None;
    }
    // Only when the request goes on as it came: `app.fetch(new Request(...))` is another address.
    let module = program.module(function.file)?;
    let tree = &module.tree;
    let parameter = tree
        .child(function.node, "parameters")
        .and_then(|list| tree.children(list).next())
        .map(|p| tree.child(p, "pattern").unwrap_or(p))
        .or_else(|| tree.child(function.node, "parameter"))?;
    let returns = program.returns(function);
    let [only] = returns.as_slice() else {
        return None;
    };
    let call = At {
        file: only.file,
        node: module.bare(only.node),
    };
    let (object, member) = member_call(program, call)?;
    let given = module.arguments(call.node);
    let same = given
        .first()
        .is_some_and(|g| tree.text(*g) == tree.text(parameter));
    (member == "fetch" && same).then_some(object)
}

/// The part of a route inside a function that a request for the function can reach.
fn below(name: &str, pattern: &Pattern) -> Option<Pattern> {
    let own = || Part::Text(name.to_string());
    let (first, rest) = pattern.0.split_first()?;
    match first {
        Part::Text(text) if text == name => Some(pattern.clone()),
        Part::Text(_) => None,
        Part::One | Part::Optional => {
            let mut parts = vec![own()];
            parts.extend(rest.iter().cloned());
            Some(Pattern(parts))
        }
        Part::Many | Part::ManyOrNone => {
            let mut parts = vec![own(), Part::ManyOrNone];
            parts.extend(rest.iter().cloned());
            Some(Pattern(parts))
        }
    }
}

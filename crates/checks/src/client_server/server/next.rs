//! Next.js: route handlers in `app/`, API routes in `pages/api/`, and what the settings and
//! `middleware.ts` or `proxy.ts` add to them.

use std::collections::{BTreeSet, HashSet};

use super::handler;
use super::middleware::known::{is_quiet_plugin, package_behind};
use super::packages::{below, within, Packages};
use super::pattern::{Part, Pattern};
use super::reply::Style;
use super::routers::{Key, Routers};
use super::{guard, BasePath, Methods, OpenReason, Opening, Rewrite, Route};
use crate::client_server::app::slot::{slot, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_FOLLOW, MAX_ROUTES};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, FileId, Program, Unread, Value};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;
use crate::extract::resolver::directory_of;

const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// One Next.js app.
#[derive(Debug)]
pub(crate) struct NextApp {
    pub(crate) folder: String,
    pub(crate) routes: Vec<Route>,
    pub(crate) opens: Vec<Opening>,
    pub(crate) rewrites: Vec<Rewrite>,
    pub(crate) base_path: BasePath,
    pub(crate) over_limit: usize,
}

/// Every Next.js app of the repository. Routers that a route file hands over to are added to
/// `used`.
pub(crate) fn read<'s>(
    program: &Program<'s>,
    unread: &Unread,
    packages: &Packages,
    routers: &Routers<'_, 's>,
    used: &mut HashSet<Key<'s>>,
) -> Vec<NextApp> {
    let mut folders: BTreeSet<String> = packages
        .all()
        .iter()
        .filter(|p| p.uses.contains("next"))
        .map(|p| p.folder.clone())
        .collect();
    let mut files: Vec<(Option<FileId>, &str)> = Vec::new();
    let read = program.files().map(|(id, _)| (Some(id), program.path(id)));
    // A route file that is not read has an address all the same.
    let not_read = unread
        .keys()
        .filter(|p| program.file_at(p).and_then(|f| program.module(f)).is_none())
        .map(|p| (None, p.as_str()));
    for (id, path) in read.chain(not_read) {
        files.push((id, path));
        if is_named(path, "next.config") {
            folders.insert(directory_of(path).to_string());
        }
    }
    let mut apps: Vec<NextApp> = folders
        .iter()
        .map(|folder| settings(program, folder))
        .collect();
    for (file, path) in files {
        // The deepest app around the file.
        let Some(app) = apps
            .iter_mut()
            .filter(|a| within(path, &a.folder))
            .max_by_key(|a| a.folder.len())
        else {
            continue;
        };
        let Some(inner) = below(path, &app.folder) else {
            continue;
        };
        let inner = inner.strip_prefix("src/").unwrap_or(inner);
        if app.routes.len() >= MAX_ROUTES {
            app.over_limit += 1;
        } else if let Some(folder) = inner
            .strip_prefix("app/")
            .filter(|p| is_named(p, "route"))
            .map(directory_of)
        {
            match (folder_pattern(folder), file) {
                (Some(pattern), Some(file)) => {
                    route_file(program, routers, file, pattern, app, used);
                }
                (Some(pattern), None) => app.routes.push(Route::unread_handler(
                    pattern,
                    Methods::NotShown,
                    Place::top(path),
                )),
                (None, _) => {}
            }
        } else if let Some(stem) = in_pages(inner) {
            match (folder_pattern(stem), file) {
                (Some(pattern), Some(file)) => api_file(program, file, pattern, app),
                (Some(pattern), None) => app.routes.push(Route::unread_handler(
                    pattern,
                    Methods::NotShown,
                    Place::top(path),
                )),
                (None, _) => {}
            }
        } else if !inner.contains('/') && stands_in_front(inner) {
            if let Some(file) = file {
                super::in_front::read(program, file, app);
            }
        }
    }
    apps.retain(|a| !a.routes.is_empty() || !a.opens.is_empty() || !a.rewrites.is_empty());
    apps
}

/// The address of `pages/api/orders.ts`, `pages/api/orders/index.ts` or `pages/api.ts`.
fn in_pages(path: &str) -> Option<&str> {
    let inner = path.strip_prefix("pages/")?;
    if is_named(inner, "api") && !inner.contains('/') {
        return Some("api");
    }
    let stem = inner.rsplit_once('.').map_or(inner, |(stem, _)| stem);
    // `reindex` is a name of its own.
    stem.starts_with("api/")
        .then(|| stem.strip_suffix("/index").unwrap_or(stem))
}

/// Whether the file at `path` is `name` with an ending of JavaScript or TypeScript.
pub(crate) fn is_named(path: &str, name: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_prefix(name).is_some_and(|ending| {
        matches!(
            ending,
            ".ts" | ".tsx" | ".js" | ".jsx" | ".mjs" | ".cjs" | ".mts" | ".cts"
        )
    })
}

/// Whether a file changes requests before a route gets them.
pub(crate) fn stands_in_front(path: &str) -> bool {
    is_named(path, "middleware") || is_named(path, "proxy")
}

/// The address a folder stands for, or `None` for a private one.
fn folder_pattern(folder: &str) -> Option<Pattern> {
    let mut parts = Vec::new();
    for segment in folder.split('/').filter(|s| !s.is_empty()) {
        if segment.starts_with('@') || (segment.starts_with('(') && segment.ends_with(')')) {
            continue;
        }
        if segment.starts_with('_') {
            return None;
        }
        parts.push(if segment.starts_with("[[...") {
            Part::ManyOrNone
        } else if segment.starts_with("[...") {
            Part::Many
        } else if segment.starts_with('[') {
            Part::One
        } else {
            Part::Text(segment.replace("%5F", "_"))
        });
    }
    Some(Pattern(parts))
}

/// `app/api/orders/route.ts`.
fn route_file<'s>(
    program: &Program<'s>,
    routers: &Routers<'_, 's>,
    file: FileId,
    pattern: Pattern,
    app: &mut NextApp,
    used: &mut HashSet<Key<'s>>,
) {
    let Some(module) = program.module(file) else {
        return;
    };
    let root = At {
        file,
        node: module.tree.root(),
    };
    let mut exported: Vec<&'s str> = module
        .exports
        .keys()
        .copied()
        .filter(|n| METHODS.contains(n))
        .collect();
    exported.sort_unstable();
    if module.tree.damaged() {
        // A method may stand in the part that is not read.
        app.routes.push(Route::unread_handler(
            pattern,
            Methods::NotShown,
            Place::top(program.path(file)),
        ));
        return;
    }
    let mut inside = None;
    for method in &exported {
        if let Some(app) = handed_over(program, program.exported(file, method)) {
            inside = Some(app);
        }
    }
    // `export const GET = handle(app)`: the Hono app has the whole address.
    if let Some(server) = inside.and_then(|a| routers.inside(a, used)) {
        let answers: BTreeSet<String> = exported.iter().map(|m| (*m).to_string()).collect();
        for mut route in server.routes {
            route.methods = match route.methods {
                Methods::Any => Methods::Of(answers.clone()),
                Methods::Of(own) => Methods::Of(own.intersection(&answers).cloned().collect()),
                Methods::NotShown => Methods::NotShown,
            };
            app.routes.push(route);
        }
        app.opens.extend(server.opens);
        app.over_limit += server.over_limit;
        return;
    }
    if !module.star_exports.is_empty() {
        app.routes.push(Route::unread_handler(
            pattern,
            Methods::NotShown,
            Place::top(program.path(file)),
        ));
        return;
    }
    // `module.exports = make()`: the file is a route, and the code does not show its methods.
    if exported.is_empty() {
        app.routes.push(Route::unread_handler(
            pattern,
            Methods::NotShown,
            Place::top(program.path(file)),
        ));
        return;
    }
    for method in exported {
        let value = program.exported(file, method);
        let (at, needs, gives) = match value {
            Value::Code(at) => {
                let (needs, gives) = handler::fields(program, at, Style::Web, &[]);
                (at, needs, gives)
            }
            _ => (root, Fields::not_shown(), Fields::not_shown()),
        };
        // A handler from another file is still answered here.
        let place = if at.file == file && at != root {
            Place::of(program, at)
        } else {
            Place::top(program.path(file))
        };
        app.routes.push(Route {
            pattern: pattern.clone(),
            methods: Methods::of([method]),
            place,
            needs,
            gives,
        });
    }
}

/// The app in `handle(app)` of `hono/vercel`.
fn handed_over(program: &Program<'_>, value: Value<'_>) -> Option<At> {
    let Value::Code(call) = value else {
        return None;
    };
    let module = program.module(call.file)?;
    let function = module.tree.child(call.node, "function")?;
    let is_handle = matches!(
        program.value(At { file: call.file, node: function }),
        Value::Outside(o) if o.specifier == "hono/vercel"
    );
    let first = module.arguments(call.node).first().copied()?;
    is_handle.then_some(At {
        file: call.file,
        node: first,
    })
}

/// `pages/api/orders.ts`: one function for every method.
fn api_file(program: &Program<'_>, file: FileId, pattern: Pattern, app: &mut NextApp) {
    let place = Place::top(program.path(file));
    let handler = match program.exported(file, "default") {
        Value::Code(at) => at,
        _ => {
            app.routes
                .push(Route::unread_handler(pattern, Methods::NotShown, place));
            return;
        }
    };
    let (needs, gives) = handler::fields(program, handler, Style::Express, &[]);
    let is_plain = is_function(program.kind(handler));
    app.routes.push(Route {
        pattern,
        // A wrapper may refuse methods as well.
        methods: if is_plain {
            guard::methods(program, handler)
        } else {
            Methods::NotShown
        },
        place: if is_plain && handler.file == file {
            Place::of(program, handler)
        } else {
            place
        },
        needs,
        gives,
    });
}

/// What `next.config` says about addresses.
fn settings(program: &Program<'_>, folder: &str) -> NextApp {
    let mut app = NextApp {
        folder: folder.to_string(),
        routes: Vec::new(),
        opens: Vec::new(),
        rewrites: Vec::new(),
        base_path: BasePath::None,
        over_limit: 0,
    };
    let file = program.files().map(|(id, _)| id).find(|id| {
        let path = program.path(*id);
        directory_of(path) == folder && is_named(path, "next.config")
    });
    let Some(file) = file else {
        return app;
    };
    let everything = |why| {
        Opening::new(
            Pattern::default(),
            why,
            Some(Place::top(program.path(file))),
        )
    };
    let Some(config) = object_of(program, program.exported(file, "default"), MAX_FOLLOW) else {
        app.opens.push(everything(OpenReason::Rewrites));
        app.base_path = BasePath::NotShown;
        return app;
    };
    app.base_path = match slot(program, config, "basePath") {
        Slot::Absent => BasePath::None,
        Slot::Code(at) => match Reader::new(program).read(at).as_slice() {
            [only] => match plain(only) {
                Some(text) if text.is_empty() => BasePath::None,
                Some(text) => BasePath::Known(text),
                None => BasePath::NotShown,
            },
            _ => BasePath::NotShown,
        },
        _ => BasePath::NotShown,
    };
    if !matches!(slot(program, config, "pageExtensions"), Slot::Absent) {
        app.opens.push(Opening::new(
            Pattern(vec![Part::Text("api".to_string())]),
            OpenReason::NotRead,
            Some(Place::top(program.path(file))),
        ));
    }
    // A redirect makes an address work as a rewrite does: the browser asks for the other one.
    for key in ["rewrites", "redirects"] {
        // `...(demo ? { basePath } : {})` beside the other keys never names a rewrite.
        if matches!(slot(program, config, key), Slot::Absent) {
            continue;
        }
        let read = match program.member_of(Value::Code(config), key) {
            Value::Code(function) if is_function(program.kind(function)) => {
                let returns = program.returns(function);
                !returns.is_empty()
                    && returns
                        .iter()
                        .all(|r| rewrites(program, *r, &mut app.rewrites, MAX_FOLLOW))
            }
            _ => false,
        };
        if !read {
            app.opens.push(everything(OpenReason::Rewrites));
        }
    }
    app
}

/// The settings object itself, out of `withPlugin(config)` and `() => config`. A plugin that is
/// not known may change any of the settings, so what it gives back is not shown.
pub(crate) fn object_of(program: &Program<'_>, value: Value<'_>, left: usize) -> Option<At> {
    let left = left.checked_sub(1)?;
    let Value::Code(at) = value else {
        return None;
    };
    match program.kind(at) {
        "object" => Some(at),
        "call_expression" => {
            let module = program.module(at.file)?;
            package_behind(program, at).filter(|o| is_quiet_plugin(o.specifier))?;
            module.arguments(at.node).into_iter().find_map(|node| {
                object_of(
                    program,
                    program.value(At {
                        file: at.file,
                        node,
                    }),
                    left,
                )
            })
        }
        kind if is_function(kind) => match program.returns(at).as_slice() {
            [only] => object_of(program, program.value(*only), left),
            _ => None,
        },
        _ => None,
    }
}

/// Read a list of rewrites, or the object with three lists. False when a part is not shown.
fn rewrites(program: &Program<'_>, at: At, out: &mut Vec<Rewrite>, left: usize) -> bool {
    let (Some(left), Value::Code(value)) = (left.checked_sub(1), program.value(at)) else {
        return false;
    };
    let Some(module) = program.module(value.file) else {
        return false;
    };
    let tree = &module.tree;
    let here = |node| At {
        file: value.file,
        node,
    };
    match tree.kind(value.node) {
        "array" => tree.children(value.node).all(|item| {
            if tree.is(item, "spread_element") {
                return tree
                    .children(item)
                    .next()
                    .is_some_and(|inner| rewrites(program, here(inner), out, left));
            }
            let Value::Code(entry) = program.value(here(item)) else {
                return false;
            };
            if program.kind(entry) != "object" {
                return false;
            }
            let read = |key| match slot(program, entry, key) {
                Slot::Code(at) => match Reader::new(program).read(at).as_slice() {
                    [only] => Some(only.clone()),
                    _ => None,
                },
                _ => None,
            };
            let Some(source) = read("source").and_then(|t| plain(&t)) else {
                return false;
            };
            let has = |key| !matches!(slot(program, entry, key), Slot::Absent);
            out.push(Rewrite {
                source,
                // `${API_URL}/:path*`: where it goes is outside the code.
                destination: read("destination")
                    .map(|t| crate::client_server::address::Address::read(&t).base)
                    .and_then(|base| super::Destination::of(&base))
                    .map(
                        |to| match (to, read("destination").and_then(|t| plain(&t))) {
                            (super::Destination::Inside(_), Some(path)) => {
                                super::Destination::Inside(path)
                            }
                            (super::Destination::Inside(_), None) => super::Destination::NotShown,
                            (to, _) => to,
                        },
                    )
                    .unwrap_or(super::Destination::NotShown),
                conditional: has("has") || has("missing"),
                place: Place::of(program, entry),
            });
            true
        }),
        "object" => ["beforeFiles", "afterFiles", "fallback"].iter().all(|key| {
            match slot(program, value, key) {
                Slot::Absent => true,
                Slot::Code(at) => rewrites(program, at, out, left),
                _ => false,
            }
        }),
        _ => false,
    }
}

//! Where a source file runs: in the browser, on a server, in an edge function or as a queue
//! worker. Answers with the AI map's own types ([`Fact`] of [`Runtime`]), so the map's
//! call-context extractor (#786) fills `CallContext::runtime` from the same decision the browser
//! rule (#371) reports on.
//!
//! # JavaScript and TypeScript: the decision, in order (#371, #786)
//!
//! Every path rule below that depends on what a package holds is read inside the file's
//! **package**: the folder of the nearest `package.json` above it, or the repository root when
//! there is none ([`Package`]). In a monorepo, what one package holds never changes how a sibling
//! package's files read (#807's request on #786).
//!
//! 1. **The file's directive.** `"use server"` is server code and `"use client"` is browser code,
//!    wherever the file sits.
//! 2. **A queue worker.** A file that starts a BullMQ worker (`new Worker(...)` with `bullmq`
//!    imported) runs as a worker. A Node worker thread is not a queue worker. A file that names
//!    both but that the highlighter cannot read within the run's highlight budget (#1023) is
//!    decided by a server path only: a browser path, or none, leaves it not determined, with
//!    that reason, since a worker misread as browser code would make its calls Defects.
//! 3. **Server paths.** A Supabase or Netlify function folder is an edge function. `pages/api/`,
//!    `app/api/`, a route handler file (`route.ts` under `app/`), any `server/` folder, a top-level
//!    `api/` folder and a `*.server.*` file are server code.
//! 4. **Browser paths.** `pages/` outside `pages/api/` is browser code. So is `src/components/`
//!    in a package with no app router. In a package with an app router (any `app/**/page.*` or
//!    `app/**/layout.*` in that package), a `src/components/` file without `"use client"` is a
//!    server component unless a client component imports it, so its path decides nothing there.
//!    In a single-page app package (Vite or Create React App in `dependencies` or
//!    `devDependencies`, the tool's HTML entry and no server framework, see [`Package`]), every
//!    file under the package's `src/` is browser code. A package an app router package depends
//!    on by name (a workspace component package) is read like an app router package: neither its
//!    `src/components/` nor its `src/` is browser code by path.
//! 5. **Imports.** A file the steps above leave open is settled by its importers, repeated until
//!    nothing changes. Imported only by browser code, it is browser code. Imported only by code
//!    of one other runtime, it runs there. Imported only by server-side code of several runtimes,
//!    it is server code. Imported by both browser and server-side code, it stays not determined,
//!    with that reason. Imports from test files do not count.
//! 6. Anything else is not determined, with the reason.
//!
//! An `app/` file without `"use client"` is not decided by its path: the app router makes it a
//! server component unless a client component imports it, which step 5 settles.
//!
//! Importing a model SDK never makes a file browser code: a server-only client library in a
//! shared file says nothing about where the file runs.
//!
//! # Python
//!
//! Python runs on the product owner's side: a file that defines a Celery task or a Dramatiq actor
//! runs as a worker, any other file is server code. Two cases are not determined: a file that
//! imports Pyodide, PyScript or Brython's `browser` module (Python in the browser), and a file
//! the highlighter cannot read.

mod packages;
mod worker;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};

use super::JS_TS_GLOBS;
use crate::ai_app::inventory::{Fact, Reason, Runtime};
use crate::arch_checker::matches_any_glob;
use crate::extract::highlight_budget::HighlightBudget;
use crate::extract::paths::is_test_path;
use crate::extract::resolver::build_import_graph;

pub use packages::{decision_paths_above, Package};

/// Why a file's runtime is not determined, when nothing more specific applies.
pub const NOT_SHOWN: &str =
    "the path, the directives and the imports do not show whether this file runs in the browser";

/// Why a `src/components/` file in an app router package is not determined.
pub const APP_ROUTER_COMPONENT: &str = "this file's package has an app router, so a \
     src/components/ file without \"use client\" is a server component unless a client \
     component imports it, and the imports do not show which";

/// Why a `src/components/` file of a package an app router package depends on is not
/// determined.
pub const APP_ROUTER_DEPENDENCY: &str = "an app router package depends on this file's package, \
     so a src/components/ file without \"use client\" is a server component unless a client \
     component imports it, and the imports do not show which";

/// Why a file imported from both sides is not determined.
pub const BOTH_SIDES: &str = "the file is imported by both browser code and server code, so it \
     may run on both sides";

/// Why a Python file that imports Pyodide or PyScript is not determined.
pub const PYTHON_IN_BROWSER: &str = "the file imports Pyodide, PyScript or Brython's browser \
     module, so it may run in the browser; the code does not show which";

/// Why a Python file the highlighter could not read is not determined.
pub const PYTHON_UNREADABLE: &str = "the file could not be read within the highlighter's limits \
     (time, line length and nesting depth), so whether it runs as a worker is not determined";

/// Why a JavaScript or TypeScript file that may start a queue worker, and that the highlighter
/// could not read, is not decided by a browser path (#1023).
pub const JS_WORKER_UNREADABLE: &str = "the file names BullMQ's Worker but could not be read \
     within the highlighter's limits (time, line length and nesting depth), so whether it runs \
     as a queue worker is not determined";

/// The runtime the file's path and leading directive show, before imports are followed, for a
/// file in a package with no app router that is not a single-page app.
pub fn path_runtime(path: &str, content: &str, budget: &HighlightBudget) -> Fact<Runtime> {
    path_runtime_in(path, content, &Package::plain(""), budget)
}

/// [`path_runtime`] for a file of `package`: an app router there means `src/components/` is
/// not browser code by its path, and a single-page app makes all of `src/` browser code.
pub fn path_runtime_in(
    path: &str,
    content: &str,
    package: &Package,
    budget: &HighlightBudget,
) -> Fact<Runtime> {
    match leading_directive(content) {
        Some("use server") => return Fact::determined(Runtime::Server),
        Some("use client") => return Fact::determined(Runtime::Browser),
        _ => {}
    }
    // `None`: it may start a worker but could not be read; only a server path decides it then.
    let worker = worker::starts_js_queue_worker(path, content, budget);
    if worker == Some(true) {
        return Fact::determined(Runtime::Worker);
    }
    let unread_worker = worker.is_none();
    let lower = path.to_ascii_lowercase();
    let mut dirs: Vec<&str> = lower.split('/').collect();
    let file = dirs.pop().unwrap_or_default();
    let stem = file.split('.').next().unwrap_or_default();
    let pair = |a: &str, b: &str| dirs.windows(2).any(|w| w[0] == a && w[1] == b);
    if pair("supabase", "functions") || pair("netlify", "functions") {
        return Fact::determined(Runtime::EdgeFunction);
    }
    let server = pair("pages", "api")
        || pair("app", "api")
        || (stem == "route" && dirs.contains(&"app"))
        || dirs.contains(&"server")
        || dirs.first() == Some(&"api")
        || file.contains(".server.");
    if server {
        return Fact::determined(Runtime::Server);
    }
    let components = pair("src", "components");
    // A package an app router package depends on may hold server components: neither its
    // components folder nor its src/ is browser code by path.
    let open_by_path = package.app_router || package.app_router_dependency;
    let browser = dirs.contains(&"pages")
        || (!open_by_path && components)
        || (!open_by_path && package.single_page_app && package.in_src(path));
    if unread_worker {
        return because(JS_WORKER_UNREADABLE);
    }
    if browser {
        return Fact::determined(Runtime::Browser);
    }
    if package.app_router && components {
        return because(APP_ROUTER_COMPONENT);
    }
    if package.app_router_dependency && components {
        return because(APP_ROUTER_DEPENDENCY);
    }
    not_shown()
}

/// The runtime of a Python file: a worker when it defines a queue task, otherwise server code.
pub fn python_runtime(path: &str, content: &str, budget: &HighlightBudget) -> Fact<Runtime> {
    match worker::python_signals(path, content, budget) {
        None => because(PYTHON_UNREADABLE),
        Some(signals) if signals.in_browser => because(PYTHON_IN_BROWSER),
        Some(signals) if signals.queue_task => Fact::determined(Runtime::Worker),
        Some(_) => Fact::determined(Runtime::Server),
    }
}

/// The runtime of every JavaScript, TypeScript and Python file of a repo, imports followed.
pub struct RepoRuntimes {
    runtimes: BTreeMap<String, Fact<Runtime>>,
}

impl RepoRuntimes {
    /// Decide every JavaScript, TypeScript and Python file in `files`, reading each within
    /// `budget`. The import graph is built only when a JavaScript or TypeScript file is left open
    /// by its path and directive.
    pub fn new(files: &[(String, String)], budget: &HighlightBudget) -> Self {
        let sources: Vec<(String, String)> = files
            .iter()
            .filter(|(path, _)| matches_any_glob(JS_TS_GLOBS, path))
            .cloned()
            .collect();
        let packages = packages::Packages::new(files);
        let mut runtimes: BTreeMap<String, Fact<Runtime>> = sources
            .iter()
            .map(|(path, content)| {
                let package = packages.of(path);
                (
                    path.clone(),
                    path_runtime_in(path, content, package, budget),
                )
            })
            .collect();
        if runtimes.values().any(|r| !r.is_determined()) {
            follow_imports(&sources, &mut runtimes);
        }
        for (path, content) in files {
            if is_python(path) {
                runtimes.insert(path.clone(), python_runtime(path, content, budget));
            }
        }
        RepoRuntimes { runtimes }
    }

    /// The runtime of the file at `path`; not determined for a file this repo does not hold.
    pub fn runtime_of(&self, path: &str) -> Fact<Runtime> {
        self.runtimes.get(path).cloned().unwrap_or_else(not_shown)
    }
}

fn is_python(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".py")
}

/// Step 5: settle an open file from its importers, until nothing changes. A file is settled
/// only when every importer is settled and all are on one side. A file still open with
/// importers on both sides then says so.
fn follow_imports(sources: &[(String, String)], runtimes: &mut BTreeMap<String, Fact<Runtime>>) {
    let mut importers: HashMap<String, Vec<String>> = HashMap::new();
    for edge in build_import_graph(sources) {
        if is_test_path(&edge.from_file) {
            continue;
        }
        let list = importers.entry(edge.to_file).or_default();
        if !list.contains(&edge.from_file) {
            list.push(edge.from_file);
        }
    }
    loop {
        let mut settled: Vec<(String, Runtime)> = Vec::new();
        for (path, runtime) in runtimes.iter() {
            if runtime.is_determined() {
                continue;
            }
            let Some(from) = importers.get(path) else {
                continue;
            };
            let sides: Option<Vec<Runtime>> = from
                .iter()
                .map(|f| runtimes.get(f).and_then(|r| r.value().copied()))
                .collect();
            if let Some(side) = sides.as_deref().and_then(one_side) {
                settled.push((path.clone(), side));
            }
        }
        if settled.is_empty() {
            break;
        }
        for (path, runtime) in settled {
            runtimes.insert(path, Fact::determined(runtime));
        }
    }
    let both: Vec<String> = runtimes
        .iter()
        .filter(|(path, runtime)| {
            !runtime.is_determined() && imported_from_both_sides(path, &importers, runtimes)
        })
        .map(|(path, _)| path.clone())
        .collect();
    for path in both {
        runtimes.insert(path, because(BOTH_SIDES));
    }
}

/// Whether the settled importers of `path` include both browser code and server-side code.
fn imported_from_both_sides(
    path: &str,
    importers: &HashMap<String, Vec<String>>,
    runtimes: &BTreeMap<String, Fact<Runtime>>,
) -> bool {
    let known: Vec<Runtime> = importers
        .get(path)
        .into_iter()
        .flatten()
        .filter_map(|f| runtimes.get(f).and_then(|r| r.value().copied()))
        .collect();
    known.iter().any(|r| !r.is_server_side()) && known.iter().any(|r| r.is_server_side())
}

/// The one runtime a file imported by `sides` runs in, when they agree: all browser, all one
/// server-side runtime, or server code when they are server-side runtimes of more than one kind.
/// `None` when browser and server-side importers are mixed.
fn one_side(sides: &[Runtime]) -> Option<Runtime> {
    let first = *sides.first()?;
    if sides.iter().all(|s| *s == first) {
        return Some(first);
    }
    sides
        .iter()
        .all(|s| s.is_server_side())
        .then_some(Runtime::Server)
}

/// The file's leading directive (`use client`, `use server`): a quoted string that comes before
/// anything but whitespace, comments and a `#!` line.
fn leading_directive(content: &str) -> Option<&str> {
    let mut rest = content.trim_start_matches('\u{feff}');
    if rest.starts_with("#!") {
        rest = rest.split_once('\n').map_or("", |(_, r)| r);
    }
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("//") {
            rest = after.split_once('\n').map_or("", |(_, r)| r);
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, r)| r);
        } else {
            break;
        }
    }
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let body = &rest[1..];
    let end = body.find([quote, '\n'])?;
    (body[end..].starts_with(quote)).then(|| body[..end].trim())
}

fn because(reason: &str) -> Fact<Runtime> {
    Fact::not_determined(Reason::new(reason).expect("the reason is not empty"))
}

fn not_shown() -> Fact<Runtime> {
    because(NOT_SHOWN)
}

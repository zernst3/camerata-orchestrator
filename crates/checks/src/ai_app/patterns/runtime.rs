//! Where a JavaScript or TypeScript file runs: in the browser, on a server or in an edge
//! function. Answers with the AI map's own types ([`Fact`] of [`Runtime`]), so the call-site
//! extractor (#458) fills `CallContext::runtime` from the same decision the browser rule (#371)
//! reports on.
//!
//! # The decision, in order (#371)
//!
//! 1. **The file's directive.** `"use server"` is server code and `"use client"` is browser code,
//!    wherever the file sits.
//! 2. **Server paths.** A Supabase or Netlify function folder is an edge function. `pages/api/`,
//!    `app/api/`, a route handler file (`route.ts` under `app/`), any `server/` folder, a top-level
//!    `api/` folder and a `*.server.*` file are server code.
//! 3. **Browser paths.** `pages/` outside `pages/api/` is browser code, and so is
//!    `src/components/` in a repo with no app router. In a repo with an app router (any
//!    `app/**/page.*` or `app/**/layout.*`), a `src/components/` file without `"use client"` is a
//!    server component unless a client component imports it, so its path decides nothing there.
//! 4. **Imports.** A file the steps above leave open, that is imported only by browser files, is
//!    browser code; one imported only by server code (server or edge function) is server code.
//!    Repeated until nothing changes. Imports from test files do not count.
//! 5. Anything else is not determined, with the reason.
//!
//! An `app/` file without `"use client"` is not decided by its path: the app router makes it a
//! server component unless a client component imports it, which step 4 settles.

use std::collections::{BTreeMap, HashMap};

use super::JS_TS_GLOBS;
use crate::ai_app::inventory::{Fact, Reason, Runtime};
use crate::arch_checker::matches_any_glob;
use crate::extract::paths::is_test_path;
use crate::extract::resolver::build_import_graph;

/// Why a file's runtime is not determined.
pub const NOT_SHOWN: &str =
    "the path, the directives and the imports do not show whether this file runs in the browser";

/// The runtime the file's path and leading directive show, before imports are followed, in a
/// repo with no app router.
pub fn path_runtime(path: &str, content: &str) -> Fact<Runtime> {
    path_runtime_in(path, content, false)
}

/// [`path_runtime`], told whether the repo has an app router: then `src/components/` is not
/// browser code by its path.
pub fn path_runtime_in(path: &str, content: &str, app_router: bool) -> Fact<Runtime> {
    match leading_directive(content) {
        Some("use server") => return Fact::determined(Runtime::Server),
        Some("use client") => return Fact::determined(Runtime::Browser),
        _ => {}
    }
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
    if dirs.contains(&"pages") || (!app_router && pair("src", "components")) {
        return Fact::determined(Runtime::Browser);
    }
    not_shown()
}

/// The runtime of every JavaScript and TypeScript file of a repo, imports followed.
pub struct RepoRuntimes {
    runtimes: BTreeMap<String, Fact<Runtime>>,
}

impl RepoRuntimes {
    /// Decide every JavaScript and TypeScript file in `files`. The import graph is built only
    /// when a file is left open by its path and directive.
    pub fn new(files: &[(String, String)]) -> Self {
        let sources: Vec<(String, String)> = files
            .iter()
            .filter(|(path, _)| matches_any_glob(JS_TS_GLOBS, path))
            .cloned()
            .collect();
        let app_router = sources.iter().any(|(path, _)| is_app_router_file(path));
        let mut runtimes: BTreeMap<String, Fact<Runtime>> = sources
            .iter()
            .map(|(path, content)| (path.clone(), path_runtime_in(path, content, app_router)))
            .collect();
        if runtimes.values().any(|r| !r.is_determined()) {
            follow_imports(&sources, &mut runtimes);
        }
        RepoRuntimes { runtimes }
    }

    /// The runtime of the file at `path`; not determined for a file this repo does not hold.
    pub fn runtime_of(&self, path: &str) -> Fact<Runtime> {
        self.runtimes.get(path).cloned().unwrap_or_else(not_shown)
    }
}

/// Step 4: settle an open file from its importers, until nothing changes. A file is settled
/// only when every importer is settled and all are on one side.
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
            let Some(sides) = sides else {
                continue;
            };
            if sides.iter().all(|s| *s == Runtime::Browser) {
                settled.push((path.clone(), Runtime::Browser));
            } else if sides.iter().all(|s| *s != Runtime::Browser) {
                settled.push((path.clone(), Runtime::Server));
            }
        }
        if settled.is_empty() {
            return;
        }
        for (path, runtime) in settled {
            runtimes.insert(path, Fact::determined(runtime));
        }
    }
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

/// Whether `path` is an app router page or layout (`app/**/page.*`, `app/**/layout.*`).
fn is_app_router_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut dirs: Vec<&str> = lower.split('/').collect();
    let file = dirs.pop().unwrap_or_default();
    let stem = file.split('.').next().unwrap_or_default();
    (stem == "page" || stem == "layout") && dirs.contains(&"app") && !is_test_path(path)
}

fn not_shown() -> Fact<Runtime> {
    Fact::not_determined(Reason::new(NOT_SHOWN).expect("the reason is not empty"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(path: &str, content: &str) -> Option<Runtime> {
        path_runtime(path, content).value().copied()
    }

    #[test]
    fn the_directive_decides_wherever_the_file_sits() {
        assert_eq!(
            rt("server/chat.ts", "\"use client\";\n"),
            Some(Runtime::Browser)
        );
        assert_eq!(
            rt("src/components/A.tsx", "// note\n'use server'\n"),
            Some(Runtime::Server)
        );
        // A directive after code is not a directive.
        assert_eq!(rt("lib/a.ts", "const a = 1;\n\"use client\";\n"), None);
        // One inside a comment is not either.
        assert_eq!(rt("lib/a.ts", "// \"use client\"\nconst a = 1;\n"), None);
        assert_eq!(rt("lib/a.ts", "/* \"use client\" */\nconst a = 1;\n"), None);
    }

    #[test]
    fn server_paths_are_server_code() {
        for path in [
            "pages/api/chat.ts",
            "web/src/pages/api/chat.ts",
            "app/api/chat/route.ts",
            "web/app/chat/route.js",
            "server/ai.ts",
            "packages/web/src/server/ai.ts",
            "api/chat.ts",
            "src/lib/ai.server.ts",
        ] {
            assert_eq!(rt(path, "export {};\n"), Some(Runtime::Server), "{path}");
        }
        for path in [
            "supabase/functions/chat/index.ts",
            "netlify/functions/chat.ts",
        ] {
            assert_eq!(
                rt(path, "export {};\n"),
                Some(Runtime::EdgeFunction),
                "{path}"
            );
        }
    }

    #[test]
    fn browser_paths_are_browser_code() {
        for path in [
            "pages/index.tsx",
            "web/pages/chat/[id].tsx",
            "src/components/ChatBox.tsx",
            "web/src/components/chat/Box.jsx",
        ] {
            assert_eq!(rt(path, "export {};\n"), Some(Runtime::Browser), "{path}");
        }
    }

    #[test]
    fn src_components_is_not_decided_by_its_path_in_an_app_router_repo() {
        let fact = path_runtime_in("web/src/components/Ask.tsx", "export {};\n", true);
        assert_eq!(fact.reason().map(Reason::as_str), Some(NOT_SHOWN));
        assert_eq!(
            path_runtime_in("web/src/components/Ask.tsx", "\"use client\";\n", true).value(),
            Some(&Runtime::Browser)
        );
        assert_eq!(
            path_runtime_in("web/pages/index.tsx", "export {};\n", true).value(),
            Some(&Runtime::Browser)
        );
        assert!(is_app_router_file("web/app/page.tsx"));
        assert!(is_app_router_file("app/chat/layout.jsx"));
        assert!(!is_app_router_file("web/pages/page.tsx"));
        assert!(!is_app_router_file("web/app/chat/Box.tsx"));
    }

    #[test]
    fn other_paths_are_not_determined_with_the_reason() {
        for path in [
            "src/lib/ai.ts",
            "app/page.tsx",
            "components/Box.tsx",
            "index.js",
        ] {
            let fact = path_runtime(path, "export {};\n");
            assert_eq!(fact.reason().map(Reason::as_str), Some(NOT_SHOWN), "{path}");
        }
    }

    fn repo(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(p, c)| (p.to_string(), c.to_string()))
            .collect()
    }

    #[test]
    fn a_file_imported_only_by_browser_code_is_browser_code() {
        let files = repo(&[
            (
                "src/components/Ask.tsx",
                "import { ask } from \"../lib/ask\";\n",
            ),
            (
                "src/lib/ask.ts",
                "import { k } from \"./key\";\nexport const ask = 1;\n",
            ),
            ("src/lib/key.ts", "export const k = 1;\n"),
            ("src/lib/ask.test.ts", "import { ask } from \"./ask\";\n"),
        ]);
        let runtimes = RepoRuntimes::new(&files);
        assert_eq!(
            runtimes.runtime_of("src/lib/ask.ts").value(),
            Some(&Runtime::Browser)
        );
        // Followed until nothing changes.
        assert_eq!(
            runtimes.runtime_of("src/lib/key.ts").value(),
            Some(&Runtime::Browser)
        );
    }

    #[test]
    fn a_file_imported_only_by_server_code_is_server_code() {
        let files = repo(&[
            (
                "app/api/chat/route.ts",
                "import { client } from \"../../../lib/ai\";\n",
            ),
            (
                "supabase/functions/x/index.ts",
                "import { client } from \"../../../lib/ai.ts\";\n",
            ),
            ("lib/ai.ts", "export const client = 1;\n"),
        ]);
        let runtimes = RepoRuntimes::new(&files);
        assert_eq!(
            runtimes.runtime_of("lib/ai.ts").value(),
            Some(&Runtime::Server)
        );
    }

    /// #807's request on #786: an app router in one package of a monorepo says nothing about a
    /// sibling package. The Vite package's `src/components/` call stays browser code.
    #[test]
    fn an_app_router_in_one_package_does_not_open_a_sibling_packages_components() {
        let files = repo(&[
            (
                "site/package.json",
                "{\"dependencies\": {\"next\": \"15.0.0\"}}",
            ),
            ("site/app/page.tsx", "export default function Page() {}\n"),
            ("site/src/components/Help.tsx", "export {};\n"),
            (
                "spa/package.json",
                "{\"devDependencies\": {\"vite\": \"5.0.0\"}}",
            ),
            ("spa/src/components/Ask.tsx", "export {};\n"),
        ]);
        let runtimes = RepoRuntimes::new(&files);
        assert_eq!(
            runtimes.runtime_of("spa/src/components/Ask.tsx").value(),
            Some(&Runtime::Browser)
        );
        // The app router package itself is unchanged: its component is not decided by its path.
        assert!(!runtimes
            .runtime_of("site/src/components/Help.tsx")
            .is_determined());
    }

    #[test]
    fn a_file_imported_by_both_sides_or_by_nothing_is_not_determined() {
        let files = repo(&[
            (
                "src/components/Ask.tsx",
                "import { a } from \"../lib/shared\";\n",
            ),
            (
                "pages/api/chat.ts",
                "import { a } from \"../../src/lib/shared\";\n",
            ),
            ("src/lib/shared.ts", "export const a = 1;\n"),
            ("src/lib/alone.ts", "export const b = 1;\n"),
        ]);
        let runtimes = RepoRuntimes::new(&files);
        assert!(!runtimes.runtime_of("src/lib/shared.ts").is_determined());
        assert!(!runtimes.runtime_of("src/lib/alone.ts").is_determined());
        assert_eq!(
            runtimes.runtime_of("src/components/Ask.tsx").value(),
            Some(&Runtime::Browser)
        );
    }
}

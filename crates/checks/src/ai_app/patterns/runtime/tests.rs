//! The runtime decision: one test per step, with negative twins.

use super::packages::is_app_router_file;
use super::*;
use crate::extract::highlight_budget::HighlightBudget;

fn router(root: &str) -> Package {
    Package {
        app_router: true,
        ..Package::plain(root)
    }
}

fn rt(path: &str, content: &str) -> Option<Runtime> {
    path_runtime(path, content, &HighlightBudget::unhurried())
        .value()
        .copied()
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
    let fact = path_runtime_in(
        "web/src/components/Ask.tsx",
        "export {};\n",
        &router("web"),
        &HighlightBudget::unhurried(),
    );
    assert_eq!(
        fact.reason().map(Reason::as_str),
        Some(APP_ROUTER_COMPONENT)
    );
    assert_eq!(
        path_runtime_in(
            "web/src/components/Ask.tsx",
            "\"use client\";\n",
            &router("web"),
            &HighlightBudget::unhurried()
        )
        .value(),
        Some(&Runtime::Browser)
    );
    assert_eq!(
        path_runtime_in(
            "web/pages/index.tsx",
            "export {};\n",
            &router("web"),
            &HighlightBudget::unhurried()
        )
        .value(),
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
        let fact = path_runtime(path, "export {};\n", &HighlightBudget::unhurried());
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
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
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
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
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
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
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
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert!(!runtimes.runtime_of("src/lib/shared.ts").is_determined());
    assert!(!runtimes.runtime_of("src/lib/alone.ts").is_determined());
    assert_eq!(
        runtimes.runtime_of("src/components/Ask.tsx").value(),
        Some(&Runtime::Browser)
    );
}

// ── Per package (#786, #807's request) ─────────────────────────────────────────────────────

/// The per-package fix on its own: the sibling is not a single-page app, so only the app router
/// being read per package keeps its `src/components/` browser code.
#[test]
fn an_app_router_package_leaves_a_plain_sibling_package_as_it_reads() {
    let files = repo(&[
        (
            "site/package.json",
            "{\"dependencies\": {\"next\": \"15.0.0\"}}",
        ),
        ("site/app/layout.tsx", "export {};\n"),
        ("site/src/components/Help.tsx", "export {};\n"),
        ("docs/package.json", "{\"name\": \"acme-docs\"}"),
        ("docs/src/components/Ask.tsx", "export {};\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes.runtime_of("docs/src/components/Ask.tsx").value(),
        Some(&Runtime::Browser)
    );
    assert_eq!(
        runtimes
            .runtime_of("site/src/components/Help.tsx")
            .reason()
            .map(Reason::as_str),
        Some(APP_ROUTER_COMPONENT)
    );
}

#[test]
fn an_app_router_at_the_root_still_applies_to_files_with_no_package_of_their_own() {
    // No package.json anywhere: the repository root is the one package, as before #786.
    let files = repo(&[
        ("app/page.tsx", "export {};\n"),
        ("src/components/Help.tsx", "export {};\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert!(!runtimes
        .runtime_of("src/components/Help.tsx")
        .is_determined());
    // A root app router does not reach a nested package with its own package.json.
    let files = repo(&[
        ("package.json", "{}"),
        ("app/page.tsx", "export {};\n"),
        ("packages/ui/package.json", "{}"),
        ("packages/ui/src/components/Help.tsx", "export {};\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes
            .runtime_of("packages/ui/src/components/Help.tsx")
            .value(),
        Some(&Runtime::Browser)
    );
}

#[test]
fn a_page_file_that_is_not_code_or_is_vendored_is_not_an_app_router() {
    let files = repo(&[
        ("app/page.module.css", ".a {}\n"),
        ("node_modules/acme-kit/app/page.js", "export {};\n"),
        ("src/components/Help.tsx", "export {};\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes.runtime_of("src/components/Help.tsx").value(),
        Some(&Runtime::Browser)
    );
}

#[test]
fn a_file_belongs_to_the_nearest_package_json_above_it() {
    let files = repo(&[
        (
            "package.json",
            "{\"devDependencies\": {\"vite\": \"5.0.0\"}}",
        ),
        ("index.html", "<div id=\"root\"></div>\n"),
        ("tools/package.json", "{}"),
        ("node_modules/x/package.json", "{}"),
    ]);
    let packages = packages::Packages::new(&files);
    assert_eq!(packages.of("tools/src/a.ts").root, "tools");
    assert_eq!(packages.of("tools/a.ts").root, "tools");
    assert_eq!(packages.of("src/a.ts").root, "");
    assert!(packages.of("src/a.ts").single_page_app);
    assert!(!packages.of("tools/src/a.ts").single_page_app);
    // A vendored package.json never makes a package.
    assert_eq!(packages.of("node_modules/x/src/a.ts").root, "");
    assert_eq!(packages.of("a.ts").root, "");
}

// ── Single-page apps (#786, input from PR 807 on #458) ─────────────────────────────────────

/// The runtime of `path` in a `web/` package with `manifest` and both HTML entries (Vite's
/// `index.html` and Create React App's `public/index.html`), so only the manifest decides.
fn spa(manifest: &str, path: &str) -> Fact<Runtime> {
    spa_with(manifest, &["web/index.html", "web/public/index.html"], path)
}

/// [`spa`] with only the HTML entries named.
fn spa_with(manifest: &str, entries: &[&str], path: &str) -> Fact<Runtime> {
    let mut pairs: Vec<(&str, &str)> = vec![("web/package.json", manifest), (path, "export {};\n")];
    pairs.extend(entries.iter().map(|e| (*e, "<div id=\"root\"></div>\n")));
    RepoRuntimes::new(&repo(&pairs), &HighlightBudget::unhurried()).runtime_of(path)
}

#[test]
fn src_of_a_vite_or_create_react_app_package_is_browser_code() {
    for manifest in [
        "{\"devDependencies\": {\"vite\": \"5.0.0\"}}",
        "{\"dependencies\": {\"vite\": \"5.0.0\"}}",
        "{\"dependencies\": {\"react-scripts\": \"5.0.1\"}}",
        "{\"devDependencies\": {\"react-scripts\": \"5.0.1\"}}",
    ] {
        assert_eq!(
            spa(manifest, "web/src/lib/ask.ts").value(),
            Some(&Runtime::Browser),
            "{manifest}"
        );
        assert_eq!(
            spa(manifest, "web/SRC/App.tsx").value(),
            Some(&Runtime::Browser),
            "{manifest}"
        );
    }
}

#[test]
fn a_vite_package_with_a_server_framework_is_not_a_single_page_app() {
    for framework in [
        "express",
        "next",
        "@remix-run/node",
        "electron",
        "hono",
        // The eleven the EM ruling on PR 908 adds.
        "wrangler",
        "@cloudflare/vite-plugin",
        "vinxi",
        "@hono/vite-dev-server",
        "vite-plugin-node",
        "@vercel/node",
        "firebase-functions",
        "@remix-run/express",
        "@react-router/express",
        "@analogjs/platform",
        "@angular/ssr",
    ] {
        let manifest = format!(
            "{{\"devDependencies\": {{\"vite\": \"5.0.0\"}}, \"dependencies\": {{\"{framework}\": \"1\"}}}}"
        );
        let fact = spa(&manifest, "web/src/lib/ask.ts");
        assert_eq!(
            fact.reason().map(Reason::as_str),
            Some(NOT_SHOWN),
            "{framework}"
        );
    }
}

#[test]
fn only_src_of_a_single_page_app_is_browser_code_by_that_rule() {
    let vite = "{\"devDependencies\": {\"vite\": \"5.0.0\"}}";
    assert!(!spa(vite, "web/vite.config.ts").is_determined());
    assert!(!spa(vite, "web/scripts/seed.ts").is_determined());
    assert!(!spa(vite, "web/lib/src/x.ts").is_determined());
    // Server paths still win inside src/.
    assert_eq!(
        spa(vite, "web/src/server/ai.ts").value(),
        Some(&Runtime::Server)
    );
}

#[test]
fn a_package_json_that_cannot_be_read_or_names_no_builder_is_not_a_single_page_app() {
    for manifest in [
        "{ not json",
        "{}",
        "{\"dependencies\": {\"react\": \"19\"}}",
        "{\"dependencies\": [\"vite\"]}",
        "{\"scripts\": {\"vite\": \"vite\"}}",
    ] {
        assert!(
            !spa(manifest, "web/src/lib/ask.ts").is_determined(),
            "{manifest}"
        );
    }
}

#[test]
fn in_src_reads_the_package_root() {
    let root = Package::plain("");
    assert!(root.in_src("src/a.ts"));
    assert!(!root.in_src("web/src/a.ts"));
    let web = Package::plain("web");
    assert!(web.in_src("web/src/a.ts"));
    assert!(!web.in_src("web/a.ts"));
    assert!(!web.in_src("webapp/src/a.ts"));
    assert!(!web.in_src("src/a.ts"));
}

// ── Queue workers (#786) ────────────────────────────────────────────────────────────────────

const BULLMQ: &str = "import { Worker } from \"bullmq\";\n\
export const w = new Worker(\"acme\", async (job) => job.data);\n";

#[test]
fn a_file_that_starts_a_bullmq_worker_is_a_worker() {
    assert_eq!(rt("jobs/digest.ts", BULLMQ), Some(Runtime::Worker));
    let generic = "const { Worker } = require('bullmq');\nnew Worker<Job>('acme', run);\n";
    assert_eq!(rt("jobs/digest.ts", generic), Some(Runtime::Worker));
    // The worker signal is read before the paths: a worker in a server/ folder is still a worker.
    assert_eq!(rt("server/digest.ts", BULLMQ), Some(Runtime::Worker));
    // The directive still comes first.
    let client = format!("\"use client\";\n{BULLMQ}");
    assert_eq!(rt("jobs/digest.ts", &client), Some(Runtime::Browser));
}

/// A file that may start a queue worker but that the highlighter cannot read (#1023): whether it
/// is a worker is not known, so a browser path does not decide it. A queue worker misread as
/// browser code would make a provider call there a Defect it is not.
#[test]
fn a_possible_worker_that_cannot_be_read_is_not_decided_by_a_browser_path() {
    let deep = format!(
        "{BULLMQ}export const n = {}0{};\n",
        "[".repeat(1_200),
        "]".repeat(1_200)
    );
    let fact = path_runtime(
        "web/src/components/digest.ts",
        &deep,
        &HighlightBudget::unhurried(),
    );
    assert_eq!(fact.value(), None, "{fact:?}");
    assert_eq!(
        fact.reason().map(Reason::as_str),
        Some(JS_WORKER_UNREADABLE)
    );
    // A server path still decides it: a worker and a server file are both server-side.
    assert_eq!(rt("server/digest.ts", &deep), Some(Runtime::Server));
    // The twin: the same file, readable, is a worker wherever it sits.
    assert_eq!(
        rt("web/src/components/digest.ts", BULLMQ),
        Some(Runtime::Worker)
    );
}

#[test]
fn a_worker_without_bullmq_or_bullmq_without_a_worker_is_not_a_worker() {
    for src in [
        // A web worker or a Node worker thread.
        "export const w = new Worker(new URL(\"./w.js\", import.meta.url));\n",
        "import { Worker } from \"node:worker_threads\";\nnew Worker(\"./w.js\");\n",
        // A queue producer only.
        "import { Queue } from \"bullmq\";\nexport const q = new Queue(\"acme\");\n",
        // bullmq named only in a comment, or the worker only in a string.
        "// bullmq\nexport const w = new Worker(\"./w.js\");\n",
        "import { Worker } from \"bullmq\";\nconst s = \"new Worker(x)\";\n",
        // A longer class name.
        "import { WorkerHost } from \"bullmq\";\nnew WorkerHost(x);\n",
        // Worker used, not constructed.
        "import { Worker } from \"bullmq\";\nexport type W = Worker;\n",
    ] {
        assert_eq!(rt("jobs/digest.ts", src), None, "{src}");
    }
}

#[test]
fn python_is_server_code_or_a_queue_worker() {
    let py = |src: &str| python_runtime("app/x.py", src, &HighlightBudget::unhurried());
    assert_eq!(
        py("import json\nimport anthropic\n").value(),
        Some(&Runtime::Server)
    );
    for src in [
        "from celery import shared_task\n\n@shared_task\ndef a():\n    pass\n",
        "from celery import Celery\napp = Celery()\n\n@app.task(bind=True)\ndef a(self):\n    pass\n",
        "from .celery import app\n\n@app.task\ndef a():\n    pass\n",
        "import celery.app\n\n@celery_app.task\ndef a():\n    pass\n",
        "import dramatiq\n\n@dramatiq.actor\ndef a():\n    pass\n",
        "from dramatiq import actor\n\n@actor(max_retries=3)\ndef a():\n    pass\n",
    ] {
        assert_eq!(py(src).value(), Some(&Runtime::Worker), "{src}");
    }
}

#[test]
fn a_python_task_shape_without_its_library_is_server_code() {
    for src in [
        // `.task` from something that is not Celery.
        "from acme.jobs import app\n\n@app.task\ndef a():\n    pass\n",
        // `actor` without Dramatiq.
        "from acme.roles import actor\n\n@actor\ndef a():\n    pass\n",
        // Celery named only in a comment and a string.
        "# from celery import shared_task\nNOTE = \"@shared_task\"\n",
        // A decorator whose name only ends in task.
        "from celery import Celery\n\n@app.subtask\ndef a():\n    pass\n",
    ] {
        assert_eq!(
            python_runtime("app/x.py", src, &HighlightBudget::unhurried()).value(),
            Some(&Runtime::Server),
            "{src}"
        );
    }
}

#[test]
fn python_that_may_run_in_the_browser_is_not_determined() {
    for src in [
        "import js\n",
        "from js import document\n",
        "import pyodide\n",
        "from pyscript import display\n",
    ] {
        assert_eq!(
            python_runtime("app/x.py", src, &HighlightBudget::unhurried())
                .reason()
                .map(Reason::as_str),
            Some(PYTHON_IN_BROWSER),
            "{src}"
        );
    }
}

#[test]
fn a_python_file_that_cannot_be_read_is_not_determined() {
    // Deeper than the highlighter walks: whether it defines a task is not known.
    let deep = format!(
        "import celery\nx = {}1{}\n",
        "(".repeat(5000),
        ")".repeat(5000)
    );
    assert_eq!(
        python_runtime("app/x.py", &deep, &HighlightBudget::unhurried())
            .reason()
            .map(Reason::as_str),
        Some(PYTHON_UNREADABLE)
    );
}

#[test]
fn the_repo_runtimes_answer_for_python_files_too() {
    let files = repo(&[
        ("api/app/main.py", "import anthropic\n"),
        (
            "api/app/tasks.py",
            "from celery import shared_task\n\n@shared_task\ndef a():\n    pass\n",
        ),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes.runtime_of("api/app/main.py").value(),
        Some(&Runtime::Server)
    );
    assert_eq!(
        runtimes.runtime_of("api/app/tasks.py").value(),
        Some(&Runtime::Worker)
    );
    assert_eq!(
        runtimes
            .runtime_of("api/app/missing.py")
            .reason()
            .map(Reason::as_str),
        Some(NOT_SHOWN)
    );
}

// ── Imports, by runtime (#786) ──────────────────────────────────────────────────────────────

#[test]
fn a_file_imported_only_by_one_server_side_runtime_runs_there() {
    let files = repo(&[
        ("supabase/functions/a/index.ts", "import { x } from \"../../../lib/edge.ts\";\n"),
        ("supabase/functions/b/index.ts", "import { x } from \"../../../lib/edge.ts\";\n"),
        ("lib/edge.ts", "export const x = 1;\n"),
        (
            "jobs/digest.ts",
            "import { Worker } from \"bullmq\";\nimport { y } from \"../lib/job\";\nnew Worker(\"a\", y);\n",
        ),
        ("lib/job.ts", "export const y = 1;\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes.runtime_of("lib/edge.ts").value(),
        Some(&Runtime::EdgeFunction)
    );
    assert_eq!(
        runtimes.runtime_of("lib/job.ts").value(),
        Some(&Runtime::Worker)
    );
}

#[test]
fn a_file_imported_from_both_sides_says_so() {
    let files = repo(&[
        ("src/components/Ask.tsx", "import { a } from \"../lib/shared\";\n"),
        (
            "jobs/digest.ts",
            "import { Worker } from \"bullmq\";\nimport { a } from \"../src/lib/shared\";\nnew Worker(\"a\", a);\n",
        ),
        ("src/lib/shared.ts", "export const a = 1;\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes
            .runtime_of("src/lib/shared.ts")
            .reason()
            .map(Reason::as_str),
        Some(BOTH_SIDES)
    );
}

#[test]
fn one_side_agrees_or_says_none() {
    use Runtime::*;
    assert_eq!(one_side(&[]), None);
    assert_eq!(one_side(&[Browser, Browser]), Some(Browser));
    assert_eq!(one_side(&[Worker]), Some(Worker));
    assert_eq!(one_side(&[EdgeFunction, EdgeFunction]), Some(EdgeFunction));
    assert_eq!(one_side(&[Server, EdgeFunction, Worker]), Some(Server));
    assert_eq!(one_side(&[Server, Browser]), None);
    assert_eq!(one_side(&[Browser, Worker]), None);
}

#[test]
fn every_runtime_but_the_browser_is_server_side() {
    assert!(!Runtime::Browser.is_server_side());
    for r in [Runtime::Server, Runtime::EdgeFunction, Runtime::Worker] {
        assert!(r.is_server_side(), "{r:?}");
    }
    assert_eq!(
        serde_json::to_string(&Runtime::Worker).unwrap(),
        "\"worker\""
    );
}

// ── Mutation kills (#786) ───────────────────────────────────────────────────────────────────

#[test]
fn only_src_components_gets_the_app_router_reason() {
    let fact = path_runtime_in(
        "web/src/lib/ask.ts",
        "export {};\n",
        &router("web"),
        &HighlightBudget::unhurried(),
    );
    assert_eq!(fact.reason().map(Reason::as_str), Some(NOT_SHOWN));
}

#[test]
fn an_open_importer_on_one_side_is_not_both_sides() {
    // One importer settled on one side and one left open: still open, with the general reason.
    for settled in ["src/components/Ask.tsx", "pages/api/ask.ts"] {
        let files = repo(&[
            (settled, "import { a } from \"../../lib/shared\";\n"),
            ("lib/open.ts", "import { a } from \"./shared\";\n"),
            ("lib/shared.ts", "export const a = 1;\n"),
        ]);
        let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
        assert_eq!(
            runtimes
                .runtime_of("lib/shared.ts")
                .reason()
                .map(Reason::as_str),
            Some(NOT_SHOWN),
            "{settled}"
        );
    }
}

#[test]
fn a_worker_class_with_a_longer_name_is_not_a_worker() {
    for src in [
        "import { Worker } from \"bullmq\";\nnew Worker_2(\"a\");\n",
        "import { Worker } from \"bullmq\";\nnew Worker$(\"a\");\n",
        "import { Worker } from \"bullmq\";\nconst w = newWorker(\"a\");\n",
    ] {
        assert_eq!(rt("jobs/digest.ts", src), None, "{src}");
    }
}

#[test]
fn importing_celery_or_dramatiq_without_a_task_is_server_code() {
    for src in [
        "from celery import Celery\napp = Celery(\"acme\")\n",
        "import dramatiq\nbroker = dramatiq.get_broker()\n",
    ] {
        assert_eq!(
            python_runtime("app/queue.py", src, &HighlightBudget::unhurried()).value(),
            Some(&Runtime::Server),
            "{src}"
        );
    }
}

// ── Round 2 (EM ruling on PR 908) ───────────────────────────────────────────────────────────

/// Must-fix 1: a builder only in `peerDependencies` or `optionalDependencies` (a Vite plugin,
/// a library) does not make a single-page app.
#[test]
fn a_builder_only_in_peer_or_optional_dependencies_is_not_a_single_page_app() {
    for manifest in [
        "{\"peerDependencies\": {\"vite\": \"5\"}}",
        "{\"optionalDependencies\": {\"vite\": \"5\"}}",
        "{\"peerDependencies\": {\"react-scripts\": \"5\"}}",
    ] {
        assert_eq!(
            spa(manifest, "web/src/lib/ask.ts")
                .reason()
                .map(Reason::as_str),
            Some(NOT_SHOWN),
            "{manifest}"
        );
    }
}

/// Must-fix 1: a single-page app needs its HTML entry: `<root>/index.html` for Vite,
/// `<root>/public/index.html` for Create React App. Without it (library mode, a plain Node
/// package that uses Vite for tests) `src/` is not browser code by that rule.
#[test]
fn a_single_page_app_needs_its_html_entry() {
    let vite = "{\"devDependencies\": {\"vite\": \"5.0.0\"}}";
    let cra = "{\"dependencies\": {\"react-scripts\": \"5.0.1\"}}";
    let at = "web/src/lib/ask.ts";
    assert_eq!(
        spa_with(vite, &["web/index.html"], at).value(),
        Some(&Runtime::Browser)
    );
    assert_eq!(
        spa_with(cra, &["web/public/index.html"], at).value(),
        Some(&Runtime::Browser)
    );
    for (manifest, entries) in [
        (vite, &[][..]),
        (vite, &["web/public/index.html"][..]),
        (vite, &["web/src/index.html"][..]),
        (vite, &["index.html"][..]),
        (cra, &[][..]),
        (cra, &["web/index.html"][..]),
    ] {
        assert_eq!(
            spa_with(manifest, entries, at).reason().map(Reason::as_str),
            Some(NOT_SHOWN),
            "{manifest} {entries:?}"
        );
    }
}

/// Must-fix 2: a workspace package an app router package depends on holds components the app
/// router may render as server components, so its `src/components/` keeps the app router
/// reason. A package nothing with an app router depends on is unchanged.
#[test]
fn a_package_an_app_router_package_depends_on_keeps_the_app_router_reason() {
    let files = repo(&[
        (
            "apps/site/package.json",
            "{\"name\": \"@acme/site\", \"dependencies\": {\"next\": \"15.0.0\", \"@acme/ui\": \"workspace:*\"}}",
        ),
        ("apps/site/app/page.tsx", "export {};\n"),
        ("packages/ui/package.json", "{\"name\": \"@acme/ui\"}"),
        ("packages/ui/src/components/Button.tsx", "export {};\n"),
        ("packages/kit/package.json", "{\"name\": \"@acme/kit\"}"),
        ("packages/kit/src/components/Card.tsx", "export {};\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes
            .runtime_of("packages/ui/src/components/Button.tsx")
            .reason()
            .map(Reason::as_str),
        Some(APP_ROUTER_DEPENDENCY)
    );
    assert_eq!(
        runtimes
            .runtime_of("packages/kit/src/components/Card.tsx")
            .value(),
        Some(&Runtime::Browser)
    );
}

/// Must-fix 2, twin: a dev dependency counts too, and a package depended on only by a package
/// with no app router is unchanged.
#[test]
fn only_an_app_router_package_makes_its_dependencies_undetermined() {
    let files = repo(&[
        (
            "apps/site/package.json",
            "{\"devDependencies\": {\"next\": \"15\", \"@acme/ui\": \"*\"}}",
        ),
        ("apps/site/app/layout.tsx", "export {};\n"),
        (
            "apps/docs/package.json",
            "{\"dependencies\": {\"@acme/kit\": \"*\"}}",
        ),
        ("packages/ui/package.json", "{\"name\": \"@acme/ui\"}"),
        ("packages/ui/src/components/Button.tsx", "export {};\n"),
        ("packages/kit/package.json", "{\"name\": \"@acme/kit\"}"),
        ("packages/kit/src/components/Card.tsx", "export {};\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert!(!runtimes
        .runtime_of("packages/ui/src/components/Button.tsx")
        .is_determined());
    assert_eq!(
        runtimes
            .runtime_of("packages/kit/src/components/Card.tsx")
            .value(),
        Some(&Runtime::Browser)
    );
}

/// Ruling on open question 2: Brython's `browser` module marks Python that may run in the
/// browser.
#[test]
fn python_that_imports_brythons_browser_module_is_not_determined() {
    for src in [
        "from browser import document\n",
        "import browser\n",
        "from browser.html import DIV\n",
    ] {
        assert_eq!(
            python_runtime("app/x.py", src, &HighlightBudget::unhurried())
                .reason()
                .map(Reason::as_str),
            Some(PYTHON_IN_BROWSER),
            "{src}"
        );
    }
    // Twin: a module that only has browser in a longer name is server code.
    assert_eq!(
        python_runtime(
            "app/x.py",
            "import browser_cookie3\n",
            &HighlightBudget::unhurried()
        )
        .value(),
        Some(&Runtime::Server)
    );
}

/// Mutation kill (round 2): in a package an app router package depends on, a file outside
/// `src/components/` keeps the general reason, and the package is not a single-page app by path
/// even with a Vite entry.
#[test]
fn a_dependency_of_an_app_router_package_reads_only_its_components_with_that_reason() {
    let files = repo(&[
        (
            "apps/site/package.json",
            "{\"dependencies\": {\"next\": \"15\", \"@acme/ui\": \"*\"}}",
        ),
        ("apps/site/app/page.tsx", "export {};\n"),
        (
            "packages/ui/package.json",
            "{\"name\": \"@acme/ui\", \"devDependencies\": {\"vite\": \"5\"}}",
        ),
        ("packages/ui/index.html", "<div id=\"root\"></div>\n"),
        ("packages/ui/src/lib/format.ts", "export {};\n"),
    ]);
    let runtimes = RepoRuntimes::new(&files, &HighlightBudget::unhurried());
    assert_eq!(
        runtimes
            .runtime_of("packages/ui/src/lib/format.ts")
            .reason()
            .map(Reason::as_str),
        Some(NOT_SHOWN)
    );
}

/// Mutation kill (round 2): a file that names Celery or Dramatiq only in a comment is parsed,
/// and its `.task` or `actor` decorator from another library is still not a queue task.
#[test]
fn a_queue_library_named_only_in_a_comment_does_not_make_a_task() {
    for src in [
        "# moved off celery\nfrom acme.jobs import app\n\n@app.task\ndef a():\n    pass\n",
        "# not dramatiq\nfrom acme.roles import actor\n\n@actor\ndef a():\n    pass\n",
    ] {
        assert_eq!(
            python_runtime("app/x.py", src, &HighlightBudget::unhurried()).value(),
            Some(&Runtime::Server),
            "{src}"
        );
    }
}

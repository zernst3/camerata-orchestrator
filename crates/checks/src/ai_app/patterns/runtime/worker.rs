//! The code signals that a file runs as a queue worker (#786), read from code tokens only: a
//! comment or a string that names a queue library is never a signal.
//!
//! - **JavaScript and TypeScript:** `new Worker(...)` (or `new Worker<T>(...)`) in a file that
//!   imports `bullmq`. `new Worker` alone is a browser web worker or a Node worker thread, which
//!   is not a queue worker.
//! - **Python:** a Celery task (`@shared_task`, or `@<app>.task` in a file that imports Celery)
//!   or a Dramatiq actor (`@dramatiq.actor`, or `@actor` in a file that imports Dramatiq).
//!
//! Python run in the browser (Pyodide, PyScript, Brython) is flagged too, so the caller never
//! calls such a file server code.

use crate::ai_app::patterns::code::{word_boundary, CodeView};
use crate::extract::highlight_budget::HighlightBudget;

/// Whether a JavaScript or TypeScript file starts a BullMQ queue worker, read within `budget`.
/// `None` when it names both but the highlighter cannot read it (#1023): the caller then lets
/// only a server path decide, never a guess.
pub(super) fn starts_js_queue_worker(
    path: &str,
    content: &str,
    budget: &HighlightBudget,
) -> Option<bool> {
    if !content.contains("bullmq") || !content.contains("Worker") {
        return Some(false);
    }
    let view = CodeView::read(path, content, budget).ok()?;
    let imports_bullmq = view.strings.iter().any(|s| s.text == "bullmq");
    Some(imports_bullmq && constructs(&view.code, "Worker"))
}

/// Whether `code` holds `new <class>(` or `new <class><...>(`, as code.
fn constructs(code: &str, class: &str) -> bool {
    view_words(code, "new").into_iter().any(|at| {
        let rest = code[at + "new".len()..].trim_start();
        let Some(after) = rest.strip_prefix(class) else {
            return false;
        };
        // A longer name (`WorkerHost`, `Worker_2`) leaves an identifier character here, never
        // the `(` or `<` the next line needs, so it never matches.
        let after = after.trim_start();
        after.starts_with('(') || after.starts_with('<')
    })
}

/// The offsets of `word` in `code` as a whole word.
fn view_words(code: &str, word: &str) -> Vec<usize> {
    code.match_indices(word)
        .map(|(at, _)| at)
        .filter(|at| word_boundary(code, *at, at + word.len()))
        .collect()
}

/// What a Python file's code shows about where it runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PythonSignals {
    /// It defines a Celery task or a Dramatiq actor.
    pub queue_task: bool,
    /// It imports Pyodide, PyScript, Brython's `browser` module or the browser's `js` module.
    pub in_browser: bool,
}

/// The signals of a Python file. `None` when the file may hold one but the highlighter cannot
/// read it within its limits.
pub(super) fn python_signals(
    path: &str,
    content: &str,
    budget: &HighlightBudget,
) -> Option<PythonSignals> {
    const HINTS: &[&str] = &[
        "celery",
        "shared_task",
        "dramatiq",
        "pyodide",
        "pyscript",
        "import js",
        "from js",
        "browser",
    ];
    if !HINTS.iter().any(|h| content.contains(h)) {
        return Some(PythonSignals::default());
    }
    let view = CodeView::read(path, content, budget).ok()?;
    let statements: Vec<&str> = view.code.lines().map(str::trim).collect();
    let imports = |module: &str| statements.iter().any(|s| imports_module(s, module));
    let decorated = |name: &str| statements.iter().any(|s| decorator_is(s, name));
    let celery = decorated("shared_task") || (imports("celery") && decorated(".task"));
    let dramatiq = decorated("dramatiq.actor") || (imports("dramatiq") && decorated("actor"));
    let in_browser = BROWSER_MODULES
        .iter()
        .any(|m| statements.iter().any(|s| imports_top_level(s, m)));
    Some(PythonSignals {
        queue_task: celery || dramatiq,
        in_browser,
    })
}

/// The top-level Python modules that only exist in a browser: the browser's `js` module, Pyodide,
/// PyScript and Brython's `browser` module.
const BROWSER_MODULES: &[&str] = &["js", "pyodide", "pyscript", "browser"];

/// Whether a statement imports the top-level module `module` or a submodule of it
/// (`from browser.html import DIV`), never a module of that name inside a package.
fn imports_top_level(statement: &str, module: &str) -> bool {
    let top = |path: &str| path.split('.').next() == Some(module);
    let words: Vec<&str> = statement
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    match words.as_slice() {
        ["import", names @ ..] => names.iter().any(|n| top(n)),
        ["from", name, "import", ..] => top(name),
        _ => false,
    }
}

/// Whether a statement imports `module` (or a submodule of it, or a local module of that name:
/// `from .celery import app` is how a Celery app is usually shared).
fn imports_module(statement: &str, module: &str) -> bool {
    let words: Vec<&str> = statement
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    match words.as_slice() {
        ["import", names @ ..] => names.iter().any(|n| names_module(n, module)),
        ["from", name, "import", ..] => names_module(name, module),
        _ => false,
    }
}

/// Whether a dotted module path is `module`, a submodule of it, or a module of that name inside
/// a package (`app.celery`, `.celery`).
fn names_module(path: &str, module: &str) -> bool {
    path.split('.').any(|part| part == module)
}

/// Whether a statement is a decorator named `name`. A `name` that starts with a dot matches the
/// last part of a dotted decorator (`.task` matches `@app.task` and `@celery_app.task(bind=True)`).
fn decorator_is(statement: &str, name: &str) -> bool {
    let Some(rest) = statement.strip_prefix('@') else {
        return false;
    };
    let target: &str = rest
        .trim_start()
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .next()
        .unwrap_or_default();
    match name.strip_prefix('.') {
        Some(last) => target
            .rsplit_once('.')
            .is_some_and(|(_, tail)| tail == last),
        None => target == name,
    }
}

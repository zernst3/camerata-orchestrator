//! JavaScript and TypeScript tests (Jest, Vitest, Mocha, Jasmine, `node:test`, Bun): a call to
//! `it`, `test` or `specify` (or their `.only` / `.concurrent` forms) in a test file, whose first
//! argument is a string or template and whose last argument is a function with no parameters.
//!
//! A test is skipped, never reported, when its callback takes a parameter (AVA's `t`, Mocha's
//! `done`, Playwright fixtures can all assert), when it sits in a skipped `describe`, when `it` or
//! `test` is declared in the file or imported from anywhere but a test framework, and when any
//! shared hook (`beforeEach`, `afterEach`, `beforeAll`, `afterAll`, `before`, `after`) asserts.
//!
//! Imports are read from `import` statements and from CommonJS `require` declarations. A relative
//! specifier is resolved against the test file's folder before it is judged to be a test-support
//! module, so `./scenarios` in `tests/` is the support module `tests/scenarios`.
//!
//! A helper from another file of the repository is looked up there ([`super::ecma_repo`]). In an
//! end-to-end test, a call of anything the repository defines may be a page object that checks.
//!
//! A test whose only calls render a component (`render(<App />)`, `mount(..)`, `shallow(..)`) is
//! a smoke test: it fails when the render throws, and is not reported.

use std::collections::{HashMap, HashSet};

use tree_sitter::{Node, Tree};

use super::ecma_repo::EcmaRepo;
use super::words::{
    is_support_module, message, names_an_assertion, says_it_imports, says_nothing_fails,
    HELPER_DEPTH,
};
use super::Finding;
use crate::arch_checker::ViolationGrade;
use crate::extract::ecma_walk::{
    descendants, import_bindings, is_binding_position, is_function_like, line, named_children,
    namespace_imports, parse_path, text,
};

/// Test frameworks whose `it` / `test` declare a test.
const TEST_MODULES: &[&str] = &[
    "vitest",
    "@jest/globals",
    "node:test",
    "bun:test",
    "mocha",
    "@playwright/test",
];

/// Modules whose every export is an assertion function or object.
const ASSERTION_MODULES: &[&str] = &[
    "assert",
    "assert/strict",
    "node:assert",
    "node:assert/strict",
    "chai",
    "expect",
    "should",
    "power-assert",
    "uvu/assert",
];

/// Names that declare a test.
const TEST_NAMES: &[&str] = &["it", "test", "specify"];

/// Modifiers of a test declaration that still run the test.
const RUNNING_MODIFIERS: &[&str] = &["only", "concurrent"];

/// Hooks whose assertions apply to every test of the file.
const HOOKS: &[&str] = &[
    "beforeEach",
    "afterEach",
    "beforeAll",
    "afterAll",
    "before",
    "after",
];

/// Suites whose tests do not run.
const SKIPPED_SUITES: &[&str] = &[
    "xdescribe",
    "describe.skip",
    "describe.todo",
    "context.skip",
    "suite.skip",
    "xcontext",
];

/// End-to-end drivers whose commands wait for the page and fail when it does not match
/// (Cypress's `cy`, WebdriverIO's `browser` and `$`, Detox's `element`, Selenium's `driver`).
const E2E_DRIVERS: &[&str] = &["cy", "browser", "page", "$", "$$", "element", "driver"];

/// Calls that only render a component. A test made of nothing else is a smoke test, which fails
/// when the render throws.
const RENDER_CALLS: &[&str] = &[
    "render",
    "mount",
    "shallow",
    "renderToString",
    "renderToStaticMarkup",
];

/// Calls that check something without an assertion word in their name: Testing Library's
/// `waitFor` (retries until its callback stops throwing), Jasmine and Jest's `fail`, Mocha's
/// `done`.
const ASSERTING_CALLS: &[&str] = &["waitFor", "fail", "done"];

/// Globals of the language, the browser, Node and the test frameworks, besides the hooks. None of
/// them is a project's own helper.
const KNOWN_GLOBALS: &[&str] = &[
    "jest",
    "vi",
    "jasmine",
    "console",
    "process",
    "global",
    "globalThis",
    "window",
    "document",
    "navigator",
    "localStorage",
    "sessionStorage",
    "location",
    "history",
    "fetch",
    "require",
    "Promise",
    "Object",
    "Array",
    "JSON",
    "Math",
    "Number",
    "String",
    "Boolean",
    "Date",
    "Symbol",
    "BigInt",
    "Reflect",
    "Buffer",
    "structuredClone",
    "queueMicrotask",
    "setTimeout",
    "clearTimeout",
    "setInterval",
    "clearInterval",
    "setImmediate",
    "parseInt",
    "parseFloat",
    "React",
];

/// Folders and file marks of end-to-end tests.
const E2E_MARKS: &[&str] = &["e2e", "cypress", "playwright", "wdio", ".cy."];

pub(super) fn check(path: &str, source: &str, repo: &EcmaRepo<'_>) -> Vec<Finding> {
    if repo.setup_checks_after_tests(path) {
        return Vec::new();
    }
    let Some(tree) = parse_path(path, source) else {
        return Vec::new();
    };
    let file = File::read(path, &tree, source, Some(repo));
    let Some(test_names) = file.test_names() else {
        return Vec::new();
    };
    let root = tree.root_node();
    let nodes = descendants(root);
    let hooks_assert = nodes.iter().any(|n| {
        n.kind() == "call_expression"
            && n.child_by_field_name("function")
                .is_some_and(|f| f.kind() == "identifier" && HOOKS.contains(&text(f, source)))
            && file.asserts(*n, HELPER_DEPTH)
    });
    if hooks_assert {
        return Vec::new();
    }
    nodes
        .into_iter()
        .filter_map(|n| test_without_assertion(&file, &test_names, n))
        .collect()
}

/// What the file binds: its imports, its function declarations, and which names it declares.
struct File<'t, 's> {
    source: &'s str,
    /// The other files of the repository (`None` in a unit test).
    repo: Option<&'s EcmaRepo<'s>>,
    /// An end-to-end test, whose steps live in page objects.
    is_e2e: bool,
    /// The test file's own path, which relative specifiers resolve against.
    path: &'s str,
    /// Local name → module specifier, for named, default and namespace imports.
    imports: HashMap<String, String>,
    /// Local name → the original exported name, for named imports.
    imported_as: HashMap<String, String>,
    /// Function bodies by the name the file declares them under (several when the name is
    /// declared more than once, in different scopes).
    functions: HashMap<String, Vec<Node<'t>>>,
    /// Every name the file declares (outside imports).
    declared: HashSet<String>,
    /// Every name a pattern without renaming takes out of an object.
    destructured: HashSet<String>,
}

impl<'t, 's> File<'t, 's> {
    fn read(
        path: &'s str,
        tree: &'t Tree,
        source: &'s str,
        repo: Option<&'s EcmaRepo<'s>>,
    ) -> Self {
        let mut imports = HashMap::new();
        let mut imported_as = HashMap::new();
        for (local, binding) in import_bindings(tree, source) {
            imported_as.insert(local.clone(), binding.origin);
            imports.insert(local, binding.specifier);
        }
        for (local, specifier) in namespace_imports(tree, source) {
            imports.insert(local, specifier);
        }
        let root = tree.root_node();
        for (local, original, specifier) in required_bindings(root, source) {
            imported_as.insert(local.clone(), original);
            imports.insert(local, specifier);
        }
        let mut functions: HashMap<String, Vec<Node<'t>>> = HashMap::new();
        let mut declared = HashSet::new();
        let mut destructured = HashSet::new();
        for node in descendants(root) {
            if node.kind() == "shorthand_property_identifier_pattern" {
                destructured.insert(text(node, source).to_string());
            }
            if node.kind() != "identifier" || !is_binding_position(node) {
                continue;
            }
            let name = text(node, source);
            if imports.contains_key(name) && in_import(node) {
                continue;
            }
            declared.insert(name.to_string());
            let Some(parent) = node.parent() else {
                continue;
            };
            let function = match parent.kind() {
                "function_declaration" => Some(parent),
                "variable_declarator" => parent
                    .child_by_field_name("value")
                    .filter(|v| is_function_like(*v)),
                _ => None,
            };
            if let Some(body) = function.and_then(|f| f.child_by_field_name("body")) {
                functions.entry(name.to_string()).or_default().push(body);
            }
        }
        let lower = path.to_ascii_lowercase();
        Self {
            source,
            repo,
            is_e2e: E2E_MARKS.iter().any(|m| lower.contains(m)),
            path,
            imports,
            imported_as,
            functions,
            declared,
            destructured,
        }
    }

    /// The names that declare a test in this file, or `None` when the file declares or imports
    /// one of them from somewhere other than a test framework (a custom `test` may assert).
    fn test_names(&self) -> Option<HashSet<&'static str>> {
        let mut names = HashSet::new();
        for name in TEST_NAMES {
            if self.declared.contains(*name) {
                return None;
            }
            if let Some(specifier) = self.imports.get(*name) {
                if !TEST_MODULES.contains(&specifier.as_str()) {
                    return None;
                }
            }
            names.insert(*name);
        }
        Some(names)
    }

    /// Whether `node`'s subtree holds an assertion (see the module doc of the checker),
    /// following same-file helpers to `depth`.
    fn asserts(&self, node: Node<'_>, depth: usize) -> bool {
        descendants(node).into_iter().any(|n| match n.kind() {
            "throw_statement" => true,
            // `x.should.equal(1)`, `sinon.assert.calledOnce(spy)`.
            "member_expression" => n
                .child_by_field_name("property")
                .is_some_and(|p| names_an_assertion(text(p, self.source))),
            "call_expression" => self.call_asserts(n, depth),
            _ => false,
        })
    }

    fn call_asserts(&self, call: Node<'_>, depth: usize) -> bool {
        let Some(callee) = call.child_by_field_name("function") else {
            return false;
        };
        let name = match callee.kind() {
            "identifier" => text(callee, self.source),
            "member_expression" => callee
                .child_by_field_name("property")
                .map_or("", |p| text(p, self.source)),
            _ => "",
        };
        if names_an_assertion(name) || ASSERTING_CALLS.contains(&name) || is_throwing_query(name) {
            return true;
        }
        let Some(root) = chain_root(callee) else {
            return false;
        };
        let root_name = text(root, self.source);
        // `assert.equal(...)`, `should.exist(...)` with a global or required assertion object,
        // and an end-to-end driver whose commands fail when the page does not match.
        if names_an_assertion(root_name) || E2E_DRIVERS.contains(&root_name) {
            return true;
        }
        if let Some(specifier) = self.imports.get(root_name) {
            let original = self.imported_as.get(root_name).map_or("", String::as_str);
            if ASSERTION_MODULES.contains(&specifier.as_str()) || names_an_assertion(original) {
                return true;
            }
            return !is_package(specifier)
                && (self.is_e2e
                    || is_support_module(&resolve_specifier(self.path, specifier))
                    || self
                        .repo
                        .and_then(|r| r.asserts(self.path, specifier))
                        .unwrap_or(false));
        }
        if callee.kind() == "identifier" && depth > 0 {
            if let Some(bodies) = self.functions.get(root_name) {
                return bodies.iter().any(|body| self.asserts(*body, depth - 1));
            }
        }
        // `const login = new LoginPage(); login.submit()` in an end-to-end test.
        self.is_e2e && callee.kind() == "member_expression" && self.declared.contains(root_name)
    }

    /// Whether the body calls something whose code is not seen here and that may be a helper: an
    /// import of the repository that leads nowhere, or a name nothing in the file declares.
    fn calls_the_unseen(&self, body: Node<'_>) -> bool {
        descendants(body)
            .into_iter()
            .filter(|n| n.kind() == "call_expression")
            .filter_map(|n| n.child_by_field_name("function").and_then(chain_root))
            .any(|root| {
                let name = text(root, self.source);
                if let Some(specifier) = self.imports.get(name) {
                    return !is_package(specifier)
                        && self
                            .repo
                            .is_some_and(|r| r.asserts(self.path, specifier).is_none());
                }
                !self.declared.contains(name)
                    && !self.binds(name)
                    && !KNOWN_GLOBALS.contains(&name)
                    && !HOOKS.contains(&name)
            })
    }

    /// A destructured name (`const { getByRole } = render(..)`), which [`Self::declared`] leaves
    /// out.
    fn binds(&self, name: &str) -> bool {
        self.destructured.contains(name)
    }

    /// Whether the test runs something and says in its title that it shows only that this does
    /// not fail.
    fn is_named_for_no_failure(&self, title: &str, body: Node<'_>) -> bool {
        let nodes = descendants(body);
        let runs = nodes.iter().any(|n| {
            matches!(
                n.kind(),
                "call_expression" | "new_expression" | "jsx_element" | "jsx_self_closing_element"
            )
        });
        let imports = nodes.iter().any(|n| {
            n.kind() == "call_expression"
                && n.child_by_field_name("function").is_some_and(|f| {
                    f.kind() == "import" || matches!(text(f, self.source), "require" | "import")
                })
        });
        (runs && says_nothing_fails(title)) || (imports && says_it_imports(title))
    }
}

/// Testing Library queries that throw when nothing matches.
fn is_throwing_query(name: &str) -> bool {
    ["getBy", "getAllBy", "findBy", "findAllBy"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// A bare package specifier (`react`, `@testing-library/react`), as opposed to a relative path
/// or an alias into the repository (`./helpers`, `@/test-utils`, `~/support`).
fn is_package(specifier: &str) -> bool {
    !specifier.starts_with(['.', '/', '~', '#']) && !specifier.starts_with("@/")
}

/// A relative specifier resolved against the folder of the file that imports it
/// (`tests/orders.test.ts` + `./scenarios` gives `tests/scenarios`); any other specifier as is.
fn resolve_specifier(from: &str, specifier: &str) -> String {
    if !specifier.starts_with('.') {
        return specifier.to_string();
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for segment in specifier.split('/') {
        match segment {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// The bindings of `const x = require('m')`, `const { a, b: c } = require('m')` and
/// `const x = require('m').y`, as (local name, exported name, specifier).
fn required_bindings(root: Node<'_>, source: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for declarator in descendants(root) {
        if declarator.kind() != "variable_declarator" {
            continue;
        }
        let (Some(pattern), Some(value)) = (
            declarator.child_by_field_name("name"),
            declarator.child_by_field_name("value"),
        ) else {
            continue;
        };
        let Some(specifier) = required_specifier(value, source) else {
            continue;
        };
        match pattern.kind() {
            "identifier" => {
                let name = text(pattern, source).to_string();
                out.push((name.clone(), name, specifier));
            }
            "object_pattern" => {
                for member in named_children(pattern) {
                    match member.kind() {
                        "shorthand_property_identifier_pattern" => {
                            let name = text(member, source).to_string();
                            out.push((name.clone(), name, specifier.clone()));
                        }
                        "pair_pattern" => {
                            let key = member.child_by_field_name("key");
                            let local = member
                                .child_by_field_name("value")
                                .filter(|v| v.kind() == "identifier");
                            if let (Some(key), Some(local)) = (key, local) {
                                out.push((
                                    text(local, source).to_string(),
                                    text(key, source).to_string(),
                                    specifier.clone(),
                                ));
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// `m` for `require('m')`, `require('m').y` and `(await? require('m'))`-style wrappers.
fn required_specifier(value: Node<'_>, source: &str) -> Option<String> {
    let mut current = value;
    loop {
        match current.kind() {
            "member_expression" => current = current.child_by_field_name("object")?,
            "parenthesized_expression" => current = current.named_child(0)?,
            "call_expression" => break,
            _ => return None,
        }
    }
    let callee = current.child_by_field_name("function")?;
    if callee.kind() != "identifier" || text(callee, source) != "require" {
        return None;
    }
    let args = named_children(current.child_by_field_name("arguments")?);
    let first = args.first().filter(|a| a.kind() == "string")?;
    Some(text(*first, source).trim_matches(['"', '\'']).to_string())
}

/// The leftmost identifier of a callee chain: `expect` in `expect(x).not.toBe`, `h` in `h.check`.
fn chain_root(callee: Node<'_>) -> Option<Node<'_>> {
    let mut current = callee;
    loop {
        current = match current.kind() {
            "identifier" => return Some(current),
            "member_expression" | "subscript_expression" => {
                current.child_by_field_name("object")?
            }
            "call_expression" => current.child_by_field_name("function")?,
            "parenthesized_expression" | "await_expression" | "non_null_expression" => {
                current.named_child(0)?
            }
            _ => return None,
        };
    }
}

fn in_import(node: Node<'_>) -> bool {
    let mut current = node.parent();
    while let Some(n) = current {
        if n.kind() == "import_statement" {
            return true;
        }
        current = n.parent();
    }
    false
}

/// The test a call declares, when it is a running test with a parameterless callback and no
/// assertion.
fn test_without_assertion(
    file: &File<'_, '_>,
    test_names: &HashSet<&str>,
    call: Node<'_>,
) -> Option<Finding> {
    if call.kind() != "call_expression" {
        return None;
    }
    let callee = call.child_by_field_name("function")?;
    let declared_name = match callee.kind() {
        "identifier" => text(callee, file.source),
        "member_expression" => {
            let object = callee.child_by_field_name("object")?;
            let property = text(callee.child_by_field_name("property")?, file.source);
            if object.kind() != "identifier" || !RUNNING_MODIFIERS.contains(&property) {
                return None;
            }
            text(object, file.source)
        }
        _ => return None,
    };
    if !test_names.contains(declared_name) {
        return None;
    }
    let args = named_children(call.child_by_field_name("arguments")?);
    let (title, callback) = (args.first()?, args.last()?);
    if args.len() < 2
        || !matches!(title.kind(), "string" | "template_string")
        || !matches!(callback.kind(), "arrow_function" | "function_expression")
        || callback.child_by_field_name("parameter").is_some()
        || callback
            .child_by_field_name("parameters")
            .is_none_or(|p| !named_children(p).is_empty())
        || in_skipped_suite(call, file.source)
    {
        return None;
    }
    let body = callback.child_by_field_name("body")?;
    let title = text(*title, file.source);
    if file.asserts(body, HELPER_DEPTH)
        || only_renders(body, file.source)
        || file.is_named_for_no_failure(title, body)
        || skips_itself(body, file.source)
        // A line the compiler must reject is the check.
        || text(body, file.source).contains("@ts-expect-error")
    {
        return None;
    }
    let empty = body.kind() == "statement_block" && named_children(body).is_empty();
    let subject = format!("The test {} (line {})", short(title), line(call));
    Some(Finding {
        line: line(call),
        name: title
            .trim_matches(|c| c == '"' || c == '\'' || c == '`')
            .to_string(),
        message: message(&subject, empty),
        grade: if file.calls_the_unseen(body) {
            ViolationGrade::Review
        } else {
            ViolationGrade::Defect
        },
    })
}

/// `this.skip()`, `test.skip()` as a statement of the test itself.
fn skips_itself(body: Node<'_>, source: &str) -> bool {
    named_children(body).into_iter().any(|statement| {
        statement.kind() == "expression_statement"
            && named_children(statement).first().is_some_and(|call| {
                call.kind() == "call_expression"
                    && call
                        .child_by_field_name("function")
                        .is_some_and(|f| text(f, source).ends_with(".skip"))
            })
    })
}

/// Whether every call in `body` renders a component and there is at least one: the test is a
/// smoke test that fails when the render throws.
fn only_renders(body: Node<'_>, source: &str) -> bool {
    let calls: Vec<Node<'_>> = descendants(body)
        .into_iter()
        .filter(|n| n.kind() == "call_expression")
        .collect();
    !calls.is_empty()
        && calls.iter().all(|call| {
            let Some(callee) = call.child_by_field_name("function") else {
                return false;
            };
            let name = match callee.kind() {
                "identifier" => text(callee, source),
                "member_expression" => callee
                    .child_by_field_name("property")
                    .map_or("", |p| text(p, source)),
                _ => "",
            };
            RENDER_CALLS.contains(&name)
        })
}

/// A test title as quoted in a message, cut at 80 characters.
fn short(title: &str) -> String {
    let trimmed = title.trim_matches(|c| c == '"' || c == '\'' || c == '`');
    let cut: String = trimmed.chars().take(80).collect();
    if cut.len() < trimmed.len() {
        format!("\"{cut}...\"")
    } else {
        format!("\"{cut}\"")
    }
}

/// Inside `describe.skip(...)`, `xdescribe(...)` and the like.
fn in_skipped_suite(call: Node<'_>, source: &str) -> bool {
    let mut current = call.parent();
    while let Some(n) = current {
        if n.kind() == "call_expression" {
            if let Some(callee) = n.child_by_field_name("function") {
                if SKIPPED_SUITES.contains(&text(callee, source)) {
                    return true;
                }
            }
        }
        current = n.parent();
    }
    false
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn relative_specifiers_resolve_against_the_importing_folder() {
        assert_eq!(
            resolve_specifier("tests/a.test.ts", "./scenarios"),
            "tests/scenarios"
        );
        assert_eq!(
            resolve_specifier("src/__tests__/a.test.ts", "../orders"),
            "src/orders"
        );
        assert_eq!(resolve_specifier("a.test.ts", "./helpers"), "helpers");
        assert_eq!(resolve_specifier("src/a.test.ts", "react"), "react");
        assert_eq!(resolve_specifier("src/a.test.ts", "@/testing"), "@/testing");
    }

    #[test]
    fn a_framework_import_keeps_the_test_names_and_a_local_one_drops_them() {
        let read = |src: &str| {
            let tree = parse_path("a.test.ts", src).expect("parses");
            File::read("a.test.ts", &tree, src, None)
                .test_names()
                .is_some()
        };
        assert!(read("import { it, test } from 'vitest';\n"));
        assert!(read("const x = 1;\n"));
        assert!(!read("import { test } from './fixtures';\n"));
        assert!(!read("function it(name, fn) { fn(); }\n"));
    }
}

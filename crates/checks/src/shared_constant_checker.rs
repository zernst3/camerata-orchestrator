//! `SharedConstantChecker`: the deterministic detector for `ARCH-SHARED-CONSTANT-1` ("a domain
//! value has one named home"). The algorithm and its false-positive traps are specified in
//! `docs/design/2026-10-21_w29-detector-implementation.md` ("ARCH-SHARED-CONSTANT-1: the
//! algorithm and its traps"); this module implements that version.
//!
//! Registered in [`crate::arch_checker::all_checkers`] together with the corpus rule
//! `crates/rules/principles/universal/arch-shared-constant-1.toml` (`universal` domain).
//!
//! # The definition is deliberately narrow
//!
//! The rule's value is "`X` is written as a bare literal in N files". The whole difficulty is
//! deciding, deterministically, which `X` are *domain* values and which are the protocol, the
//! framework, the styling or the test data. Owner ruling, 2026-10-21 (recorded in
//! `docs/decisions/2026-10-28_consistency_rules_scope.md`): only four shapes qualify, and widening
//! happens one shape at a time, each with its own safe twins.
//!
//! - **S1** a separated lowercase token (`orders-high`, `user:signup`, `uploads/avatars`),
//! - **S2** a route template (`/api/v1/orders`, `/orders/:id`),
//! - **S3** a multi-word SCREAMING_SNAKE token (`ORDER_CREATED`),
//! - **N1** a decimal rate strictly between 0 and 1, never 0.5 / 0.25 / 0.75, and only where
//!   every bare copy is an operand of arithmetic (`total * 0.12`).
//!
//! Dotted keys, snake_case strings, single words and every integer are out of scope: no
//! deterministic guard separates their domain uses from their protocol, schema and styling uses.
//!
//! # How it decides
//!
//! 1. Every source file that survives the file-level exclusions (tests, config, migrations,
//!    scripts, generated code, declaration files, committed build output) is read with
//!    [`crate::extract::literals`]. Each literal that has one of the four shapes becomes an
//!    occurrence, grouped by `(language family, kind, value)`. A TypeScript client and a Python
//!    server writing the same route share a contract, not a constant, so a group never mixes
//!    families.
//! 2. **Value-level disqualifiers** remove a value entirely when ANY of its occurrences shows
//!    it is something else: an i18n key, a class name, an environment variable name, a typed
//!    enum member, an import specifier, an HTTP protocol token, a logger name, a query-builder
//!    fragment, a DOM event name. One occurrence is enough, because the same text in one place
//!    being a translation key means the other places cannot be told apart from it.
//! 3. **Occurrence-level exclusions** drop single occurrences (an object key, a subscript, an
//!    attribute that is not a route, a CSS property's value) while the value survives.
//! 4. A **home** is an occurrence that is the initializer of a module-level constant (through
//!    objects, arrays and `as const`). Everything else is a **bare** copy; a file that holds a
//!    home contributes no bare copies of that value.
//!    A route in a link, a redirect, a request or a matcher is no copy, nor is a query key of a
//!    client-side data library: the rule calls both correct.
//! 5. A value is flagged when it has no home and is bare in at least two files, or has a home
//!    and is bare in at least one other file. Two homes with no bare copy is not a finding in
//!    v1 (owner ruling, same date).
//! 6. It is a [`ViolationGrade::Defect`] only when two of those places name the same kind of
//!    thing ([`meaning`]). Otherwise the places may be equal by chance, which the rule calls not
//!    determined, and the finding is held as [`ViolationGrade::Review`]. A rate always is.
//!
//! # Documented limits (all false-negative, by design)
//!
//! See section 6 of the design doc. In short: dotted, snake_case, single-word and integer
//! values are never flagged; values inside Rust macro bodies, interpolated strings and
//! concatenations are invisible; cross-language repeats are not findings; a value touched once
//! by an i18n, class-name, environment, logger or header call is excluded everywhere.
//!
//! # Severity
//!
//! Always [`SEVERITY_MEDIUM`]: the checker contract forbids emitting `low`. The corpus rule
//! declares `max_severity = "low"`, which the report export clamps down to.

mod meaning;

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use meaning::{
    is_correct_here, is_typed_here, kinds_named, names_an_outside_service, shared_kind, Kinds,
};

use crate::extract::{self, LiteralCtx, LiteralKind, SourceLang};

pub const RULE_SHARED_CONSTANT: &str = "ARCH-SHARED-CONSTANT-1";

const RULE_IDS: &[&str] = &[RULE_SHARED_CONSTANT];

/// The source files the literal extractor reads, plus the translation catalogues the i18n
/// guard (V1) scans for keys. The Layer-2 runner only loads files matching the armed checkers'
/// interest globs, so the catalogue directories must be declared here too.
const INTEREST_GLOBS: &[&str] = &[
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.mjs",
    "**/*.cjs",
    "**/*.py",
    "**/*.rs",
    // Package manifests: they mark where one package ends and the next begins.
    "**/package.json",
    "**/pyproject.toml",
    "**/Cargo.toml",
    "**/locales/**/*.json",
    "**/locales/**/*.yaml",
    "**/locales/**/*.yml",
    "**/i18n/**/*.json",
    "**/i18n/**/*.yaml",
    "**/i18n/**/*.yml",
    "**/lang/**/*.json",
    "**/lang/**/*.yaml",
    "**/lang/**/*.yml",
    "**/langs/**/*.json",
    "**/langs/**/*.yaml",
    "**/langs/**/*.yml",
    "**/translations/**/*.json",
    "**/translations/**/*.yaml",
    "**/translations/**/*.yml",
    "**/messages/**/*.json",
    "**/messages/**/*.yaml",
    "**/messages/**/*.yml",
    "**/intl/**/*.json",
    "**/intl/**/*.yaml",
    "**/intl/**/*.yml",
];

pub struct SharedConstantChecker;

impl ArchChecker for SharedConstantChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let emitted = extract::paths::emitted_js_paths(repo.files);
        let roots = PackageRoots::new(repo.files);
        let mut index: HashMap<Key, Group<'_>> = HashMap::new();
        let mut typed: HashSet<(Family, String)> = HashSet::new();
        for (path, content) in repo.files {
            let Some(lang) = extract::lang_for_path(path) else {
                continue;
            };
            let usage = classify_file(path, content, &emitted);
            let family = family_of(lang);
            if usage == FileUse::Skipped {
                // Generated types and declaration files still say which values a type holds.
                if !extract::paths::is_test_path(path) && !emitted.contains(path.as_str()) {
                    typed.extend(
                        extract::literals(lang, content)
                            .into_iter()
                            .filter(|l| is_typed_here(&l.ctx))
                            .map(|l| (family, l.value)),
                    );
                }
                continue;
            }
            let root = roots.of(path);
            for literal in extract::literals(lang, content) {
                // A class body the walker cannot name is neither a home nor a copy, and a
                // configuration file contributes the constants it defines but never a copy.
                if literal.ctx.unattributed
                    || (usage == FileUse::HomesOnly && literal.ctx.module_const.is_none())
                {
                    continue;
                }
                let Some(shape) = shape_of(literal.kind, &literal.value) else {
                    continue;
                };
                if is_typed_here(&literal.ctx) {
                    typed.insert((family, literal.value.clone()));
                }
                let kind = literal.kind;
                let group = match index.entry((family, root.clone(), kind, literal.value)) {
                    Entry::Occupied(e) => e.into_mut(),
                    Entry::Vacant(e) => {
                        // A protocol or style token is protocol or style text wherever it
                        // appears, so it is decided once per distinct value and the value
                        // collects nothing.
                        let protocol =
                            kind == LiteralKind::Str && is_protocol_or_style_value(&e.key().3);
                        e.insert(Group {
                            shape,
                            protocol,
                            occurrences: Vec::new(),
                        })
                    }
                };
                if !group.protocol {
                    group.occurrences.push(Occurrence {
                        file: path,
                        line: literal.line,
                        ctx: literal.ctx,
                    });
                }
            }
        }
        let locale_keys = collect_locale_keys(repo.files);
        let mut out: Vec<ArchViolation> = index
            .into_iter()
            .filter(|(_, group)| !group.protocol)
            // The type checker compares the copies with the type, in whichever package it sits.
            .filter(|((family, _, _, value), group)| {
                group.shape == Shape::Route || !typed.contains(&(*family, value.clone()))
            })
            .filter_map(|((_, _, kind, value), group)| judge(&value, kind, &group, &locale_keys))
            .collect();
        out.sort_by(|a, b| {
            (a.file.as_str(), a.line, a.message.as_str()).cmp(&(
                b.file.as_str(),
                b.line,
                b.message.as_str(),
            ))
        });
        out
    }
}

// ─── packages ───────────────────────────────────────────────────────────────────────────

/// Top-level directories that conventionally hold one package per child directory.
const PACKAGE_CONTAINERS: &[&str] = &[
    "apps", "packages", "services", "libs", "crates", "modules", "projects",
];

/// Where one package ends and the next begins. A value is compared only within one package: two
/// apps of a monorepo cannot share a constant unless a shared package exists, so a route or a
/// queue name they both write is two decisions, not one repeated literal. A package is the
/// nearest directory holding a `package.json`, `pyproject.toml` or `Cargo.toml` (below the
/// repository root), else the child directory of a conventional monorepo container
/// (`apps/web`), else the whole repository.
struct PackageRoots {
    manifest_dirs: HashSet<String>,
}

impl PackageRoots {
    fn new(files: &[(String, String)]) -> Self {
        let manifest_dirs = files
            .iter()
            .filter_map(|(path, _)| {
                let (dir, base) = path.rsplit_once('/')?;
                matches!(base, "package.json" | "pyproject.toml" | "Cargo.toml")
                    .then(|| dir.to_string())
            })
            .collect();
        Self { manifest_dirs }
    }

    fn of(&self, path: &str) -> String {
        // Edge functions, and scripts served as they are, are programs of their own: the app
        // cannot import from them, nor they from the app.
        if let Some(at) = path.find("supabase/functions/") {
            return path[..at + "supabase/functions".len()].to_string();
        }
        if let Some(at) = path
            .find("public/")
            .filter(|at| *at == 0 || path.as_bytes()[at - 1] == b'/')
        {
            return path[..at + "public".len()].to_string();
        }
        let mut dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        while !dir.is_empty() {
            if self.manifest_dirs.contains(dir) {
                return dir.to_string();
            }
            dir = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
        let mut segments = path.split('/');
        match (segments.next(), segments.next(), segments.next()) {
            (Some(container), Some(package), Some(_))
                if PACKAGE_CONTAINERS.contains(&container) =>
            {
                format!("{container}/{package}")
            }
            _ => String::new(),
        }
    }
}

// ─── the index ──────────────────────────────────────────────────────────────────────────

/// A value is only ever compared within one language family: a TypeScript client and a Python
/// server writing the same route share a contract, not a constant, and "export one constant" is
/// not a fix across languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Family {
    Ecma,
    Python,
    Rust,
}

fn family_of(lang: SourceLang) -> Family {
    match lang {
        SourceLang::TypeScript | SourceLang::Tsx | SourceLang::JavaScript => Family::Ecma,
        SourceLang::Python => Family::Python,
        SourceLang::Rust => Family::Rust,
    }
}

/// `(language family, package root, kind, value)`.
type Key = (Family, String, LiteralKind, String);

/// One place a value is written.
struct Occurrence<'a> {
    file: &'a str,
    line: usize,
    ctx: LiteralCtx,
}

struct Group<'a> {
    shape: Shape,
    /// The value is protocol, style, platform or path text (decided once, from the value alone).
    protocol: bool,
    occurrences: Vec<Occurrence<'a>>,
}

// ─── the guards that read an occurrence's context ────────────────────────────────────────

/// V1: call names that look a message up by key.
const I18N_CALLEES: &[&str] = &[
    "t",
    "$t",
    "i18n",
    "i18next",
    "translate",
    "tr",
    "gettext",
    "ngettext",
    "pgettext",
    "_",
    "__",
    "formatMessage",
    "defineMessage",
    "useTranslation",
];

/// V2: JSX attributes whose value is a class name or an element id.
const CLASS_ATTRS: &[&str] = &["className", "class", "classList", "id", "htmlFor", "for"];

/// V2: calls whose arguments are class names or style text.
const CLASS_CALLEES: &[&str] = &[
    "cn",
    "cx",
    "clsx",
    "classnames",
    "classNames",
    "cva",
    "tv",
    "twMerge",
    "twJoin",
    "tw",
    "css",
    "styled",
    "keyframes",
    "createGlobalStyle",
    "sx",
];

/// V3: calls that read an environment variable by name.
const ENV_CALLEES: &[&str] = &[
    "getenv",
    "env",
    "var",
    "var_os",
    "environ",
    "option_env",
    "set_var",
    "remove_var",
    "setdefault",
    "putenv",
    "unsetenv",
    // python-decouple's `config('NAME')`.
    "config",
];

/// V3: receivers that are the process environment or Django's request metadata.
const ENV_RECEIVER_SUFFIXES: &[&str] = &["env", "environ", "META"];

/// V6: request and response objects whose `get`/`set` verbs take a header name.
const HEADER_RECEIVERS: &[&str] = &["req", "res", "request", "response", "headers"];

/// Scope decision B: calls whose string argument is a Django URL name (`orders:detail`).
const URL_NAME_CALLEES: &[&str] = &["reverse", "reverse_lazy", "redirect", "resolve_url"];

/// V6: calls that take a header name directly.
const HEADER_CALLEES: &[&str] = &["setHeader", "getHeader", "header", "headers"];

/// V6: verbs that take a header name when the receiver is a headers object.
const HEADER_VERBS: &[&str] = &["get", "set", "has", "append", "delete", "insert"];

/// V9: calls whose argument names a logger or a tracing span.
const LOGGER_CALLEES: &[&str] = &[
    "getLogger",
    "get_logger",
    "child",
    "logger",
    "span",
    "instrument",
    "trace_span",
    "info_span",
    "debug_span",
    // OpenTelemetry and Sentry span and tag names.
    "start_as_current_span",
    "start_span",
    "startSpan",
    "startActiveSpan",
    "setTag",
    "set_tag",
    "setAttribute",
    "set_attribute",
];

/// V10: calls whose argument is a query fragment or a column path.
const SQL_CALLEES: &[&str] = &[
    "sql", "raw", "query", "execute", "prepare", "select", "insert", "update", "delete", "where",
    "orderBy", "groupBy",
];

/// DOM lookups whose string argument is an element id, a class name or a selector.
const DOM_QUERY_CALLEES: &[&str] = &[
    "getElementById",
    "querySelector",
    "querySelectorAll",
    "closest",
    "matches",
    "getElementsByClassName",
    "getElementsByName",
];

/// V11: calls that subscribe to, or emit, an event.
const EVENT_CALLEES: &[&str] = &[
    "addEventListener",
    "removeEventListener",
    "on",
    "once",
    "off",
    "emit",
];

/// V11: DOM and runtime event names. Custom colon and kebab names (`order:created`) are the
/// rule's own subject and are not here.
const DOM_EVENTS: &[&str] = &[
    "click",
    "change",
    "input",
    "submit",
    "keydown",
    "keyup",
    "resize",
    "scroll",
    "load",
    "error",
    "exit",
    "SIGTERM",
    "SIGINT",
    "uncaughtException",
    "unhandledRejection",
    "message",
    "connection",
    "close",
    "data",
    "end",
];

/// Value-level disqualifiers V1 to V11: one occurrence anywhere in the family that shows the
/// value is something other than a domain constant removes the value entirely. Numbers have
/// none: the rate shape is guarded by its arithmetic requirement instead.
fn context_disqualifies(shape: Shape, value: &str, ctx: &LiteralCtx) -> bool {
    if shape == Shape::Rate {
        return false;
    }
    let callee = ctx.callee.as_deref().unwrap_or("");
    let chain = ctx.callee_chain.as_deref().unwrap_or("");
    let in_callees = |list: &[&str]| list.contains(&callee);
    // V1 i18n keys.
    if in_callees(I18N_CALLEES) {
        return true;
    }
    // V2 class names and style text.
    if ctx
        .jsx_attr
        .as_deref()
        .is_some_and(|a| CLASS_ATTRS.contains(&a))
        || in_callees(CLASS_CALLEES)
        || chain.contains("classList")
    {
        return true;
    }
    // V3 environment variable names (the SCREAMING_SNAKE shape): read by name through a call
    // (`getenv`, `config`, `set_var`), through a receiver that is the environment (any verb:
    // `Deno.env.get`, `os.environ.setdefault`, `request.META.get`), or by subscript.
    if shape == Shape::ScreamingSnake
        && (in_callees(ENV_CALLEES)
            || ends_with_any(call_receiver(chain), ENV_RECEIVER_SUFFIXES)
            || (ctx.subscript
                && ctx
                    .subscript_receiver
                    .as_deref()
                    .is_some_and(|r| ends_with_any(r, ENV_RECEIVER_SUFFIXES)))
            || ctx.value_of_key.as_deref() == Some("env"))
    {
        return true;
    }
    // V4 typed enum members (the token and SCREAMING_SNAKE shapes): the type IS the home.
    if shape != Shape::Route && ctx.type_position {
        return true;
    }
    // V5 import specifiers.
    if ctx.import_specifier {
        return true;
    }
    // V6 header names, by the call that takes them.
    if in_callees(HEADER_CALLEES)
        || (in_callees(HEADER_VERBS)
            && (chain.to_ascii_lowercase().contains("header")
                || last_segment(call_receiver(chain))
                    .is_some_and(|r| HEADER_RECEIVERS.contains(&r))))
    {
        return true;
    }
    // Scope decision B: a Django URL name. A route passed to `redirect('/login')` is a route.
    if shape != Shape::Route && in_callees(URL_NAME_CALLEES) {
        return true;
    }
    // DOM protocol: an element id or selector, and a jQuery selector (`#id`, `.class`, `[attr]`).
    if in_callees(DOM_QUERY_CALLEES)
        || (matches!(callee, "$" | "jQuery") && value.starts_with(['#', '.', '[']))
    {
        return true;
    }
    // V9 logger and span names, V10 query fragments.
    if in_callees(LOGGER_CALLEES) || in_callees(SQL_CALLEES) {
        return true;
    }
    // V11 DOM and runtime event names.
    in_callees(EVENT_CALLEES) && DOM_EVENTS.contains(&value)
}

/// The receiver part of a callee chain: `Deno.env` for `Deno.env.get`, `std::env` for
/// `std::env::set_var`, empty for a bare call.
fn call_receiver(chain: &str) -> &str {
    let dot = chain.rfind('.');
    let path = chain.rfind("::");
    match (dot, path) {
        // `p > d` and `p >= d` are the same: `d` indexes a `.` and `p` a `:`, so they never coincide.
        (Some(d), Some(p)) if p > d => &chain[..p],
        (Some(d), _) => &chain[..d],
        (None, Some(p)) => &chain[..p],
        (None, None) => "",
    }
}

fn last_segment(receiver: &str) -> Option<&str> {
    receiver
        .rsplit(['.', ':'])
        .next()
        .filter(|segment| !segment.is_empty())
}

fn ends_with_any(text: &str, suffixes: &[&str]) -> bool {
    suffixes.iter().any(|suffix| text.ends_with(suffix))
}

/// Occurrence-level exclusions O1 to O5: this occurrence is not counted; the value survives.
fn occurrence_excluded(shape: Shape, _value: &str, ctx: &LiteralCtx) -> bool {
    // O1 a module specifier; O2 a wire-format or build-feature name in an attribute (a route in
    // an attribute IS a route definition and counts); O3 a key of the data's schema; O4 the
    // value of a CSS property.
    ctx.import_specifier
        || (ctx.attribute && shape != Shape::Route)
        // An HTML attribute value (`autoComplete`, `type`, `name`, `data-testid`) is markup,
        // except a route in `href` or `to`.
        || (ctx.jsx_attr.is_some() && shape != Shape::Route)
        // A member of a type is the type's, not a copy (a constant that IS the type, such as an
        // enum member, stays a home).
        || (ctx.type_position && ctx.module_const.is_none())
        || ctx.object_key
        || ctx.subscript
        // O5 a place where the rule calls the value correct: a route in a link, a query key.
        || is_correct_here(shape, ctx)
        || ctx.value_of_key.as_deref().is_some_and(is_css_property)
}

// ─── translation catalogues (V1's second half) ──────────────────────────────────────────

/// Directories that hold translation catalogues.
const CATALOGUE_DIRS: &[&str] = &[
    "locales",
    "i18n",
    "lang",
    "langs",
    "translations",
    "messages",
    "intl",
];

/// Every key found in a translation catalogue under one of [`CATALOGUE_DIRS`]: a cheap text
/// scan for `"key":` in JSON and `key:` in YAML. A value that is a catalogue key is a message
/// id, whichever call reads it.
fn collect_locale_keys(files: &[(String, String)]) -> HashSet<String> {
    let mut keys = HashSet::new();
    for (path, content) in files {
        let lower = path.to_ascii_lowercase();
        let mut segments: Vec<&str> = lower.split('/').collect();
        let Some(base) = segments.pop() else {
            continue;
        };
        if !segments.iter().any(|s| CATALOGUE_DIRS.contains(s)) {
            continue;
        }
        if base.ends_with(".json") {
            json_keys(content, &mut keys);
        } else if base.ends_with(".yaml") || base.ends_with(".yml") {
            yaml_keys(content, &mut keys);
        }
    }
    keys
}

/// Strings in `text` that are followed (after optional whitespace) by a colon.
fn json_keys(text: &str, out: &mut HashSet<String>) {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut key = String::new();
        let mut closed = false;
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        key.push(escaped);
                    }
                }
                '"' => {
                    closed = true;
                    break;
                }
                other => key.push(other),
            }
        }
        if !closed {
            return;
        }
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if chars.peek() == Some(&':') {
            out.insert(key);
        }
    }
}

/// The key on each `key: value` line, quoted or bare, with list dashes ignored.
fn yaml_keys(text: &str, out: &mut HashSet<String>) {
    for line in text.lines() {
        let mut rest = line.trim_start();
        if rest.starts_with('#') {
            continue;
        }
        while let Some(after) = rest.strip_prefix("- ") {
            rest = after.trim_start();
        }
        let key = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => rest[1..]
                .split_once(quote)
                .and_then(|(key, after)| after.trim_start().starts_with(':').then_some(key)),
            _ => rest
                .split_once(':')
                .filter(|(_, after)| after.is_empty() || after.starts_with(char::is_whitespace))
                .map(|(key, _)| key.trim_end()),
        };
        if let Some(key) = key.filter(|k| !k.is_empty()) {
            out.insert(key.to_string());
        }
    }
}

// ─── the verdict ────────────────────────────────────────────────────────────────────────

/// A module-level constant that holds the value.
struct Home<'a> {
    file: &'a str,
    line: usize,
    name: &'a str,
}

fn judge(
    value: &str,
    kind: LiteralKind,
    group: &Group<'_>,
    locale_keys: &HashSet<String>,
) -> Option<ArchViolation> {
    if group
        .occurrences
        .iter()
        .any(|o| context_disqualifies(group.shape, value, &o.ctx))
    {
        return None;
    }
    if kind == LiteralKind::Str && locale_keys.contains(value) {
        return None;
    }
    let counted: Vec<&Occurrence<'_>> = group
        .occurrences
        .iter()
        .filter(|o| !occurrence_excluded(group.shape, value, &o.ctx))
        .collect();

    // Homes: the initializer of a module-level constant, deduplicated by (file, name) so a
    // constant that lists the value twice is still one home.
    let mut homes: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for o in &counted {
        if let Some(home) = &o.ctx.module_const {
            let line = homes.entry((o.file, home.name.as_str())).or_insert(o.line);
            *line = (*line).min(o.line);
        }
    }
    let mut homes: Vec<Home<'_>> = homes
        .into_iter()
        .map(|((file, name), line)| Home { file, line, name })
        .collect();
    homes.sort_by_key(|h| (h.file, h.line, h.name));
    let home_files: BTreeSet<&str> = homes.iter().map(|h| h.file).collect();

    // Bare copies: everything else, minus the files that hold a home (a module using its own
    // constant's value next to it is not a cross-module copy).
    let bare: Vec<&Occurrence<'_>> = counted
        .iter()
        .copied()
        .filter(|o| o.ctx.module_const.is_none() && !home_files.contains(o.file))
        .collect();
    // A decimal rate is only a rate where it is arithmetic: one bare copy that is not an
    // operand means the number is something else here, and so everywhere.
    if kind == LiteralKind::Number && bare.iter().any(|o| !o.ctx.arithmetic) {
        return None;
    }
    let mut bare_files: BTreeMap<&str, usize> = BTreeMap::new();
    for o in &bare {
        let line = bare_files.entry(o.file).or_insert(o.line);
        *line = (*line).min(o.line);
    }
    let needed = |homes: &[Home<'_>]| if homes.is_empty() { 2 } else { 1 };
    if bare_files.len() < needed(&homes) {
        return None;
    }
    // A fault needs places that name the same kind of thing; then only those are listed. An
    // equal rate may be a tax here and a discount there, and an outside service names its own
    // events.
    let mut kinds: BTreeMap<&str, Kinds> = BTreeMap::new();
    for o in &counted {
        *kinds.entry(o.file).or_default() |= kinds_named(&o.ctx);
    }
    let outside = counted
        .iter()
        .any(|o| names_an_outside_service(o.file, &o.ctx));
    let places: Vec<Kinds> = kinds.values().copied().collect();
    let mut grade = ViolationGrade::Review;
    if let Some(kind) = shared_kind(&places).filter(|_| !outside && group.shape != Shape::Rate) {
        let same = |file: &str| kinds.get(file).is_some_and(|k| k & kind != 0);
        let same_bare: BTreeMap<&str, usize> = bare_files
            .iter()
            .filter(|(file, _)| same(file))
            .map(|(file, line)| (*file, *line))
            .collect();
        let has_home = homes.iter().any(|h| same(h.file));
        if same_bare.len() >= if has_home { 1 } else { 2 } {
            grade = ViolationGrade::Defect;
            bare_files = same_bare;
            homes.retain(|h| same(h.file));
        }
    }
    let (first_file, first_line) = bare_files
        .iter()
        .map(|(f, l)| (*f, *l))
        .min_by_key(|(f, l)| (*f, *l))?;
    Some(ArchViolation {
        grade,
        rule_id: RULE_SHARED_CONSTANT.to_string(),
        file: first_file.to_string(),
        line: first_line,
        object: Some(value.to_string()),
        message: message_for(value, &homes, &bare_files, grade),
        // The corpus rule's `max_severity = "low"` is expected to clamp this at report time;
        // the checker contract forbids emitting `low` directly.
        severity: SEVERITY_MEDIUM,
    })
}

/// The finding text, in the client's voice: what is true, then what to do about it.
fn message_for(
    value: &str,
    homes: &[Home<'_>],
    bare_files: &BTreeMap<&str, usize>,
    grade: ViolationGrade,
) -> String {
    let locations: Vec<String> = bare_files
        .iter()
        .map(|(file, line)| format!("`{file}:{line}`"))
        .collect();
    let list = join_with_and(&locations);
    let count = bare_files.len();
    if grade == ViolationGrade::Review {
        let defs: Vec<String> = homes
            .iter()
            .map(|h| format!("`{}` in `{}:{}`", h.name, h.file, h.line))
            .collect();
        let home = match defs.len() {
            0 => String::new(),
            1 => format!(", and as the constant {}", defs[0]),
            _ => format!(", and as the constants {}", join_with_and(&defs)),
        };
        return format!(
            "`{value}` is written as a bare literal in {count} file{}: {list}{home}. If these \
             places mean the same thing, define the value once as a named constant and import it \
             there. If they are equal by chance (a tax and a discount), or the value comes from \
             outside this code, nothing has to change.",
            if count == 1 { "" } else { "s" },
        );
    }
    match homes {
        [] => format!(
            "`{value}` is written as a bare literal in {count} files: {list}. Give it one home: \
             define it once as a named, exported constant and import that constant at every use, \
             so that changing the value is one edit and a search for the constant's name finds \
             every user."
        ),
        [home] => format!(
            "`{value}` is defined once as the constant `{}` in `{}:{}`, but is written as a bare \
             literal in {count} other file{}: {list}. Import the constant there instead of \
             repeating the value.",
            home.name,
            home.file,
            home.line,
            if count == 1 { "" } else { "s" },
        ),
        many => {
            let defs: Vec<String> = many
                .iter()
                .map(|h| format!("`{}` in `{}:{}`", h.name, h.file, h.line))
                .collect();
            format!(
                "`{value}` is defined as the constants {}, but is also written as a bare literal \
                 in {count} other file{}: {list}. Keep one of those constants as the home and \
                 import it at every use, including where the other definition sits, instead of \
                 repeating the value.",
                join_with_and(&defs),
                if count == 1 { "" } else { "s" },
            )
        }
    }
}

/// `a`, `a and b`, `a, b and c`.
fn join_with_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

// ─── the four value shapes ──────────────────────────────────────────────────────────────

/// Which of the four domain-literal shapes a value has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    /// S1: separated lowercase token.
    Token,
    /// S2: route template.
    Route,
    /// S3: multi-word SCREAMING_SNAKE.
    ScreamingSnake,
    /// N1: decimal rate.
    Rate,
}

/// S1: 4 to 64 characters of `[a-z0-9]` and the separators `- : /` plus `.` inside a segment,
/// split on the separators into at least two non-empty segments; at least one letter overall;
/// and no all-digit segment when a `:` is present (`host:port`).
fn is_separated_token(v: &str) -> bool {
    if !(4..=64).contains(&v.len()) {
        return false;
    }
    if !v.bytes().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b':' | b'/' | b'.')
    }) {
        return false;
    }
    let segments: Vec<&str> = v.split(['-', ':', '/']).collect();
    if segments.len() < 2
        || segments
            .iter()
            .any(|s| s.is_empty() || s.starts_with('.') || s.ends_with('.'))
    {
        return false;
    }
    if !v.bytes().any(|b| b.is_ascii_lowercase()) {
        return false;
    }
    !(v.contains(':')
        && segments
            .iter()
            .any(|s| s.bytes().all(|b| b.is_ascii_digit())))
}

/// S2: `/seg(/seg)+` where the first segment is a lowercase identifier and every later one is
/// an identifier, a `:param`, a `{param}`, a `[param]` or `*`.
fn is_route_template(v: &str) -> bool {
    let Some(rest) = v.strip_prefix('/') else {
        return false;
    };
    let segments: Vec<&str> = rest.split('/').collect();
    if segments.len() < 2 || !is_route_identifier(segments[0]) {
        return false;
    }
    segments[1..].iter().all(|s| {
        is_route_identifier(s)
            || s.strip_prefix(':').is_some_and(is_param_name)
            || s.strip_prefix('{')
                .and_then(|r| r.strip_suffix('}'))
                .is_some_and(is_braced_param)
            || s.strip_prefix('[')
                .and_then(|r| r.strip_suffix(']'))
                .is_some_and(is_braced_param)
            || *s == "*"
    })
}

/// `[a-z][a-z0-9_-]*`.
fn is_route_identifier(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// `[a-z_][a-z0-9_]*`, the name of a `:param`.
fn is_param_name(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `[a-z_]+`, the name inside `{param}` / `[param]`.
fn is_braced_param(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// S3: `^[A-Z][A-Z0-9]*(_[A-Z0-9]+)+$`, 5 to 64 characters.
fn is_screaming_snake(v: &str) -> bool {
    if !(5..=64).contains(&v.len()) {
        return false;
    }
    let words: Vec<&str> = v.split('_').collect();
    words.len() >= 2
        && words.iter().all(|w| {
            !w.is_empty()
                && w.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
        && words[0].as_bytes()[0].is_ascii_uppercase()
}

/// N1: a canonical number strictly between 0 and 1 with at least two significant digits that is
/// not one of the round fractions (`0.5`, `0.25`, `0.75`), which are thresholds and midpoints far
/// more often than rates.
fn is_decimal_rate(canonical: &str) -> bool {
    let in_range = canonical.parse::<f64>().is_ok_and(|n| {
        n > 0.0 && n < 1.0 && ![0.5, 0.25, 0.75].contains(&n) && canonical.contains('.')
    });
    // At least two significant digits (scope decision A): `0.12` and `0.075` are rates; `0.9`,
    // `0.001` and `1e-9` are scales, units and epsilons.
    in_range
        && canonical
            .split_once('.')
            .is_some_and(|(_, fraction)| fraction.trim_start_matches('0').len() >= 2)
}

/// The shape of a literal, or `None` when it has none of the four (the overwhelming case).
fn shape_of(kind: LiteralKind, value: &str) -> Option<Shape> {
    match kind {
        LiteralKind::Number => is_decimal_rate(value).then_some(Shape::Rate),
        LiteralKind::Str => {
            if is_separated_token(value) {
                Some(Shape::Token)
            } else if is_route_template(value) {
                Some(Shape::Route)
            } else if is_screaming_snake(value) {
                Some(Shape::ScreamingSnake)
            } else {
                None
            }
        }
    }
}

// ─── values that are protocol, styling or platform text, whatever their position ────────

/// Tailwind variants and utilities (V2): a value that starts with one is a class name.
const TAILWIND_PREFIXES: &[&str] = &[
    "sm:",
    "md:",
    "lg:",
    "xl:",
    "2xl:",
    "hover:",
    "focus:",
    "active:",
    "disabled:",
    "dark:",
    "group-hover:",
    "peer-",
    "first:",
    "last:",
    "odd:",
    "even:",
    "before:",
    "after:",
    "placeholder:",
    "print:",
    "text-",
    "bg-",
    "border-",
    "p-",
    "px-",
    "py-",
    "pt-",
    "pb-",
    "pl-",
    "pr-",
    "m-",
    "mx-",
    "my-",
    "mt-",
    "mb-",
    "ml-",
    "mr-",
    "w-",
    "h-",
    "min-w-",
    "min-h-",
    "max-w-",
    "max-h-",
    "gap-",
    "space-x-",
    "space-y-",
    "rounded-",
    "font-",
    "items-",
    "justify-",
    "self-",
    "place-",
    "grid-",
    "col-",
    "row-",
    "flex-",
    "shadow-",
    "ring-",
    "opacity-",
    "z-",
    "top-",
    "right-",
    "bottom-",
    "left-",
    "inset-",
    "overflow-",
    "leading-",
    "tracking-",
    "transition-",
    "duration-",
    "ease-",
    "delay-",
    "animate-",
    "scale-",
    "rotate-",
    "translate-",
    "cursor-",
    "select-",
    "outline-",
    "divide-",
    "fill-",
    "stroke-",
    "object-",
    "aspect-",
    "basis-",
    "grow-",
    "shrink-",
    "order-",
    "whitespace-",
    "break-",
    "line-clamp-",
    "list-",
    "decoration-",
    "align-",
    "content-",
    "backdrop-",
    "blur-",
    "accent-",
    "caret-",
    "resize-",
    "scroll-",
    "snap-",
    "touch-",
    "will-change-",
];

/// CSS keyword values that have the S1 shape (V2).
const CSS_KEYWORDS: &[&str] = &[
    "flex-start",
    "flex-end",
    "space-between",
    "space-around",
    "space-evenly",
    "inline-block",
    "inline-flex",
    "border-box",
    "content-box",
    "sans-serif",
    "pre-wrap",
    "break-word",
    "ease-in",
    "ease-out",
    "ease-in-out",
    "row-reverse",
    "column-reverse",
    "no-repeat",
];

/// The standard CSS property names, kebab-case (V2 and O4). A finite list: an unlisted
/// property whose value repeats across files would be reported (the residual risk the design
/// doc states), bounded by the shape rules and the position guards.
const CSS_PROPERTIES: &[&str] = &[
    "align-content",
    "align-items",
    "align-self",
    "all",
    "animation",
    "animation-delay",
    "animation-direction",
    "animation-duration",
    "animation-fill-mode",
    "animation-iteration-count",
    "animation-name",
    "animation-play-state",
    "animation-timing-function",
    "appearance",
    "aspect-ratio",
    "backdrop-filter",
    "backface-visibility",
    "background",
    "background-attachment",
    "background-blend-mode",
    "background-clip",
    "background-color",
    "background-image",
    "background-origin",
    "background-position",
    "background-repeat",
    "background-size",
    "border",
    "border-bottom",
    "border-bottom-color",
    "border-bottom-left-radius",
    "border-bottom-right-radius",
    "border-bottom-style",
    "border-bottom-width",
    "border-collapse",
    "border-color",
    "border-image",
    "border-left",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-radius",
    "border-right",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-spacing",
    "border-style",
    "border-top",
    "border-top-color",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-top-style",
    "border-top-width",
    "border-width",
    "bottom",
    "box-shadow",
    "box-sizing",
    "caption-side",
    "caret-color",
    "clear",
    "clip",
    "clip-path",
    "color",
    "column-count",
    "column-gap",
    "column-rule",
    "column-width",
    "columns",
    "content",
    "counter-increment",
    "counter-reset",
    "cursor",
    "direction",
    "display",
    "empty-cells",
    "fill",
    "filter",
    "flex",
    "flex-basis",
    "flex-direction",
    "flex-flow",
    "flex-grow",
    "flex-shrink",
    "flex-wrap",
    "float",
    "font",
    "font-family",
    "font-feature-settings",
    "font-kerning",
    "font-size",
    "font-size-adjust",
    "font-stretch",
    "font-style",
    "font-variant",
    "font-weight",
    "gap",
    "grid",
    "grid-area",
    "grid-auto-columns",
    "grid-auto-flow",
    "grid-auto-rows",
    "grid-column",
    "grid-column-end",
    "grid-column-start",
    "grid-gap",
    "grid-row",
    "grid-row-end",
    "grid-row-start",
    "grid-template",
    "grid-template-areas",
    "grid-template-columns",
    "grid-template-rows",
    "height",
    "hyphens",
    "image-rendering",
    "inset",
    "isolation",
    "justify-content",
    "justify-items",
    "justify-self",
    "left",
    "letter-spacing",
    "line-height",
    "list-style",
    "list-style-image",
    "list-style-position",
    "list-style-type",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "mask",
    "max-height",
    "max-width",
    "min-height",
    "min-width",
    "mix-blend-mode",
    "object-fit",
    "object-position",
    "opacity",
    "order",
    "orphans",
    "outline",
    "outline-color",
    "outline-offset",
    "outline-style",
    "outline-width",
    "overflow",
    "overflow-wrap",
    "overflow-x",
    "overflow-y",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "page-break-after",
    "page-break-before",
    "page-break-inside",
    "perspective",
    "perspective-origin",
    "place-content",
    "place-items",
    "place-self",
    "pointer-events",
    "position",
    "quotes",
    "resize",
    "right",
    "rotate",
    "row-gap",
    "scale",
    "scroll-behavior",
    "scroll-margin",
    "scroll-padding",
    "scroll-snap-align",
    "scroll-snap-type",
    "shape-outside",
    "tab-size",
    "table-layout",
    "text-align",
    "text-align-last",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-decoration-style",
    "text-indent",
    "text-justify",
    "text-overflow",
    "text-shadow",
    "text-transform",
    "top",
    "touch-action",
    "transform",
    "transform-origin",
    "transform-style",
    "transition",
    "transition-delay",
    "transition-duration",
    "transition-property",
    "transition-timing-function",
    "translate",
    "unicode-bidi",
    "user-select",
    "vertical-align",
    "visibility",
    "white-space",
    "widows",
    "width",
    "will-change",
    "word-break",
    "word-spacing",
    "word-wrap",
    "writing-mode",
    "z-index",
    "zoom",
];

/// MIME top-level types (V6): `application/json`, `text/html`.
const MIME_PREFIXES: &[&str] = &[
    "application/",
    "text/",
    "image/",
    "audio/",
    "video/",
    "multipart/",
    "font/",
    "message/",
];

/// Character encodings, cache and fetch tokens, and auth schemes (V6).
const HTTP_TOKENS: &[&str] = &[
    "utf-8",
    "utf8",
    "base64",
    "base64url",
    "hex",
    "ascii",
    "latin1",
    "binary",
    "ucs-2",
    "utf-16le",
    "no-cache",
    "no-store",
    "must-revalidate",
    "same-origin",
    "same-site",
    "cross-origin",
    "strict-origin",
    "strict-origin-when-cross-origin",
    "no-referrer",
    "unsafe-url",
    "include",
    "omit",
    "cors",
    "no-cors",
    "navigate",
    "force-cache",
    "only-if-cached",
    "bearer",
    "basic",
    "digest",
];

/// Header-name prefixes (V6).
const HEADER_PREFIXES: &[&str] = &[
    "x-",
    "sec-",
    "if-",
    "accept-",
    "content-",
    "access-control-",
    "cache-",
    "proxy-",
    "www-",
];

/// Standard HTTP header names (V6), lowercase.
const HEADER_NAMES: &[&str] = &[
    "accept",
    "accept-charset",
    "accept-encoding",
    "accept-language",
    "accept-ranges",
    "age",
    "allow",
    "authorization",
    "cache-control",
    "connection",
    "content-disposition",
    "content-encoding",
    "content-language",
    "content-length",
    "content-location",
    "content-range",
    "content-security-policy",
    "content-type",
    "cookie",
    "cross-origin-embedder-policy",
    "cross-origin-opener-policy",
    "cross-origin-resource-policy",
    "date",
    "dnt",
    "etag",
    "expect",
    "expires",
    "forwarded",
    "host",
    "if-match",
    "if-modified-since",
    "if-none-match",
    "if-range",
    "if-unmodified-since",
    "keep-alive",
    "last-event-id",
    "last-modified",
    "link",
    "location",
    "max-forwards",
    "origin",
    "origin-agent-cluster",
    "permissions-policy",
    "pragma",
    "proxy-authenticate",
    "proxy-authorization",
    "range",
    "referer",
    "referrer-policy",
    "refresh",
    "retry-after",
    "server",
    "service-worker-allowed",
    "set-cookie",
    "strict-transport-security",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "upgrade-insecure-requests",
    "user-agent",
    "vary",
    "via",
    "warning",
    "www-authenticate",
];

/// Platform and target-triple tokens (V7).
const PLATFORM_TOKENS: &[&str] = &[
    "linux-x64",
    "darwin-arm64",
    "win32-x64",
    "x86_64",
    "aarch64",
    "wasm32-unknown-unknown",
];

/// Platform and HTML-attribute prefixes (V7).
const PLATFORM_PREFIXES: &[&str] = &[
    "linux-", "darwin-", "win32-", "freebsd-", "aria-", "data-", "xmlns-", "xlink-",
];

/// Extensions that mark a value as a file name (V8): the scan's code extensions plus common
/// asset and document extensions.
const FILE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "rb", "php", "cs", "sql",
    "toml", "yaml", "yml", "json", "sh", "env", "cfg", "ini", "tf", "kt", "swift", "c", "cpp", "h",
    "hcl", "bicep", "html", "css", "scss", "svg", "png", "jpg", "jpeg", "gif", "webp", "ico",
    "pdf", "csv", "md", "txt", "xml", "lock", "map", "woff", "woff2", "ttf",
];

/// Filesystem roots (V8): a value that starts with one is a path, not a route.
const PATH_PREFIXES: &[&str] = &[
    "./", "../", "~/", "/tmp/", "/usr/", "/etc/", "/var/", "/opt/", "/home/", "/dev/", "/proc/",
    "/mnt/", "/srv/",
];

/// Whether the value itself, with no context, is a protocol, styling, platform or filesystem
/// token (V2's Tailwind and CSS part, V6, V7, V8). Such a value is removed everywhere. Only
/// ever asked of STRING values: a number is never one of these tokens.
fn is_protocol_or_style_value(v: &str) -> bool {
    is_style_value(v)
        || is_http_protocol_value(v)
        || is_platform_value(v)
        || is_runtime_identifier(v)
        || is_path_like_value(v)
}

/// A lazily built hash set over one of the static name lists above, so a membership test is a
/// hash lookup rather than a scan (the lists are consulted once per distinct value).
fn name_set(
    cell: &'static OnceLock<HashSet<&'static str>>,
    list: &'static [&'static str],
) -> &'static HashSet<&'static str> {
    cell.get_or_init(|| list.iter().copied().collect())
}

fn css_property_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    name_set(&SET, CSS_PROPERTIES)
}

fn header_name_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    name_set(&SET, HEADER_NAMES)
}

fn is_style_value(v: &str) -> bool {
    TAILWIND_PREFIXES.iter().any(|p| v.starts_with(p))
        || CSS_KEYWORDS.contains(&v)
        || is_css_property(v)
}

/// Whether `name` is a CSS property, written camelCase or kebab-case (`justifyContent`,
/// `justify-content`). Used for the values of a style object (O4).
fn is_css_property(name: &str) -> bool {
    let mut kebab = String::with_capacity(name.len() + 2);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            kebab.push('-');
            kebab.push(c.to_ascii_lowercase());
        } else {
            kebab.push(c);
        }
    }
    css_property_set().contains(kebab.as_str())
}

/// Cipher and digest algorithm names, which are standardised identifiers (Node `crypto`,
/// WebCrypto): `aes-256-gcm`, `sha-256`, `rsa-oaep`.
const CRYPTO_PREFIXES: &[&str] = &[
    "aes-",
    "des-",
    "rsa-",
    "sha-",
    "hmac-",
    "ecdsa-",
    "chacha20-",
    "camellia-",
    "blowfish-",
];

/// Events of hosted sign-in and realtime clients: the service names them, and its types list them.
const CLIENT_EVENTS: &[&str] = &[
    "SIGNED_IN",
    "SIGNED_OUT",
    "TOKEN_REFRESHED",
    "USER_UPDATED",
    "PASSWORD_RECOVERY",
    "INITIAL_SESSION",
    "MFA_CHALLENGE_VERIFIED",
    "CHANNEL_ERROR",
    "TIMED_OUT",
];

/// Model identifiers of the common hosted model families: `gpt-4o-mini`, `claude-3-5-sonnet`.
const MODEL_PREFIXES: &[&str] = &[
    "gpt-",
    "claude-",
    "gemini-",
    "gemma-",
    "llama-",
    "mistral-",
    "mixtral-",
    "deepseek-",
    "qwen-",
    "command-",
    "whisper-",
    "dall-e-",
    "text-embedding-",
    "o1-",
    "o3-",
    "o4-",
];

/// Date and time format tokens: `hh:mm:ss`, `yyyy-mm-dd`, `dd/mm/yyyy`.
const DATE_FORMAT_PARTS: &[&str] = &[
    "y", "yy", "yyy", "yyyy", "m", "mm", "mmm", "mmmm", "d", "dd", "ddd", "dddd", "h", "hh", "s",
    "ss", "a", "z", "zz",
];

/// Runtime and platform identifiers that are standardised text, not an application's own names:
/// cipher and model names, Node `ERR_*` codes, date-format tokens and cloud regions.
fn is_runtime_identifier(v: &str) -> bool {
    CRYPTO_PREFIXES.iter().any(|p| v.starts_with(p))
        || MODEL_PREFIXES.iter().any(|p| v.starts_with(p))
        || v.starts_with("ERR_")
        || CLIENT_EVENTS.contains(&v)
        || is_date_format(v)
        || is_cloud_region(v)
}

fn is_date_format(v: &str) -> bool {
    let parts: Vec<&str> = v.split([':', '-', '/', '.']).collect();
    parts.len() >= 2 && parts.iter().all(|p| DATE_FORMAT_PARTS.contains(p))
}

/// `us-east-1`, `eu-central-1`, `ap-southeast-2`, `us-gov-west-1`: a two-letter geography, an
/// optional `gov`, a direction word and a number.
fn is_cloud_region(v: &str) -> bool {
    let parts: Vec<&str> = v.split('-').collect();
    let (geo, rest) = match parts.as_slice() {
        [geo, rest @ ..] if rest.len() >= 2 => (*geo, rest),
        _ => return false,
    };
    let (direction, number) = (rest[rest.len() - 2], rest[rest.len() - 1]);
    let middle_ok = match rest.len() {
        2 => true,
        3 => rest[0] == "gov",
        _ => false,
    };
    matches!(
        geo,
        "us" | "eu" | "ap" | "sa" | "ca" | "me" | "af" | "cn" | "il"
    ) && middle_ok
        && !direction.is_empty()
        && direction.bytes().all(|b| b.is_ascii_lowercase())
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
}

fn is_http_protocol_value(v: &str) -> bool {
    MIME_PREFIXES.iter().any(|p| v.starts_with(p))
        || HTTP_TOKENS.contains(&v)
        || is_locale_tag(v)
        || is_semver(v)
        || is_uuid(v)
        || HEADER_PREFIXES.iter().any(|p| v.starts_with(p))
        || header_name_set().contains(v)
}

/// `^[a-z]{2}(-[a-z]{2,4})?$`.
fn is_locale_tag(v: &str) -> bool {
    let all_lower = |s: &str| s.bytes().all(|b| b.is_ascii_lowercase());
    match v.split_once('-') {
        None => v.len() == 2 && all_lower(v),
        Some((lang, region)) => {
            lang.len() == 2
                && all_lower(lang)
                && (2..=4).contains(&region.len())
                && all_lower(region)
        }
    }
}

/// `^v?\d+(\.\d+)*(-[a-z0-9.]+)?$`.
fn is_semver(v: &str) -> bool {
    let v = v.strip_prefix('v').unwrap_or(v);
    let (core, pre) = match v.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (v, None),
    };
    let numeric = !core.is_empty()
        && core
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    numeric
        && pre.is_none_or(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.')
        })
}

/// `8-4-4-4-12` hexadecimal groups.
fn is_uuid(v: &str) -> bool {
    let groups: Vec<&str> = v.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8usize, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn is_platform_value(v: &str) -> bool {
    PLATFORM_TOKENS.contains(&v) || PLATFORM_PREFIXES.iter().any(|p| v.starts_with(p))
}

/// V8: a file name, a filesystem path, a URL, or text with characters a name never carries.
fn is_path_like_value(v: &str) -> bool {
    if PATH_PREFIXES.iter().any(|p| v.starts_with(p)) || v.contains("://") {
        return true;
    }
    if v.rsplit_once('.')
        .is_some_and(|(_, ext)| FILE_EXTENSIONS.contains(&ext))
    {
        return true;
    }
    v.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '*' | '?' | '=' | '@' | '#' | '%' | '(' | '\\')
    })
}

// ─── files that are never a counted occurrence (F1 to F5) ───────────────────────────────

/// Directories whose files hold per-environment or deployment configuration (F2). Per-environment
/// config is SUPPOSED to repeat values across environments.
const CONFIG_DIRS: &[&str] = &[
    "settings",
    "config",
    "conf",
    "env",
    "environments",
    "deploy",
    "infra",
    "terraform",
    "k8s",
    "helm",
];

/// Migrations and generated code (F3).
const GENERATED_DIRS: &[&str] = &[
    "migrations",
    "migration",
    "alembic",
    "versions",
    "generated",
];

/// One-off code, docs and samples (F4): they repeat an application value on purpose, and "import
/// the constant" is often impossible from a standalone script.
const STANDALONE_DIRS: &[&str] = &[
    "scripts",
    "tools",
    "docs",
    "examples",
    "samples",
    "benchmarks",
    "seeds",
    "seed",
];

/// Basenames, up to the first dot, that a tool or framework loads by name (F2).
const TOOL_LOADED_STEMS: &[&str] = &[
    "setuptests",
    "test-setup",
    "instrumentation",
    "middleware",
    "proxy",
    "service-worker",
    "sw",
    "manifest",
    "reportwebvitals",
    "polyfills",
    "preload",
    "env",
    "global",
    "globals",
    "register",
    "vite-env",
    "next-env",
];

/// The first lines of a file that may carry a generated-code marker (F3).
const GENERATED_MARKER_LINES: usize = 10;

const GENERATED_MARKERS: &[&str] = &[
    "@generated",
    "Code generated",
    "DO NOT EDIT",
    "do not edit",
    "auto-generated",
    "automatically generated",
    "AUTOGENERATED",
];

/// How a file takes part in the count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileUse {
    /// Read in full: its constants are homes and its other copies are bare.
    Counted,
    /// A configuration file: the constants it defines are homes, but a copy in it is never
    /// counted (per-environment config is SUPPOSED to repeat values).
    HomesOnly,
    /// Tests, fixtures, migrations, scripts, docs, generated code, declaration files and
    /// committed build output: contributes nothing.
    Skipped,
}

/// Whether `path` (with its `content`) contributes no copies. `emitted` is
/// [`crate::extract::paths::emitted_js_paths`] over the whole repo. The tests' view of
/// [`classify_file`].
#[cfg(test)]
fn is_excluded_file(path: &str, content: &str, emitted: &HashSet<&str>) -> bool {
    classify_file(path, content, emitted) != FileUse::Counted
}

fn classify_file(path: &str, content: &str, emitted: &HashSet<&str>) -> FileUse {
    if emitted.contains(path) || extract::paths::is_test_path(path) {
        return FileUse::Skipped;
    }
    let lower = path.to_ascii_lowercase();
    let mut segments: Vec<&str> = lower.split('/').collect();
    let Some(base) = segments.pop() else {
        return FileUse::Skipped;
    };
    if segments
        .iter()
        .any(|s| GENERATED_DIRS.contains(s) || STANDALONE_DIRS.contains(s))
        || is_declaration_file(base)
        || content
            .lines()
            .take(GENERATED_MARKER_LINES)
            .any(|line| GENERATED_MARKERS.iter().any(|m| line.contains(m)))
    {
        return FileUse::Skipped;
    }
    // F2: root-level files, anything inside a dot directory or named like a dotfile, and
    // configuration directories and file names.
    if segments.is_empty()
        || segments.iter().any(|s| s.starts_with('.'))
        || base.starts_with('.')
        || segments.iter().any(|s| CONFIG_DIRS.contains(s))
        || is_config_shaped_basename(base)
    {
        return FileUse::HomesOnly;
    }
    FileUse::Counted
}

/// F2 basenames: `*.config.*`, `*.conf.*`, `*.setup.*`, `*.workspace.*`, `*rc.{js,cjs,mjs,ts}`,
/// `settings.py`, `conftest.py` and the names tools load by convention.
fn is_config_shaped_basename(base: &str) -> bool {
    if base == "settings.py" || base == "conftest.py" {
        return true;
    }
    if [".config.", ".conf.", ".setup.", ".workspace."]
        .iter()
        .any(|m| base.contains(m))
    {
        return true;
    }
    if ["rc.js", "rc.cjs", "rc.mjs", "rc.ts"]
        .iter()
        .any(|suffix| base.ends_with(suffix))
    {
        return true;
    }
    let stem = base.split('.').next().unwrap_or(base);
    TOOL_LOADED_STEMS.contains(&stem)
}

/// F3: type declaration files, consumed by the compiler and never imported.
fn is_declaration_file(base: &str) -> bool {
    [".d.ts", ".d.mts", ".d.cts", ".pyi"]
        .iter()
        .any(|suffix| base.ends_with(suffix))
}

#[cfg(test)]
mod rule_text_tests;
#[cfg(test)]
mod tests;

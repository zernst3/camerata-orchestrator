//! The client a call is made on, and what its construction says about the limits: a client made
//! in the same file (a constant, a helper that returns it, a class field, a cache), or one
//! imported from another file of the repository, followed to where it is made.
//!
//! An import is followed only when exactly one file can answer it and that file makes the client
//! itself or passes it on. Anything else (a package, two candidate files, a wrapper around the
//! client) leaves the client unknown, so its limits are not determined.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use camerata_ai_detect::provider_host_of;
use tree_sitter::Node;

use super::docs::{family, Family};
use super::loops::{may_feed_results, Function, Loops, Steps};
use super::options::{is_nothing, Number, Reader, Shown};
use super::State;
use crate::ai_app::extractors::tools_and_stores::names::{Bound, Resolved};
use crate::ai_app::extractors::tools_and_stores::syntax::Syntax;
use crate::ai_app::inventory::{Language, RepoPath};
use crate::arch_checker::RepoView;
use crate::extract::ecma_walk::{descendants, is_function_like, named_children};
use crate::model_calls::table::SdkLang;

/// How many names, helpers and files a client is followed through.
const MAX_HOPS: usize = 16;

/// What the construction of one client says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Client {
    pub(crate) family: Family,
    pub(crate) time: State,
    /// Why an output limit the call does not set may be set on the way, when it may.
    pub(crate) on_the_way: Option<String>,
}

/// The clients a call may be made on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Clients {
    /// Made in the code, each construction the code can reach the call with.
    Known(Vec<Client>),
    Unknown(String),
}

/// Every spelling of the output limit the table's libraries use, since each passes a key it does
/// not know on.
pub(crate) const OUTPUT_KEYS: &[&str] = &[
    "maxTokens",
    "maxCompletionTokens",
    "maxOutputTokens",
    "max_tokens",
    "max_completion_tokens",
    "max_output_tokens",
];

const ELSEWHERE: &str = "the client is made in a place that is not followed";

/// The repository's files, to follow an import, and the clients already read from them.
pub(crate) struct Repo<'r> {
    files: &'r [(String, String)],
    by_path: HashMap<&'r str, &'r str>,
    /// `None` while it is being read, which ends a circle of files.
    seen: RefCell<HashMap<(String, String), Option<Clients>>>,
    /// The answers to questions about every file, each asked of the files once.
    holds: RefCell<HashMap<&'static str, bool>>,
    binds: Cell<Option<bool>>,
    /// The loops of other files around each function they import, by file and name.
    loops: RefCell<HashMap<(String, String), Steps>>,
    /// How many files those questions read, for the test on bounded work.
    files_read: Cell<usize>,
}

impl<'r> Repo<'r> {
    pub(crate) fn new(repo: &RepoView<'r>) -> Self {
        Repo {
            files: repo.files,
            by_path: repo
                .files
                .iter()
                .map(|(p, s)| (p.as_str(), s.as_str()))
                .collect(),
            seen: RefCell::new(HashMap::new()),
            holds: RefCell::new(HashMap::new()),
            binds: Cell::new(None),
            loops: RefCell::new(HashMap::new()),
            files_read: Cell::new(0),
        }
    }

    pub(crate) fn files_read(&self) -> usize {
        self.files_read.get()
    }

    /// The source files the map reads.
    fn sources(&self) -> impl Iterator<Item = &'r str> + '_ {
        self.files
            .iter()
            .filter(|(path, _)| {
                crate::model_calls::source_language(path).is_some()
                    && !crate::model_calls::skipped(path)
            })
            .map(|(_, source)| {
                self.files_read.set(self.files_read.get() + 1);
                source.as_str()
            })
    }

    /// Whether any file the map reads holds one of `texts`.
    pub(crate) fn any_file_holds(&self, texts: &[&'static str]) -> bool {
        texts.iter().any(|text| {
            if let Some(known) = self.holds.borrow().get(text) {
                return *known;
            }
            let found = self.sources().any(|source| source.contains(text));
            self.holds.borrow_mut().insert(text, found);
            found
        })
    }

    /// Whether any file sets an output limit on a model object after it is made
    /// (`llm.bind({ maxTokens: 500 })`).
    pub(crate) fn binds_later(&self) -> bool {
        if let Some(known) = self.binds.get() {
            return known;
        }
        const BINDERS: &[&str] = &[
            ".bind(",
            ".withConfig(",
            ".with_config(",
            "configurable_fields(",
            "configurable_alternatives(",
        ];
        /// How far after the call's name the key is looked for.
        const NEAR: usize = 400;
        let found = self.sources().any(|source| {
            BINDERS.iter().any(|binder| {
                source.match_indices(binder).any(|(at, _)| {
                    let mut end = (at + NEAR).min(source.len());
                    while !source.is_char_boundary(end) {
                        end -= 1;
                    }
                    OUTPUT_KEYS.iter().any(|key| source[at..end].contains(key))
                })
            })
        });
        self.binds.set(Some(found));
        found
    }

    /// The loop in another file that calls `function` of the file at `path`, through its import. A
    /// method called on an object is not followed: when a file that feeds tool results back calls
    /// one of that name, the answer is open.
    pub(crate) fn loops_elsewhere<S: Syntax>(&self, path: &str, function: &Function) -> Steps {
        let slot = (path.to_string(), function.name.clone());
        if let Some(known) = self.loops.borrow().get(&slot) {
            return known.clone();
        }
        let (mut open, mut limited, mut endless) = (None, None, None);
        for (other, source) in self.files {
            let same_language = crate::model_calls::source_language(other)
                .is_some_and(|l| (l == Language::Python) == (S::LANG == SdkLang::Python));
            let may_call = same_language
                && other != path
                && !crate::model_calls::skipped(other)
                && source.contains(&function.name)
                && may_feed_results(source);
            if !may_call {
                continue;
            }
            self.files_read.set(self.files_read.get() + 1);
            if function.is_method {
                if source.contains(&format!(".{}(", function.name)) {
                    open = open.or(Some(Steps::Open {
                        why: "another file calls this method and feeds the results of tools back, \
                              and calls on an object are not followed"
                            .to_string(),
                        starts: None,
                    }));
                }
                continue;
            }
            match self.loop_in::<S>(other, source, path, &function.name) {
                Steps::NoLoop => {}
                found @ Steps::Unlimited { .. } => endless = endless.or(Some(found)),
                found @ Steps::Open { .. } => open = open.or(Some(found)),
                found @ Steps::Limited { .. } => limited = limited.or(Some(found)),
            }
        }
        let found = endless.or(open).or(limited).unwrap_or(Steps::NoLoop);
        self.loops.borrow_mut().insert(slot, found.clone());
        found
    }

    /// The loop in the file `other` around its calls of `name` from the file at `path`.
    fn loop_in<S: Syntax>(&self, other: &str, source: &str, path: &str, name: &str) -> Steps {
        let (Some(tree), Ok(file)) = (S::parse(other, source), RepoPath::new(other)) else {
            return Steps::NoLoop;
        };
        let names = S::names(&tree, source);
        let mut places = Vec::new();
        for (index, decl) in names.all() {
            let Bound::Import { module, export } = &decl.bound else {
                continue;
            };
            let is_file = |module: &str| self.resolve(S::LANG, other, module) == Some(path);
            // `import { ask } from "./llm"`, `from app.llm import ask`.
            let by_name = match S::LANG {
                SdkLang::Ecma => export.as_deref() == Some(name) && is_file(module),
                SdkLang::Python => module
                    .rsplit_once('.')
                    .is_some_and(|(m, n)| n == name && is_file(m)),
            };
            // `import * as llm from "./llm"`, `from app import llm`.
            let whole = !by_name
                && match S::LANG {
                    SdkLang::Ecma => export.is_none() && is_file(module),
                    SdkLang::Python => is_file(module),
                };
            for node in names.uses(index) {
                if by_name {
                    places.extend(S::call_of(*node));
                } else if whole {
                    if let Some((member, prop)) = S::member_of(*node, source) {
                        if prop == name {
                            places.extend(S::call_of(member));
                        }
                    }
                }
            }
        }
        if places.is_empty() {
            return Steps::NoLoop;
        }
        let reader = Reader::<S>::new(&names, source, file);
        Loops::new(&reader, HashSet::new(), HashSet::new()).strongest(places, true)
    }

    /// The one file an import of `module` in the file at `from` means.
    fn resolve(&self, lang: SdkLang, from: &str, module: &str) -> Option<&'r str> {
        let candidates = match lang {
            SdkLang::Ecma => ecma_candidates(from, module)?,
            SdkLang::Python => python_candidates(from, module)?,
        };
        let exact = candidates
            .paths
            .iter()
            .find_map(|p| self.by_path.get_key_value(p.as_str()));
        if let Some((path, _)) = exact {
            return Some(path);
        }
        if !candidates.anywhere {
            return None;
        }
        let mut found = self.files.iter().map(|(p, _)| p.as_str()).filter(|path| {
            candidates.paths.iter().any(|c| {
                path.strip_suffix(c.as_str())
                    .is_some_and(|r| r.ends_with('/'))
            })
        });
        match (found.next(), found.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }

    /// The clients the name `export` of the file `module` means holds.
    fn imported<S: Syntax>(&self, from: &str, module: &str, export: &str, hops: usize) -> Clients {
        let unknown = || Clients::Unknown(ELSEWHERE.to_string());
        let Some(path) = self.resolve(S::LANG, from, module) else {
            return unknown();
        };
        let slot = (path.to_string(), export.to_string());
        if let Some(known) = self.seen.borrow().get(&slot) {
            return known.clone().unwrap_or_else(unknown);
        }
        self.seen.borrow_mut().insert(slot.clone(), None);
        let found = self.read_export::<S>(path, export, hops);
        self.seen.borrow_mut().insert(slot, Some(found.clone()));
        found
    }

    fn read_export<S: Syntax>(&self, path: &str, export: &str, hops: usize) -> Clients {
        let unknown = || Clients::Unknown(ELSEWHERE.to_string());
        let source: &str = self.by_path.get(path).copied().unwrap_or_default();
        let (Some(tree), Ok(file)) = (S::parse(path, source), RepoPath::new(path)) else {
            return unknown();
        };
        let names = S::names(&tree, source);
        let reader = Reader::<S>::new(&names, source, file);
        let finder = Finder::new(&reader, self, path);
        let root = tree.root_node();
        let name = match S::LANG {
            SdkLang::Python => export.to_string(),
            SdkLang::Ecma => match exported(root, export, source) {
                Exported::Name(name) => name,
                Exported::Value(value) => return finder.of_value(value, hops),
                Exported::From { module, name } => {
                    if hops >= MAX_HOPS {
                        return unknown();
                    }
                    return self.imported::<S>(path, &module, &name, hops + 1);
                }
            },
        };
        finder.of_name(&name, root.end_byte().saturating_sub(1), hops)
    }
}

/// The paths an import may mean, most exact first. `anywhere`: the import is written from a root
/// the code does not show, so a file that ends in the path counts when it is the only one.
struct Candidates {
    paths: Vec<String>,
    anywhere: bool,
}

fn ecma_candidates(from: &str, module: &str) -> Option<Candidates> {
    let (base, anywhere) = if module.starts_with("./") || module.starts_with("../") {
        let dir = from.rsplit_once('/').map_or("", |(d, _)| d);
        (joined(dir, module)?, false)
    } else {
        let rest = ["@/", "~/", "src/"]
            .iter()
            .find_map(|p| module.strip_prefix(p))?;
        (rest.to_string(), true)
    };
    let stem = [".js", ".jsx", ".mjs", ".ts", ".tsx"]
        .iter()
        .find_map(|e| base.strip_suffix(e))
        .unwrap_or(&base)
        .to_string();
    const ENDINGS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs", "mts", "cjs"];
    let mut paths: Vec<String> = ENDINGS.iter().map(|e| format!("{stem}.{e}")).collect();
    paths.extend(ENDINGS.iter().map(|e| format!("{stem}/index.{e}")));
    Some(Candidates { paths, anywhere })
}

fn python_candidates(from: &str, module: &str) -> Option<Candidates> {
    let dots = module.chars().take_while(|c| *c == '.').count();
    let rest = module[dots..].replace('.', "/");
    if rest.is_empty() {
        return None;
    }
    let base = if dots == 0 {
        rest
    } else {
        let mut dir: Vec<&str> = from.split('/').collect();
        dir.pop();
        for _ in 1..dots {
            dir.pop()?;
        }
        dir.push(&rest);
        dir.join("/")
    };
    Some(Candidates {
        paths: vec![format!("{base}.py"), format!("{base}/__init__.py")],
        anywhere: dots == 0,
    })
}

/// A relative specifier joined to a folder; `None` when it leaves the repository.
fn joined(dir: &str, specifier: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in specifier.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// What an exported name of a JavaScript file stands for.
enum Exported<'t> {
    /// A name of the file itself.
    Name(String),
    /// `export default <value>`.
    Value(Node<'t>),
    /// `export { name } from "module"`.
    From { module: String, name: String },
}

fn exported<'t>(root: Node<'t>, export: &str, source: &str) -> Exported<'t> {
    let text = |n: Node<'_>| source.get(n.byte_range()).unwrap_or_default();
    for statement in named_children(root) {
        if statement.kind() != "export_statement" {
            continue;
        }
        if let Some(value) = statement
            .child_by_field_name("value")
            .filter(|_| export == "default")
        {
            return match value.kind() {
                "identifier" => Exported::Name(text(value).to_string()),
                _ => Exported::Value(value),
            };
        }
        let specifiers = named_children(statement)
            .into_iter()
            .filter(|c| c.kind() == "export_clause")
            .flat_map(named_children);
        for specifier in specifiers {
            let Some(name) = specifier.child_by_field_name("name") else {
                continue;
            };
            let shown = specifier.child_by_field_name("alias").unwrap_or(name);
            if text(shown) != export {
                continue;
            }
            return match statement.child_by_field_name("source") {
                Some(module) => Exported::From {
                    module: text(module)
                        .trim_matches(|c| matches!(c, '"' | '\''))
                        .to_string(),
                    name: text(name).to_string(),
                },
                None => Exported::Name(text(name).to_string()),
            };
        }
    }
    Exported::Name(export.to_string())
}

/// Finds the clients of the calls in one file.
pub(crate) struct Finder<'f, 'a, 't, 'r, S> {
    pub(crate) reader: &'f Reader<'a, 't, S>,
    pub(crate) repo: &'f Repo<'r>,
    pub(crate) path: &'f str,
    /// The clients of each value read once. `None` while it is being read, which ends a circle.
    seen: RefCell<HashMap<usize, Option<Clients>>>,
}

/// What a call's receiver is.
pub(crate) struct Receiver {
    pub(crate) clients: Clients,
    /// The time limit of a copy the call makes of the client (`withOptions({ timeout })`).
    pub(crate) copy: State,
}

impl<'f, 'a, 't, 'r, S: Syntax> Finder<'f, 'a, 't, 'r, S> {
    pub(crate) fn new(reader: &'f Reader<'a, 't, S>, repo: &'f Repo<'r>, path: &'f str) -> Self {
        Finder {
            reader,
            repo,
            path,
            seen: RefCell::new(HashMap::new()),
        }
    }

    /// The client `call` is made on, through `client.withOptions({..})`.
    pub(crate) fn receiver(&self, call: Node<'t>, family: Family) -> Receiver {
        let mut copy = State::Absent;
        let Some(mut current) = S::callee(call).map(S::inner) else {
            return Receiver {
                clients: Clients::Unknown(ELSEWHERE.to_string()),
                copy,
            };
        };
        loop {
            // `this.client.chat..`: the member that holds the client.
            if let Some((object, name)) = S::member_parts(current, self.reader.source) {
                let object = S::inner(object);
                if self.reader.is_self(object) {
                    return Receiver {
                        clients: self.of_field(object, name, 0),
                        copy,
                    };
                }
                current = object;
                continue;
            }
            if S::is_call(current) && self.copies_a_client(current) {
                if copy == State::Absent {
                    copy = self.client_time(current, family);
                }
                let object = S::callee(current)
                    .map(S::inner)
                    .and_then(|c| S::member_parts(c, self.reader.source));
                if let Some((object, _)) = object {
                    current = S::inner(object);
                    continue;
                }
            }
            break;
        }
        Receiver {
            clients: self.of_value(current, 0),
            copy,
        }
    }

    /// The clients a value holds.
    fn of_value(&self, value: Node<'t>, hops: usize) -> Clients {
        let value = S::inner(value);
        if let Some(known) = self.seen.borrow().get(&value.id()) {
            return known
                .clone()
                .unwrap_or_else(|| Clients::Unknown(ELSEWHERE.to_string()));
        }
        self.seen.borrow_mut().insert(value.id(), None);
        let found = self.read_value(value, hops);
        self.seen
            .borrow_mut()
            .insert(value.id(), Some(found.clone()));
        found
    }

    fn read_value(&self, value: Node<'t>, hops: usize) -> Clients {
        self.reader.step(1);
        let unknown = || Clients::Unknown(ELSEWHERE.to_string());
        if hops > MAX_HOPS {
            return unknown();
        }
        if S::is_call(value) {
            if let Some(client) = self.construction(value) {
                return Clients::Known(vec![client]);
            }
            if let Some(copies) = self.copied(value, hops) {
                return copies;
            }
            return self.returned(value, hops + 1);
        }
        if S::is_identifier(value) {
            return self.of_name(self.reader.text(value), value.start_byte(), hops + 1);
        }
        if is_function_like(value) {
            return self.of_function(value, hops + 1);
        }
        let branches = match value.kind() {
            "ternary_expression" | "conditional_expression" => self.reader.branches(value),
            "binary_expression" | "boolean_operator" => ["left", "right"]
                .iter()
                .filter_map(|f| value.child_by_field_name(f))
                .collect(),
            "assignment_expression" => value.child_by_field_name("right").into_iter().collect(),
            _ => return unknown(),
        };
        // `globalThis.client ?? new OpenAI()`: the other side is where the same client is kept.
        let kept = |n: &Node<'t>| {
            let n = S::inner(*n);
            is_nothing(n, self.reader.source)
                || S::member_parts(n, self.reader.source).is_some()
                || S::is_identifier(n)
        };
        let made: Vec<Node<'t>> = branches.iter().copied().filter(|b| !kept(b)).collect();
        if made.is_empty() {
            return unknown();
        }
        self.all(made, hops + 1)
    }

    /// Every client of several values, unknown when one of them is.
    fn all(&self, values: Vec<Node<'t>>, hops: usize) -> Clients {
        let mut known = Vec::new();
        for value in values {
            match self.of_value(value, hops) {
                Clients::Known(clients) => known.extend(clients),
                unknown => return unknown,
            }
        }
        if known.is_empty() {
            return Clients::Unknown(ELSEWHERE.to_string());
        }
        Clients::Known(known)
    }

    /// The clients a name holds at byte `at`.
    fn of_name(&self, name: &str, at: usize, hops: usize) -> Clients {
        let unknown = || Clients::Unknown(ELSEWHERE.to_string());
        if hops > MAX_HOPS {
            return unknown();
        }
        let names = self.reader.names;
        match names.resolve(name, at) {
            Resolved::One(index) => match &names.decl(index).bound {
                Bound::Value(value) => self.of_value(*value, hops + 1),
                Bound::Param => {
                    Clients::Unknown("the client is one the caller passes in".to_string())
                }
                Bound::Import { module, export } => self.of_import(module, export.as_deref(), hops),
                // Reached through the import of a helper the call runs: what it returns.
                Bound::Function(function) => self.of_function(*function, hops + 1),
                _ => unknown(),
            },
            // `let client; ... client = new OpenAI()`, or one client in each branch of an `if`.
            Resolved::Several => {
                let Some(scope) = names.declaring_scope(name, at) else {
                    return unknown();
                };
                let mut values = Vec::new();
                for (_, decl) in names.all() {
                    self.reader.step(1);
                    if decl.name != name || decl.scope != scope {
                        continue;
                    }
                    match &decl.bound {
                        Bound::Value(v) if is_nothing(S::inner(*v), self.reader.source) => {}
                        Bound::Value(v) => values.push(*v),
                        Bound::Other if is_declared_empty(decl.at) => {}
                        _ => return unknown(),
                    }
                }
                self.all(values, hops + 1)
            }
            Resolved::Free => unknown(),
        }
    }

    fn of_import(&self, module: &str, export: Option<&str>, hops: usize) -> Clients {
        if S::LANG == SdkLang::Python {
            // The module itself is a client: `openai.chat.completions.create(..)`.
            if module == "openai" {
                return Clients::Known(vec![Client {
                    family: Family::OpenAi,
                    time: State::Absent,
                    on_the_way: None,
                }]);
            }
            return match module.rsplit_once('.') {
                Some((file, name)) if !file.is_empty() => {
                    self.repo.imported::<S>(self.path, file, name, hops)
                }
                _ => Clients::Unknown(ELSEWHERE.to_string()),
            };
        }
        match export {
            Some(name) => self.repo.imported::<S>(self.path, module, name, hops),
            None => Clients::Unknown(ELSEWHERE.to_string()),
        }
    }

    /// The clients a helper of this file or of an imported one returns.
    fn returned(&self, call: Node<'t>, hops: usize) -> Clients {
        let unknown = || Clients::Unknown(ELSEWHERE.to_string());
        let Some(callee) = S::callee(call)
            .map(S::inner)
            .filter(|c| S::is_identifier(*c))
        else {
            return unknown();
        };
        let names = self.reader.names;
        let Resolved::One(index) = names.resolve(self.reader.text(callee), callee.start_byte())
        else {
            return unknown();
        };
        let function = match &names.decl(index).bound {
            Bound::Function(f) => *f,
            Bound::Value(v) => S::inner(*v),
            Bound::Import { module, export } => {
                return self.of_import(module, export.as_deref(), hops)
            }
            _ => return unknown(),
        };
        self.of_function(function, hops)
    }

    fn of_function(&self, function: Node<'t>, hops: usize) -> Clients {
        let body = function.child_by_field_name("body");
        let is_function = is_function_like(function) || function.kind() == "function_definition";
        let Some(body) = body.filter(|_| is_function) else {
            return Clients::Unknown(ELSEWHERE.to_string());
        };
        if !matches!(body.kind(), "statement_block" | "block") {
            return self.of_value(body, hops + 1);
        }
        let returns: Vec<Node<'t>> = own_nodes(body)
            .into_iter()
            .filter(|n| {
                self.reader.step(1);
                n.kind() == "return_statement"
            })
            .filter_map(|n| named_children(n).into_iter().next())
            .collect();
        self.all(returns, hops + 1)
    }

    /// The clients a class keeps in `this.name` or `self.name`.
    fn of_field(&self, at: Node<'t>, name: &str, hops: usize) -> Clients {
        self.all(self.reader.field_values(at, name), hops + 1)
    }

    /// `client.withOptions({ timeout })`: a copy with some options of its own.
    fn copies_a_client(&self, call: Node<'t>) -> bool {
        matches!(
            self.reader.callee_name(call).as_str(),
            "withOptions" | "with_options" | "copy"
        )
    }

    /// The clients a copy is made of, with the time limit the copy sets.
    fn copied(&self, call: Node<'t>, hops: usize) -> Option<Clients> {
        if !self.copies_a_client(call) {
            return None;
        }
        let callee = S::callee(call).map(S::inner)?;
        let (object, _) = S::member_parts(callee, self.reader.source)?;
        let Clients::Known(clients) = self.of_value(object, hops + 1) else {
            return None;
        };
        let copy = |mut client: Client| {
            match self.client_time(call, client.family) {
                State::Absent => {}
                time => client.time = time,
            }
            client
        };
        Some(Clients::Known(clients.into_iter().map(copy).collect()))
    }

    /// The client a call constructs, when its class comes from an SDK with clients.
    fn construction(&self, call: Node<'t>) -> Option<Client> {
        let (module, path) = S::qualified(S::callee(call)?, self.reader.names, self.reader.source)?;
        let (module, class) = match S::LANG {
            SdkLang::Ecma => (
                crate::model_calls::specifier::module_of(&module),
                path.last().cloned().unwrap_or_default(),
            ),
            SdkLang::Python => {
                let mut full = module;
                for part in &path {
                    full.push('.');
                    full.push_str(part);
                }
                let (module, class) = full.rsplit_once('.')?;
                (module.to_string(), class.to_string())
            }
        };
        let family = family(S::LANG, &module);
        // A default import names no class, and a lowercase name is a helper of the SDK.
        let is_class =
            call.kind() == "new_expression" || class.starts_with(|c: char| c.is_ascii_uppercase());
        if !family.has_client() || !is_class {
            return None;
        }
        Some(Client {
            family,
            time: self.client_time(call, family),
            on_the_way: self.on_the_way(call, family),
        })
    }

    /// The time limit a client's options hold.
    fn client_time(&self, construction: Node<'t>, family: Family) -> State {
        let docs = super::docs::docs_for(super::docs::Call {
            lang: S::LANG,
            family,
            callee: "",
            operation: None,
            provider: None,
        });
        for path in docs.time.on_client {
            match self.reader.option(construction, 0, path) {
                Shown::Absent => {}
                Shown::Hidden(why) => return State::Open(why),
                Shown::Value(value) => {
                    match super::time_state(self.reader, value, docs.zero_is_none, &[]) {
                        State::Absent => {}
                        state => return state,
                    }
                }
            }
        }
        // Python: an HTTP client of its own brings its own time limit, or none. In JavaScript the
        // SDK's own timer still ends a request sent through a `fetch` of the app.
        match self.reader.option(construction, 0, &["http_client"]) {
            Shown::Absent => State::Absent,
            _ => State::Open(
                "the client sends its requests through an HTTP client of its own, which may have \
                 a time limit"
                    .to_string(),
            ),
        }
    }

    /// Why a request of this client may be given an output limit after it leaves the call.
    fn on_the_way(&self, construction: Node<'t>, family: Family) -> Option<String> {
        for key in ["fetch", "middleware", "httpClient"] {
            match self.reader.option(construction, 0, &[key]) {
                Shown::Absent => {}
                Shown::Hidden(why) => return Some(why),
                Shown::Value(_) => {
                    return Some(
                        "the client sends its requests through code of its own, which may add a \
                         limit"
                            .to_string(),
                    )
                }
            }
        }
        for path in [
            &["baseURL"][..],
            &["base_url"],
            &["httpOptions", "baseUrl"],
            &["http_options", "base_url"],
            &["serverURL"],
            &["server_url"],
        ] {
            if let Shown::Value(value) = self.reader.option(construction, 0, path) {
                if is_nothing(S::inner(value), self.reader.source) {
                    continue;
                }
                let own_provider = S::string(value, self.reader.source)
                    .and_then(|url| provider_host_of(&url))
                    .and_then(|host| host.provider)
                    == provider_of(family);
                if !own_provider {
                    return Some(
                        "the client goes to an address of its own, and a gateway there may set a \
                         limit"
                            .to_string(),
                    );
                }
            }
        }
        None
    }
}

fn provider_of(family: Family) -> Option<&'static str> {
    match family {
        Family::OpenAi => Some("openai"),
        Family::Anthropic => Some("anthropic"),
        Family::Google => Some("google"),
        Family::Mistral => Some("mistral"),
        _ => None,
    }
}

/// Whether a name is declared with no value (`let client;`).
fn is_declared_empty(at: Node<'_>) -> bool {
    at.parent().is_some_and(|p| {
        p.kind() == "variable_declarator" && p.child_by_field_name("value").is_none()
    })
}

/// The nodes under `body`, without the functions nested in it.
pub(crate) fn own_nodes(body: Node<'_>) -> Vec<Node<'_>> {
    let nested: HashSet<usize> = descendants(body)
        .into_iter()
        .filter(|n| {
            n.id() != body.id()
                && (is_function_like(*n) || matches!(n.kind(), "function_definition" | "lambda"))
        })
        .map(|n| n.id())
        .collect();
    let mut out = Vec::new();
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        if nested.contains(&node.id()) {
            continue;
        }
        out.push(node);
        let mut children = named_children(node);
        children.reverse();
        stack.extend(children);
    }
    out
}

/// The time limits of the clients a call may be made on, as one answer. `library`: the library
/// sets a limit itself, so a client that sets none has one.
pub(crate) fn time_of(clients: &[Client], library: bool) -> State {
    let open = |why: &str| State::Open(why.to_string());
    if let Some(client) = clients.iter().find(|c| matches!(c.time, State::Open(_))) {
        return client.time.clone();
    }
    let off = clients
        .iter()
        .filter(|c| matches!(c.time, State::Off(_)))
        .count();
    let set = clients.iter().find(|c| matches!(c.time, State::Set(_)));
    let absent = clients.iter().any(|c| c.time == State::Absent);
    match (off, set) {
        (0, None) => State::Absent,
        (0, Some(client)) if !absent || library => client.time.clone(),
        (n, None) if n == clients.len() => clients[0].time.clone(),
        _ => open("the call may be made on one of several clients, and not all have a time limit"),
    }
}

/// `number` as the state of an option whose value node is `value`.
pub(crate) fn state_of<S: Syntax>(
    reader: &Reader<'_, '_, S>,
    value: Node<'_>,
    number: Number,
) -> State {
    match number {
        Number::Limit => State::Set(reader.at(value)),
        Number::Off => State::Off(reader.at(value)),
        Number::Open(why) => State::Open(why),
    }
}

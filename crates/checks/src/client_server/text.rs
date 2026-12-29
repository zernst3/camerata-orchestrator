//! An expression as text with holes: `/orders/${id}` is the text `/orders/` and a hole.
//!
//! Constants, members of constant objects, enums and helper functions are followed across files.
//! What the code does not show stays a hole that says where it comes from, so a parameter can be
//! filled in from the code that calls the function.

use std::cell::{Cell, RefCell};

use super::limits::{MAX_FOLLOW, MAX_VALUE_STEPS, MAX_VARIANTS};
use super::syntax::module::Param;
use super::syntax::tree::{NodeId, Syntax};
use super::syntax::{At, FileId, Program, Value};
use crate::extract::ecma_walk::unquote;
use crate::extract::resolver::{directory_of, normalize_join};

/// A parameter of a function of the repository, or a key of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ParamRef<'s> {
    pub(crate) function: At,
    pub(crate) index: usize,
    pub(crate) path: Vec<&'s str>,
    /// What it is when the caller gives nothing.
    pub(crate) default: Option<At>,
}

impl<'s> ParamRef<'s> {
    pub(crate) fn new(file: FileId, param: &Param<'s>) -> Self {
        let here = |node| At { file, node };
        ParamRef {
            function: here(param.function),
            index: param.index,
            path: param.path.clone(),
            default: param.default.map(here),
        }
    }
}

/// One part of a text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Piece<'s> {
    Text(String),
    /// The address the page itself came from (`window.location.origin`).
    Origin,
    /// The project's Supabase functions address, which its client library adds.
    Functions,
    /// A query put together by `URLSearchParams`, with the names the code shows and whether
    /// those are all.
    Query(Vec<String>, bool),
    Param(ParamRef<'s>),
    /// A value set outside the code or in a place that is not followed, known by its name:
    /// an environment variable, a setting, a field of a client. With the text the code falls
    /// back to.
    Setting {
        name: String,
        default: Option<String>,
    },
    /// A parameter that is changed on the way (`path.replace(...)`).
    Changed,
    /// Put together while the app runs.
    Open,
    /// `null`, `undefined` or `false`: no text at all.
    Nothing,
}

/// One text the code may write.
pub(crate) type Text<'s> = Vec<Piece<'s>>;

/// Reads expressions as text. One reader serves one question: it counts its own steps.
pub(crate) struct Reader<'p, 's> {
    program: &'p Program<'s>,
    steps: Cell<usize>,
    /// The string literals that became part of a text.
    seen: RefCell<Vec<At>>,
}

impl<'p, 's> Reader<'p, 's> {
    pub(crate) fn new(program: &'p Program<'s>) -> Self {
        Reader {
            program,
            steps: Cell::new(MAX_VALUE_STEPS),
            seen: RefCell::new(Vec::new()),
        }
    }

    /// The string literals read so far.
    pub(crate) fn into_seen(self) -> Vec<At> {
        self.seen.into_inner()
    }

    /// Every text the expression at `at` may be, at least one.
    pub(crate) fn read(&self, at: At) -> Vec<Text<'s>> {
        self.read_in(at, MAX_FOLLOW)
    }

    fn read_in(&self, at: At, left: usize) -> Vec<Text<'s>> {
        let open = || vec![vec![Piece::Open]];
        let (Some(steps), Some(left)) = (self.steps.get().checked_sub(1), left.checked_sub(1))
        else {
            return open();
        };
        self.steps.set(steps);
        let Some(module) = self.program.module(at.file) else {
            return open();
        };
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At {
            file: at.file,
            node,
        };
        match tree.kind(node) {
            "string" => {
                self.seen.borrow_mut().push(here(node));
                vec![text(unescape(unquote(tree.text(node))))]
            }
            "number" => vec![text(tree.text(node).to_string())],
            "null" | "undefined" | "false" => vec![vec![Piece::Nothing]],
            "template_string" => {
                self.seen.borrow_mut().push(here(node));
                self.template(here(node), left)
            }
            "binary_expression" => self.binary(here(node), left),
            "ternary_expression" => {
                let sides = ["consequence", "alternative"]
                    .into_iter()
                    .filter_map(|f| tree.child(node, f))
                    .flat_map(|side| self.read_in(here(side), left))
                    .collect();
                capped(sides)
            }
            "call_expression" => self.call(here(node), left),
            "new_expression" => self.built(here(node), left),
            "identifier"
            | "member_expression"
            | "subscript_expression"
            | "shorthand_property_identifier" => self.named(here(node), left),
            _ => open(),
        }
    }

    fn template(&self, at: At, left: usize) -> Vec<Text<'s>> {
        let Some(module) = self.program.module(at.file) else {
            return vec![vec![Piece::Open]];
        };
        let tree = &module.tree;
        let (start, end) = tree.span(at.node);
        let mut parts: Vec<Vec<Text<'s>>> = Vec::new();
        let mut from = start + 1;
        for part in tree.children(at.node) {
            if !tree.is(part, "template_substitution") {
                continue;
            }
            let (hole_start, hole_end) = tree.span(part);
            parts.push(vec![text(unescape(tree.between(from, hole_start)))]);
            parts.push(match tree.children(part).next() {
                Some(inner) => self.read_in(
                    At {
                        file: at.file,
                        node: inner,
                    },
                    left,
                ),
                None => vec![vec![Piece::Open]],
            });
            from = hole_end;
        }
        parts.push(vec![text(unescape(
            tree.between(from, end.saturating_sub(1)),
        ))]);
        join(parts)
    }

    fn binary(&self, at: At, left: usize) -> Vec<Text<'s>> {
        let open = || vec![vec![Piece::Open]];
        let Some(module) = self.program.module(at.file) else {
            return open();
        };
        let tree = &module.tree;
        let operator = |node| tree.child(node, "operator").map_or("", |o| tree.text(o));
        let side = |node, field| {
            tree.child(node, field).map(|n| At {
                file: at.file,
                node: n,
            })
        };
        match operator(at.node) {
            "+" => {
                // `a + b + c` nests to the left: taken apart here, not by recursion.
                let mut parts = Vec::new();
                let mut node = at.node;
                while tree.is(node, "binary_expression") && operator(node) == "+" {
                    if parts.len() > MAX_VALUE_STEPS {
                        return open();
                    }
                    if let Some(right) = side(node, "right") {
                        parts.push(self.read_in(right, left));
                    }
                    match tree.child(node, "left") {
                        Some(next) => node = module.bare(next),
                        None => return open(),
                    }
                }
                parts.push(self.read_in(
                    At {
                        file: at.file,
                        node,
                    },
                    left,
                ));
                parts.reverse();
                join(parts)
            }
            "??" | "||" => {
                let (Some(first), Some(second)) = (side(at.node, "left"), side(at.node, "right"))
                else {
                    return open();
                };
                self.either(first, second, left)
            }
            "&&" => {
                let mut all = side(at.node, "right").map_or_else(open, |r| self.read_in(r, left));
                all.push(vec![Piece::Nothing]);
                capped(all)
            }
            _ => open(),
        }
    }

    /// `first ?? second`.
    fn either(&self, first: At, second: At, left: usize) -> Vec<Text<'s>> {
        let fallback = self.read_in(second, left);
        let mut all = Vec::new();
        let mut falls_back = false;
        for one in self.read_in(first, left) {
            match (one.as_slice(), fallback.as_slice()) {
                (
                    [Piece::Setting {
                        name,
                        default: None,
                    }],
                    [only],
                ) => match plain(only) {
                    Some(default) => all.push(vec![Piece::Setting {
                        name: name.clone(),
                        default: Some(default),
                    }]),
                    None => {
                        falls_back = true;
                        all.push(one);
                    }
                },
                ([Piece::Param(param)], _) if param.default.is_none() => {
                    let mut param = param.clone();
                    param.default = Some(second);
                    all.push(vec![Piece::Param(param)]);
                }
                ([Piece::Nothing], _) => falls_back = true,
                _ if plain(&one).is_some_and(|t| !t.is_empty()) => all.push(one),
                _ => {
                    falls_back = true;
                    all.push(one);
                }
            }
        }
        if falls_back {
            all.extend(fallback);
        }
        capped(all)
    }

    /// `new URLSearchParams(...)`.
    fn is_query(&self, at: At) -> bool {
        self.program.module(at.file).is_some_and(|m| {
            m.tree
                .child(at.node, "constructor")
                .is_some_and(|c| m.tree.text(c) == "URLSearchParams")
        })
    }

    fn named(&self, at: At, left: usize) -> Vec<Text<'s>> {
        let Some(module) = self.program.module(at.file) else {
            return vec![vec![Piece::Open]];
        };
        let written = self.program.text(at);
        if let Some(name) = environment(written) {
            return vec![vec![Piece::Setting {
                name: name.to_string(),
                default: None,
            }]];
        }
        let read = match self.program.value(at) {
            // Names may be added to it after it is made.
            Value::Code(target) if self.is_query(target) => {
                vec![vec![super::app::fields::query(self.program, at)]]
            }
            Value::Code(target) if target != at => {
                match super::app::kept::changed_address(self.program, at, target) {
                    None => self.read_in(target, left),
                    Some(piece) => vec![vec![piece]],
                }
            }
            Value::Param(file, param) => {
                vec![vec![Piece::Param(ParamRef::new(file, &param))]]
            }
            Value::Global(path) => match path.as_slice() {
                ["undefined"] => vec![vec![Piece::Nothing]],
                path if is_own_origin(path) => vec![vec![Piece::Origin]],
                // `const { API_URL } = process.env`, and a constant that holds one.
                ["process" | "Bun", "env", name] | ["import", "meta", "env", name] => {
                    vec![vec![Piece::Setting {
                        name: (*name).to_string(),
                        default: None,
                    }]]
                }
                _ => vec![vec![Piece::Open]],
            },
            Value::Outside(outside) => vec![vec![Piece::Setting {
                name: format!(
                    "{}:{}",
                    self.source_of(at.file, outside.specifier),
                    outside.path.join(".")
                ),
                default: None,
            }]],
            _ => vec![vec![Piece::Open]],
        };
        // A value that is not shown still has a name when it is one for the whole app: the same
        // name then always means the same value.
        if read.as_slice() == [vec![Piece::Open]] {
            let root = written
                .split(['.', '[', '?', '!'])
                .next()
                .unwrap_or_default();
            let shared = root == "this" || module.is_top_level(root, at.node);
            if shared {
                return vec![vec![Piece::Setting {
                    name: format!("{}:{written}", self.program.path(at.file)),
                    default: None,
                }]];
            }
        }
        read
    }

    /// The name of a module that is not read: a file by its path from the top of the repository,
    /// so two files that import it mean the same one.
    fn source_of(&self, from: FileId, specifier: &str) -> String {
        if specifier.starts_with('.') {
            let folder = directory_of(self.program.path(from));
            normalize_join(folder, specifier)
        } else {
            specifier.to_string()
        }
    }

    fn call(&self, at: At, left: usize) -> Vec<Text<'s>> {
        let open = || vec![vec![Piece::Open]];
        let Some(module) = self.program.module(at.file) else {
            return open();
        };
        let tree = &module.tree;
        let here = |node| At {
            file: at.file,
            node,
        };
        if let Some(name) = environment(tree.text(at.node)) {
            return vec![vec![Piece::Setting {
                name: name.to_string(),
                default: None,
            }]];
        }
        let Some(function) = tree.child(at.node, "function") else {
            return open();
        };
        let arguments = module.arguments(at.node);
        if tree.is(function, "member_expression") {
            let object = tree.child(function, "object");
            let name = tree
                .child(function, "property")
                .map_or("", |p| tree.text(p));
            if let Some(object) = object {
                match name {
                    "toString" | "toJSON" => return self.read_in(here(object), left),
                    "concat" => {
                        let parts = std::iter::once(object)
                            .chain(arguments)
                            .map(|n| self.read_in(here(n), left))
                            .collect();
                        return join(parts);
                    }
                    "join" if tree.is(module.bare(object), "array") => {
                        return self.joined(here(module.bare(object)), &arguments, left);
                    }
                    "replace" if trims_slashes(tree, &arguments) => {
                        return self.read_in(here(object), left);
                    }
                    "replace" | "replaceAll" | "slice" | "substring" | "substr" | "trim"
                    | "trimStart" | "trimEnd" | "toLowerCase" | "toUpperCase" | "split"
                    | "padStart" | "normalize" => {
                        let changes = self
                            .read_in(here(object), left)
                            .iter()
                            .flatten()
                            .any(|p| matches!(p, Piece::Param(_) | Piece::Changed));
                        let piece = if changes { Piece::Changed } else { Piece::Open };
                        return vec![vec![piece]];
                    }
                    _ => {}
                }
            }
        }
        let first = arguments.first().map(|a| here(*a));
        if let ("encodeURIComponent" | "encodeURI" | "String", Some(first)) =
            (tree.text(function), first)
        {
            return self.read_in(first, left);
        }
        let Some(target) = self.program.callee(at) else {
            return open();
        };
        let returns = self.program.returns(target);
        if returns.is_empty() {
            return open();
        }
        let texts: Vec<Text> = returns
            .into_iter()
            .flat_map(|r| self.read_in(r, left))
            .collect();
        let arguments: Vec<At> = arguments.into_iter().map(here).collect();
        self.fill(capped(texts), target, &arguments, left)
    }

    /// `["", "orders", id].join("/")`.
    fn joined(&self, array: At, arguments: &[NodeId], left: usize) -> Vec<Text<'s>> {
        let Some(module) = self.program.module(array.file) else {
            return vec![vec![Piece::Open]];
        };
        let between = match arguments.first() {
            None => vec![text(",".to_string())],
            // It may be a name, or anything else that is no text here.
            Some(node) => {
                let node = *node;
                self.read_in(At { node, ..array }, left)
            }
        };
        let mut parts = Vec::new();
        for (i, item) in module.tree.children(array.node).enumerate() {
            if module.tree.is(item, "spread_element") {
                parts.push(vec![vec![Piece::Open]]);
                continue;
            }
            if i > 0 {
                parts.push(between.clone());
            }
            parts.push(self.read_in(
                At {
                    file: array.file,
                    node: item,
                },
                left,
            ));
        }
        join(parts)
    }

    /// `new URL(path, base)` and `new URLSearchParams({ ... })`.
    fn built(&self, at: At, left: usize) -> Vec<Text<'s>> {
        let open = || vec![vec![Piece::Open]];
        let Some(module) = self.program.module(at.file) else {
            return open();
        };
        let tree = &module.tree;
        let class = tree
            .child(at.node, "constructor")
            .map_or("", |c| tree.text(c));
        let arguments = module.arguments(at.node);
        let here = |node| At {
            file: at.file,
            node,
        };
        match (class, arguments.as_slice()) {
            ("URLSearchParams", _) => vec![vec![super::app::fields::query(self.program, at)]],
            ("URL", [path, rest @ ..]) => {
                let paths = self.read_in(here(*path), left);
                // Names may still be added through `searchParams`.
                let more = vec![vec![Piece::Query(Vec::new(), false)]];
                let Some(base) = rest.first() else {
                    return join(vec![paths, more]);
                };
                let bases: Vec<Text> = self
                    .read_in(here(*base), left)
                    .into_iter()
                    .map(|b| origin_of(&b))
                    .collect();
                let whole = paths.iter().all(|p| match p.first() {
                    Some(Piece::Text(t)) => t.starts_with('/') || t.contains("://"),
                    Some(Piece::Param(_)) => true,
                    _ => false,
                });
                if whole {
                    join(vec![bases, paths, more])
                } else {
                    open()
                }
            }
            _ => open(),
        }
    }

    /// Put what a caller gives in the place of the parameters of `function`.
    pub(crate) fn filled(
        &self,
        texts: &[Text<'s>],
        function: At,
        arguments: &[At],
    ) -> Vec<Text<'s>> {
        self.fill(texts.to_vec(), function, arguments, MAX_FOLLOW)
    }

    fn fill(
        &self,
        texts: Vec<Text<'s>>,
        function: At,
        arguments: &[At],
        left: usize,
    ) -> Vec<Text<'s>> {
        let filled = texts
            .into_iter()
            .flat_map(|one| {
                let parts = one
                    .into_iter()
                    .map(|piece| match piece {
                        Piece::Param(param) if param.function == function => {
                            self.argument(&param, arguments, left)
                        }
                        other => vec![vec![other]],
                    })
                    .collect();
                join(parts)
            })
            .collect();
        capped(filled)
    }

    fn argument(&self, param: &ParamRef<'s>, arguments: &[At], left: usize) -> Vec<Text<'s>> {
        match given(self.program, param, arguments) {
            Given::Code(at) => self.read_in(at, left),
            Given::Param(mut handed) => {
                handed.default = handed.default.or(param.default);
                vec![vec![Piece::Param(handed)]]
            }
            Given::Nothing => match param.default {
                Some(default) => self.read_in(default, left),
                None => vec![vec![Piece::Nothing]],
            },
            Given::Unknown => vec![vec![Piece::Open]],
        }
    }
}

/// What a caller gives for a parameter.
#[derive(Debug, Clone)]
pub(crate) enum Given<'s> {
    Code(At),
    /// A parameter of the function the caller itself is in.
    Param(ParamRef<'s>),
    Nothing,
    Unknown,
}

/// The argument of a call that fills `param`.
pub(crate) fn given<'s>(
    program: &Program<'s>,
    param: &ParamRef<'s>,
    arguments: &[At],
) -> Given<'s> {
    let spread = arguments
        .iter()
        .position(|a| program.kind(*a) == "spread_element")
        .unwrap_or(usize::MAX);
    if param.index >= spread {
        // `(...args) => api("get", ...args)` hands its own arguments on, one place further.
        let last = arguments
            .get(spread)
            .filter(|_| spread + 1 == arguments.len());
        return match last.and_then(|at| program.rest_of(*at).map(|rest| (at.file, rest))) {
            Some((file, rest)) => {
                let mut handed = ParamRef::new(file, rest);
                handed.index += param.index - spread;
                handed.path = param.path.clone();
                Given::Param(handed)
            }
            None => Given::Unknown,
        };
    }
    let Some(argument) = arguments.get(param.index) else {
        return Given::Nothing;
    };
    if param.path.is_empty() {
        return Given::Code(*argument);
    }
    let mut value = program.value(*argument);
    for key in &param.path {
        if matches!(value, Value::Absent) {
            return Given::Nothing;
        }
        value = program.member_of(value, key);
    }
    match value {
        Value::Code(at) => Given::Code(at),
        Value::Param(file, inner) => Given::Param(ParamRef::new(file, &inner)),
        Value::Absent => Given::Nothing,
        _ => Given::Unknown,
    }
}

fn text<'s>(written: String) -> Text<'s> {
    vec![Piece::Text(written)]
}

/// The text when it has no hole.
pub(crate) fn plain(pieces: &[Piece<'_>]) -> Option<String> {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

/// Every way to write the parts one after the other, texts beside each other merged.
fn join<'s>(parts: Vec<Vec<Text<'s>>>) -> Vec<Text<'s>> {
    let mut all: Vec<Text> = vec![Vec::new()];
    for part in parts {
        if all.len() * part.len() > MAX_VARIANTS {
            return vec![vec![Piece::Open]];
        }
        all = all
            .iter()
            .flat_map(|before| {
                part.iter().map(move |after| {
                    let mut one = before.clone();
                    for piece in after {
                        match (one.last_mut(), piece) {
                            (Some(Piece::Text(t)), Piece::Text(more)) => t.push_str(more),
                            (_, Piece::Text(empty)) if empty.is_empty() => {}
                            _ => one.push(piece.clone()),
                        }
                    }
                    one
                })
            })
            .collect();
    }
    all
}

/// The variants without repeats, or one that shows nothing when there are too many.
fn capped(mut all: Vec<Text<'_>>) -> Vec<Text<'_>> {
    let mut kept: Vec<Text<'_>> = Vec::new();
    for one in all.drain(..) {
        if !kept.contains(&one) {
            kept.push(one);
        }
        if kept.len() > MAX_VARIANTS {
            return vec![vec![Piece::Open]];
        }
    }
    kept
}

/// Escapes a client writes in an address are `\/`, `\"` and the like: the sign itself. Signs
/// that are written as a number (`\u00fc`, `\u{fc}`, `\xfc`) are read as what they stand for.
fn unescape(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, escape)) = rest.split_once('\\') {
        out.push_str(before);
        if let Some((sign, behind)) = numbered(escape) {
            out.push(sign);
            rest = behind;
            continue;
        }
        let mut signs = escape.chars();
        out.extend(signs.next());
        rest = signs.as_str();
    }
    out.push_str(rest);
    out
}

/// The sign that `u00fc`, `u{fc}` or `xfc` stands for, and what comes behind it.
fn numbered(escape: &str) -> Option<(char, &str)> {
    let (digits, behind) = if let Some(open) = escape.strip_prefix("u{") {
        open.split_once('}')?
    } else if let Some(four) = escape.strip_prefix('u') {
        (four.get(..4)?, four.get(4..)?)
    } else {
        let two = escape.strip_prefix('x')?;
        (two.get(..2)?, two.get(2..)?)
    };
    let is_number = digits.chars().all(|d| d.is_ascii_hexdigit());
    let sign = is_number.then(|| u32::from_str_radix(digits, 16).ok())??;
    Some((char::from_u32(sign)?, behind))
}

/// Whether `replace` gets `/\/+$/` or `/^\/+/` and an empty text: it takes slashes off one end.
/// Slashes that follow each other count as one when the text is read as a path, so nothing
/// changes.
fn trims_slashes(tree: &Syntax<'_>, arguments: &[NodeId]) -> bool {
    let [pattern, with] = arguments else {
        return false;
    };
    tree.is(*pattern, "regex")
        && matches!(
            tree.text(*pattern),
            r"/^\//" | r"/^\/+/" | r"/^\/*/" | r"/\/$/" | r"/\/+$/" | r"/\/*$/" | r"/^\/+|\/+$/g"
        )
        && tree.is(*with, "string")
        && unquote(tree.text(*with)).is_empty()
}

/// The name of an environment variable, when `written` reads one.
fn environment(written: &str) -> Option<&str> {
    let is_name = |n: &&str| {
        !n.is_empty()
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
    };
    let rest = ["process.env", "import.meta.env", "Bun.env"]
        .iter()
        .find_map(|p| written.strip_prefix(p));
    if let Some(rest) = rest {
        let dotted = rest.strip_prefix("?.").or_else(|| rest.strip_prefix('.'));
        let indexed = rest
            .strip_prefix('[')
            .and_then(|r| r.strip_suffix(']'))
            // `process.env[name]` doesn't say which one.
            .filter(|key| key.starts_with(['"', '\'', '`']))
            .map(unquote);
        return dotted.or(indexed).filter(is_name);
    }
    written
        .strip_prefix("Deno.env.get(")
        .and_then(|r| r.strip_suffix(')'))
        .map(unquote)
        .filter(is_name)
}

/// `window.location.origin` and the other names of the page's own address.
fn is_own_origin(path: &[&str]) -> bool {
    let path = match path {
        ["window" | "globalThis" | "self" | "document", rest @ ..] => rest,
        all => all,
    };
    matches!(
        path,
        ["location"] | ["location", "origin" | "href"] | ["origin"] | ["baseURI"]
    )
}

/// The part of a base that a path starting with `/` keeps: everything before the base's own path.
pub(crate) fn origin_of<'s>(base: &Text<'s>) -> Text<'s> {
    let mut out = Text::new();
    for piece in base {
        match piece {
            Piece::Text(t) => {
                let host = t.find("://").map_or(0, |i| i + 3);
                match t[host..].find('/') {
                    Some(slash) => {
                        if host + slash > 0 {
                            out.push(Piece::Text(t[..host + slash].to_string()));
                        }
                        return out;
                    }
                    None => out.push(piece.clone()),
                }
            }
            other => out.push(other.clone()),
        }
    }
    out
}

//! Which names a function tells apart: `switch (job.name)`, `if (job.name === ...)`, a table of
//! functions by name.
//!
//! The function is walked as if it got a name that nothing in it mentions. When it visibly does
//! nothing then, the names it mentions are the ones it takes. When it works all the same, it takes
//! every name. When the walk meets something it can't follow on that way, nobody can tell.

use std::collections::HashMap;

use super::code::{Code, Maker, Written};
use super::pattern::{Pattern, Piece};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Value};

/// Functions of the repository that are walked into.
const MAX_FUNCTIONS: usize = 4;
/// Uses of one table that are looked at.
const MAX_USES: usize = 200;
/// What `console` can do. The logger of a package calls it the same.
pub(super) const LOGS: &[&str] = &["log", "debug", "info", "warn", "error", "trace"];

/// One name a function takes.
pub(super) struct Taken {
    pub(super) name: Written,
    pub(super) at: At,
    /// Names with the same one are handled by the same code.
    pub(super) handler: String,
}

pub(super) enum Takes {
    Every,
    CannotTell,
    These(Vec<Taken>),
}

/// What the function `of` takes, that gets something with the name under `key` as its first
/// argument.
pub(super) fn takes(code: &Code<'_, '_>, of: At, key: &str) -> Takes {
    let mut walk = Walk {
        code,
        key,
        names: Vec::new(),
        works: false,
        is_lost: false,
        ran_before: false,
        stops: false,
        functions: MAX_FUNCTIONS,
    };
    walk.function(of, &[Val::Whole], &Env::new());
    // A function that never looks at the name does the same for every name, also when it waits
    // for something first.
    if walk.is_lost || (walk.ran_before && !walk.names.is_empty()) {
        Takes::CannotTell
    } else if walk.works || walk.names.is_empty() {
        Takes::Every
    } else {
        Takes::These(walk.names)
    }
}

/// What an expression is, when the name is one that nothing mentions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Val {
    /// What has the name: the job.
    Whole,
    Name,
    /// Made from the name in a way that is not followed.
    FromName,
    Nothing,
    Other,
}

impl Val {
    fn has_name(self) -> bool {
        matches!(self, Val::Whole | Val::Name | Val::FromName)
    }
}

/// How a statement ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
    On,
    /// Out of a loop or a `switch`.
    Out,
    Back,
}

type Env = HashMap<String, Val>;

struct Walk<'c, 'p, 's> {
    code: &'c Code<'p, 's>,
    key: &'c str,
    names: Vec<Taken>,
    /// Something is done for a name that nothing mentions.
    works: bool,
    is_lost: bool,
    /// Something ran that may be the work itself or only its preparation. It matters when the
    /// function tells names apart: whatever ran before may be for every name.
    ran_before: bool,
    /// The last expression throws.
    stops: bool,
    functions: usize,
}

impl Walk<'_, '_, '_> {
    fn kind(&self, at: At) -> &'static str {
        self.code.program.kind(at)
    }

    fn text(&self, at: At) -> &str {
        let module = self.code.program.module(at.file);
        module.map_or("", |m| m.tree.text(at.node))
    }

    fn child(&self, at: At, field: &str) -> Option<At> {
        let node = self
            .code
            .program
            .module(at.file)?
            .tree
            .child(at.node, field)?;
        Some(At {
            file: at.file,
            node,
        })
    }

    fn children(&self, at: At) -> Vec<At> {
        let Some(module) = self.code.program.module(at.file) else {
            return Vec::new();
        };
        let nodes = module.tree.children(at.node);
        nodes
            .filter(|n| !module.tree.is(*n, "comment"))
            .map(|node| At {
                file: at.file,
                node,
            })
            .collect()
    }

    fn bare(&self, at: At) -> At {
        let module = self.code.program.module(at.file);
        At {
            file: at.file,
            node: module.map_or(at.node, |m| m.bare(at.node)),
        }
    }

    fn nodes(&self, at: At) -> Vec<At> {
        let Some(module) = self.code.program.module(at.file) else {
            return Vec::new();
        };
        let all = module.tree.subtree_without(at.node, is_function);
        all.map(|node| At {
            file: at.file,
            node,
        })
        .collect()
    }

    fn place(&self, at: At) -> String {
        let module = self.code.program.module(at.file);
        let start = module.map_or(0, |m| m.tree.span(at.node).0);
        format!("{}:{start}", self.code.program.path(at.file))
    }

    // ── functions ────────────────────────────────────────────────────────────

    fn function(&mut self, function: At, given: &[Val], around: &Env) {
        let Some(left) = self.functions.checked_sub(1) else {
            self.is_lost = true;
            return;
        };
        self.functions = left;
        let mut env = around.clone();
        let parameters = match self.child(function, "parameters") {
            Some(all) => self.children(all),
            None => self.child(function, "parameter").into_iter().collect(),
        };
        let given = given.iter().chain(std::iter::repeat(&Val::Other));
        for (parameter, value) in parameters.into_iter().zip(given) {
            let name = self.child(parameter, "pattern").unwrap_or(parameter);
            self.bind(name, *value, &mut env);
        }
        if let Some(body) = self.child(function, "body") {
            if self.kind(body) == "statement_block" {
                self.statement(body, &mut env);
            } else {
                self.effect(body, &mut env);
            }
        }
        self.stops = false;
        self.functions += 1;
    }

    /// `name`, `{ name, data }`, `{ name: kind }`.
    fn bind(&self, pattern: At, value: Val, env: &mut Env) {
        match self.kind(pattern) {
            "identifier" => {
                env.insert(self.text(pattern).to_string(), value);
            }
            "object_pattern" => {
                for part in self.children(pattern) {
                    let (key, name) = match self.kind(part) {
                        "pair_pattern" => (self.child(part, "key"), self.child(part, "value")),
                        "object_assignment_pattern" => {
                            let name = self.child(part, "left");
                            (name, name)
                        }
                        "rest_pattern" => {
                            for name in self.children(part) {
                                self.bind(name, value, env);
                            }
                            continue;
                        }
                        _ => (Some(part), Some(part)),
                    };
                    let (Some(key), Some(name)) = (key, name) else {
                        continue;
                    };
                    let value = self.member(value, self.text(key));
                    if self.kind(name) == "shorthand_property_identifier_pattern" {
                        env.insert(self.text(name).to_string(), value);
                    } else {
                        self.bind(name, value, env);
                    }
                }
            }
            _ => {
                for part in self.nodes(pattern) {
                    if self.kind(part) == "identifier" {
                        env.insert(
                            self.text(part).to_string(),
                            if value.has_name() {
                                Val::FromName
                            } else {
                                Val::Other
                            },
                        );
                    }
                }
            }
        }
    }

    fn member(&self, of: Val, key: &str) -> Val {
        match of {
            Val::Whole if key == self.key => Val::Name,
            Val::Whole | Val::Other => Val::Other,
            Val::Name | Val::FromName => Val::FromName,
            Val::Nothing => Val::Nothing,
        }
    }

    // ── statements ───────────────────────────────────────────────────────────

    fn statement(&mut self, at: At, env: &mut Env) -> Goes {
        let goes = self.goes(at, env);
        if std::mem::take(&mut self.stops) {
            Goes::Back
        } else {
            goes
        }
    }

    fn all(&mut self, statements: &[At], env: &mut Env) -> Goes {
        for statement in statements {
            match self.statement(*statement, env) {
                Goes::On => {}
                goes => return goes,
            }
        }
        Goes::On
    }

    fn goes(&mut self, at: At, env: &mut Env) -> Goes {
        match self.kind(at) {
            "statement_block" => self.all(&self.children(at), env),
            "expression_statement" => {
                for part in self.children(at) {
                    self.effect(part, env);
                }
                Goes::On
            }
            "lexical_declaration" | "variable_declaration" => {
                for one in self.children(at) {
                    let value = self.child(one, "value");
                    let value = value.map_or(Val::Nothing, |v| self.value(v, env));
                    if let Some(name) = self.child(one, "name") {
                        self.bind(name, value, env);
                    }
                }
                Goes::On
            }
            "return_statement" => {
                for part in self.children(at) {
                    self.effect(part, env);
                }
                Goes::Back
            }
            "throw_statement" => Goes::Back,
            "break_statement" | "continue_statement" => Goes::Out,
            "if_statement" => self.if_statement(at, env),
            "switch_statement" => self.switch_statement(at, env),
            "try_statement" => {
                let body = self.child(at, "body");
                let goes = body.map_or(Goes::On, |b| self.statement(b, env));
                let last = self.child(at, "finalizer");
                let last = last.map(|l| self.child(l, "body").unwrap_or(l));
                match last.map_or(Goes::On, |l| self.statement(l, env)) {
                    Goes::On => goes,
                    last => last,
                }
            }
            "for_statement" | "for_in_statement" | "while_statement" | "do_statement" => {
                if let Some(body) = self.child(at, "body") {
                    self.statement(body, &mut env.clone());
                }
                Goes::On
            }
            "function_declaration"
            | "class_declaration"
            | "type_alias_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "empty_statement" => Goes::On,
            _ => {
                self.is_lost = true;
                Goes::On
            }
        }
    }

    fn if_statement(&mut self, at: At, env: &mut Env) -> Goes {
        let handler = self.place(at);
        let holds = self.child(at, "condition");
        let holds = holds.and_then(|c| self.holds(c, &handler, env));
        let yes = self.child(at, "consequence");
        let no = self.child(at, "alternative").map(|no| {
            let inner = self.children(no);
            match self.kind(no) {
                "else_clause" => inner.first().copied().unwrap_or(no),
                _ => no,
            }
        });
        let mut run =
            |branch: Option<At>, env: &mut Env| branch.map_or(Goes::On, |b| self.statement(b, env));
        match holds {
            Some(true) => run(yes, env),
            Some(false) => run(no, env),
            None => {
                let (one, other) = (run(yes, &mut env.clone()), run(no, env));
                if one == other {
                    one
                } else {
                    Goes::On
                }
            }
        }
    }

    fn switch_statement(&mut self, at: At, env: &mut Env) -> Goes {
        let value = self.child(at, "value");
        let value = value.map_or(Val::Other, |v| self.value(v, env));
        let cases = self.child(at, "body").map(|b| self.children(b));
        let cases = cases.unwrap_or_default();
        let body_of = |walk: &Self, case: At| -> Vec<At> {
            let test = walk.child(case, "value");
            let mut parts = walk.children(case);
            parts.retain(|p| Some(*p) != test);
            parts
        };
        let bodies: Vec<Vec<At>> = cases.iter().map(|c| body_of(self, *c)).collect();
        let default = cases.iter().position(|c| self.kind(*c) == "switch_default");
        match value {
            Val::Name => {
                for (n, case) in cases.iter().enumerate() {
                    let Some(test) = self.child(*case, "value") else {
                        continue;
                    };
                    // Cases without code of their own run that of the next one.
                    let runs = (n..cases.len()).find(|m| !bodies[*m].is_empty());
                    let handler = self.place(cases[runs.unwrap_or(n)]);
                    self.takes(test, &handler);
                }
            }
            Val::FromName => self.is_lost = true,
            Val::Whole | Val::Nothing | Val::Other => {
                for (case, body) in cases.iter().zip(&bodies) {
                    if let Some(test) = self.child(*case, "value") {
                        self.is_lost |= self.value(test, env).has_name();
                    }
                    self.all(body, &mut env.clone());
                }
                return Goes::On;
            }
        }
        let from = default.unwrap_or(cases.len());
        for body in &bodies[from..] {
            match self.all(body, env) {
                Goes::On => {}
                Goes::Out => return Goes::On,
                Goes::Back => return Goes::Back,
            }
        }
        Goes::On
    }

    // ── conditions ───────────────────────────────────────────────────────────

    /// The names an expression stands for are taken by `handler`.
    fn takes(&mut self, names: At, handler: &str) {
        for name in self.code.names(names) {
            self.names.push(Taken {
                name,
                at: names,
                handler: handler.to_string(),
            });
        }
    }

    /// Whether a condition holds, or `None` when that has nothing to do with the name.
    fn holds(&mut self, at: At, handler: &str, env: &mut Env) -> Option<bool> {
        let at = self.bare(at);
        match self.kind(at) {
            "true" => return Some(true),
            "false" => return Some(false),
            "unary_expression" if self.text(at).starts_with('!') => {
                let inner = self.child(at, "argument")?;
                return self.holds(inner, handler, env).map(|h| !h);
            }
            "binary_expression" => {
                let (left, right) = (self.child(at, "left")?, self.child(at, "right")?);
                match self.operator(at, left, right).as_str() {
                    "&&" => {
                        return match self.holds(left, handler, env) {
                            Some(false) => Some(false),
                            left => match (left, self.holds(right, handler, env)) {
                                (_, Some(false)) => Some(false),
                                (Some(true), right) => right,
                                _ => None,
                            },
                        }
                    }
                    "||" => {
                        return match self.holds(left, handler, env) {
                            Some(true) => Some(true),
                            left => match (left, self.holds(right, handler, env)) {
                                (_, Some(true)) => Some(true),
                                (Some(false), right) => right,
                                _ => None,
                            },
                        }
                    }
                    sign @ ("===" | "==" | "!==" | "!=") => {
                        let is_same = matches!(sign, "===" | "==");
                        let (one, other) = (self.value(left, env), self.value(right, env));
                        let names = match (one, other) {
                            (Val::Name, Val::Other) => right,
                            (Val::Other, Val::Name) => left,
                            (Val::Nothing, Val::Nothing) => return Some(is_same),
                            _ => {
                                self.is_lost |= one.has_name() || other.has_name();
                                return None;
                            }
                        };
                        self.takes(names, handler);
                        return Some(!is_same);
                    }
                    "in" if self.value(left, env) == Val::Name => {
                        return match self.table(right) {
                            Val::Nothing => Some(false),
                            _ => {
                                self.is_lost = true;
                                None
                            }
                        };
                    }
                    _ => {}
                }
            }
            "call_expression" => {
                if let Some((object, method)) = self.code.method(at) {
                    let first = self.code.argument(at, 0);
                    // `["a", "b"].includes(job.name)`
                    if let ("includes", Some(first)) = (method, first) {
                        if self.value(first, env) == Val::Name {
                            let list = match self.code.program.value(object) {
                                Value::Code(list) => self.code.items(list),
                                _ => None,
                            };
                            let Some(items) = list else {
                                self.is_lost = true;
                                return None;
                            };
                            for item in items {
                                self.takes(item, handler);
                            }
                            return Some(false);
                        }
                    }
                    // `job.name.startsWith("mail:")`
                    if let ("startsWith", Some(first)) = (method, first) {
                        if self.value(object, env) == Val::Name {
                            for start in self.code.names(first) {
                                let pieces = start.pattern.pieces().iter().cloned();
                                let name = Pattern::new(pieces.chain([Piece::Any]));
                                self.names.push(Taken {
                                    name: Written {
                                        pattern: name,
                                        ..start
                                    },
                                    at: first,
                                    handler: handler.to_string(),
                                });
                            }
                            return Some(false);
                        }
                    }
                }
            }
            _ => {}
        }
        match self.value(at, env) {
            Val::Nothing => Some(false),
            Val::Whole | Val::Name => Some(true),
            Val::FromName => {
                self.is_lost = true;
                None
            }
            Val::Other => None,
        }
    }

    fn operator(&self, at: At, left: At, right: At) -> String {
        let Some(tree) = self.code.program.module(at.file).map(|m| &m.tree) else {
            return String::new();
        };
        let between = tree.between(tree.span(left.node).1, tree.span(right.node).0);
        between.trim().to_string()
    }

    // ── expressions ──────────────────────────────────────────────────────────

    /// What `table[job.name]` gives: nothing, and the names are the keys of the table.
    fn table(&mut self, object: At) -> Val {
        let Value::Code(table) = self.code.program.value(object) else {
            return Val::FromName;
        };
        if self.kind(table) != "object"
            || self.may_get_more(object)
            || self
                .name_of(table)
                .is_some_and(|name| self.may_get_more(name))
        {
            return Val::FromName;
        }
        let entries = self.children(table);
        if entries.iter().any(|e| self.kind(*e) == "spread_element") {
            return Val::FromName;
        }
        for entry in entries {
            let key = self
                .child(entry, "key")
                .or_else(|| self.child(entry, "name"));
            let key = key.unwrap_or(entry);
            let value = self.child(entry, "value").unwrap_or(entry);
            let handler = self.code.handler(value);
            let handler = handler.unwrap_or_else(|| self.place(entry));
            if self.kind(key) == "computed_property_name" {
                for inner in self.children(key) {
                    self.takes(inner, &handler);
                }
                continue;
            }
            let name = self.text(key).trim_matches(['"', '\'']).to_string();
            self.names.push(Taken {
                name: Written {
                    from: vec![key],
                    ..Written::of(Pattern::text(&name))
                },
                at: key,
                handler,
            });
        }
        Val::Nothing
    }

    /// The name in `const handlers = { ... }`, which may stand in another file.
    fn name_of(&self, value: At) -> Option<At> {
        let tree = &self.code.program.module(value.file)?.tree;
        let mut up = tree.parent(value.node);
        while matches!(tree.kind(up), "as_expression" | "satisfies_expression") {
            up = tree.parent(up);
        }
        let name = tree.child(up, "name")?;
        tree.is(up, "variable_declarator").then_some(At {
            node: name,
            ..value
        })
    }

    /// Whether something is put into the table after it is made, or may be: `handlers.refund = f`,
    /// `register(handlers)`.
    fn may_get_more(&self, table: At) -> bool {
        let Some(module) = self.code.program.module(table.file) else {
            return true;
        };
        let tree = &module.tree;
        let name = module.bare(table.node);
        if !tree.is(name, "identifier") {
            return false;
        }
        let (uses, all) = module.uses_of(tree.text(name), name, MAX_USES);
        !all || uses.into_iter().any(|node| {
            let up = tree.parent(node);
            match tree.kind(up) {
                "member_expression" | "subscript_expression" => {
                    let set = tree.parent(up);
                    tree.is(set, "assignment_expression") && tree.child(set, "left") == Some(up)
                }
                "arguments" => {
                    let call = At {
                        file: table.file,
                        node: tree.parent(up),
                    };
                    // `Object.keys(handlers)` only looks at it.
                    let of = self.code.called_from(call);
                    !matches!(of, Some((package, path)) if package.is_empty()
                        && path.first() == Some(&"Object")
                        && path.last() != Some(&"assign"))
                }
                _ => false,
            }
        })
    }

    fn value(&mut self, at: At, env: &mut Env) -> Val {
        let is_awaited = self.kind(at) == "await_expression";
        let at = self.bare(at);
        match self.kind(at) {
            "undefined" | "null" => Val::Nothing,
            "identifier" => match self.text(at) {
                "undefined" => Val::Nothing,
                name => env.get(name).copied().unwrap_or(Val::Other),
            },
            "member_expression" => {
                let of = self.child(at, "object").map(|o| self.value(o, env));
                let key = self.child(at, "property");
                let key = key.map(|k| self.text(k).to_string()).unwrap_or_default();
                self.member(of.unwrap_or(Val::Other), &key)
            }
            "subscript_expression" => {
                let index = self.child(at, "index").map(|i| self.value(i, env));
                match (index, self.child(at, "object")) {
                    (Some(Val::Name), Some(object)) => self.table(object),
                    (Some(index), _) if index.has_name() => Val::FromName,
                    // `job.name.split(":")[0]`
                    (_, Some(object)) => match self.value(object, env) {
                        Val::Nothing => Val::Nothing,
                        of if of.has_name() => Val::FromName,
                        _ => Val::Other,
                    },
                    _ => Val::Other,
                }
            }
            "binary_expression" => {
                let (Some(left), Some(right)) = (self.child(at, "left"), self.child(at, "right"))
                else {
                    return Val::Other;
                };
                let sign = self.operator(at, left, right);
                let one = self.value(left, env);
                match (sign.as_str(), one) {
                    ("??" | "||", Val::Nothing) => self.value(right, env),
                    ("??" | "||", Val::Name | Val::Whole) => one,
                    ("&&", Val::Nothing) => Val::Nothing,
                    _ => self.mixed(at, env),
                }
            }
            "ternary_expression" => {
                let handler = self.place(at);
                let holds = self.child(at, "condition");
                let holds = holds.and_then(|c| self.holds(c, &handler, env));
                let branch = match holds {
                    Some(true) => self.child(at, "consequence"),
                    Some(false) => self.child(at, "alternative"),
                    None => None,
                };
                match branch {
                    Some(branch) => self.value(branch, env),
                    None => self.mixed(at, env),
                }
            }
            "call_expression" | "new_expression" => self.called(at, env, is_awaited),
            kind if is_function(kind) => Val::Other,
            _ => self.mixed(at, env),
        }
    }

    /// Anything else: it may be made from the name.
    fn mixed(&mut self, at: At, env: &mut Env) -> Val {
        let mut found = Val::Other;
        for part in self.nodes(at) {
            match self.kind(part) {
                "identifier" | "shorthand_property_identifier" => {
                    let known = env.get(self.text(part)).copied();
                    let is_other_key = self.is_key_beside_the_name(part);
                    if known.is_some_and(Val::has_name) && !is_other_key {
                        found = Val::FromName;
                    }
                }
                "call_expression" if part != at => {
                    self.called(part, env, true);
                }
                _ => {}
            }
        }
        found
    }

    /// `job` in `job.data`.
    fn is_key_beside_the_name(&self, at: At) -> bool {
        let Some(tree) = self.code.program.module(at.file).map(|m| &m.tree) else {
            return false;
        };
        let up: NodeId = tree.parent(at.node);
        let key = tree.child(up, "property").map(|k| tree.text(k));
        tree.is(up, "member_expression") && key.is_some_and(|k| k != self.key)
    }

    /// The value of a call. What it does before the function looks at the name may be the work
    /// itself or only its preparation.
    fn called(&mut self, at: At, env: &mut Env, is_awaited: bool) -> Val {
        if self.is_quiet(at, env) {
            return Val::Other;
        }
        let given = self.given(at, env);
        if given.contains(&Val::Whole) {
            self.run(at, &given, env);
            return Val::Other;
        }
        let of = self.child(at, "function").map(|f| self.value(f, env));
        if of == Some(Val::FromName) || given.iter().any(|v| v.has_name()) {
            // `job.name.trim()` does no work, `table[job.name](job.data)` does.
            let function = self.child(at, "function").map(|f| self.bare(f));
            let is_run = of == Some(Val::FromName)
                && function.is_some_and(|f| self.kind(f) != "member_expression");
            self.is_lost |= is_awaited || is_run;
            return Val::FromName;
        }
        // `Date.now()`, `new Map()`: the language itself, and nothing to wait for.
        let is_language = self.code.called_from(at).is_some_and(|(p, _)| p.is_empty());
        self.ran_before |= is_awaited || !is_language;
        Val::Other
    }

    fn given(&mut self, call: At, env: &mut Env) -> Vec<Val> {
        let arguments = self.code.arguments(call);
        arguments.into_iter().map(|a| self.value(a, env)).collect()
    }

    /// A line in the log, or something the job itself does, like saying how far it is.
    fn is_quiet(&mut self, call: At, env: &mut Env) -> bool {
        let Some((object, method)) = self.code.method(call) else {
            return false;
        };
        if self.value(object, env) == Val::Whole {
            return true;
        }
        if !LOGS.contains(&method) {
            return false;
        }
        match self.code.called_from(call) {
            Some((package, path)) if package.is_empty() => path.first() == Some(&"console"),
            // Something else may call what it does `log`. What is waited for is no line in a log.
            _ => {
                self.code.program.callee(call).is_none()
                    && matches!(self.code.maker(object), Maker::Package(..))
                    && self.is_dropped(call)
            }
        }
    }

    /// Whether nothing waits for a call or takes what it gives.
    fn is_dropped(&self, call: At) -> bool {
        let module = self.code.program.module(call.file);
        module.is_some_and(|m| m.tree.is(m.tree.parent(call.node), "expression_statement"))
    }

    /// What is done with an expression that stands by itself or is given back.
    fn effect(&mut self, at: At, env: &mut Env) {
        let at = self.bare(at);
        match self.kind(at) {
            "call_expression" => {
                if self.is_quiet(at, env) {
                    return;
                }
                match self.child(at, "function").map(|f| self.value(f, env)) {
                    Some(Val::Nothing) => {
                        // `run?.(job)` does nothing, `run(job)` throws.
                        self.stops = !self.text(at).contains("?.(");
                        return;
                    }
                    Some(Val::FromName) => {
                        self.is_lost = true;
                        return;
                    }
                    _ => {}
                }
                let given = self.given(at, env);
                if given.iter().any(|v| v.has_name()) {
                    self.run(at, &given, env);
                } else {
                    self.works = true;
                }
            }
            "ternary_expression" => {
                let handler = self.place(at);
                let holds = self.child(at, "condition");
                let holds = holds.and_then(|c| self.holds(c, &handler, env));
                let (yes, no) = (self.child(at, "consequence"), self.child(at, "alternative"));
                let yes = yes.filter(|_| holds != Some(false));
                let no = no.filter(|_| holds != Some(true));
                for branch in yes.into_iter().chain(no) {
                    self.effect(branch, env);
                }
            }
            "binary_expression" => {
                let (Some(left), Some(right)) = (self.child(at, "left"), self.child(at, "right"))
                else {
                    return;
                };
                let handler = self.place(at);
                let runs = match self.operator(at, left, right).as_str() {
                    "&&" => self.holds(left, &handler, env) != Some(false),
                    "||" => self.holds(left, &handler, env) != Some(true),
                    "??" => self.value(left, env) == Val::Nothing,
                    _ => false,
                };
                if runs {
                    self.effect(right, env);
                }
            }
            "assignment_expression" => {
                let value = self.child(at, "right");
                let value = value.map_or(Val::Other, |v| self.value(v, env));
                if let Some(left) = self.child(at, "left") {
                    self.bind(left, value, env);
                }
            }
            "new_expression" => self.works = true,
            _ => {
                let calls = self.nodes(at);
                self.works |= calls.iter().any(|n| self.kind(*n) == "call_expression");
            }
        }
    }

    /// The job or its name is handed on to another function.
    fn run(&mut self, call: At, given: &[Val], env: &Env) {
        match self.code.program.callee(call) {
            Some(function) => self.function(function, given, env),
            None => self.is_lost = true,
        }
    }
}

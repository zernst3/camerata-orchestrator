//! What a call `x.exec(...)` or `x.execSync(...)` runs on, where the file shows it.
//!
//! The bundled Semgrep rule for shell commands in JavaScript reports every `x.exec(value, ...)`,
//! because `x` may be `child_process` under any name. `exec` is also how a regular expression
//! searches a text, how a SQLite client runs a statement and how a prepared query is sent, with
//! nothing but a callback. Semgrep's own knowledge of a receiver can't tell them apart safely: it
//! mixes up the fields of two classes and keeps the first value of a name that gets another one
//! later. So the receiver is read here.
//!
//! The rule also reports `spawn` and `execFile` where a shell reads the command. These names belong
//! to nothing else, so such a call always keeps the rows of its lines.
//!
//! Only a receiver whose every value the file shows counts. A parameter, an import, a name that is
//! given a second value, an object that gets an `exec` of its own and a file that does not parse
//! whole all answer "not known", and the row stays.

use crate::client_server::syntax::module::{is_class, is_function, Binding, Module, Origin};
use crate::client_server::syntax::tree::NodeId;

mod callback;
mod command;

/// A receiver of `exec` that starts no program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecReceiver {
    /// `exec` searches a text.
    RegularExpression,
    /// `exec` runs SQL text in the program itself: a value in it is SQL injection.
    SqlDatabase,
    /// `exec` gets a function and nothing else: it sends a query that was built before.
    OnlyACallback,
}

/// How many names are followed from a receiver to its value.
const STEPS: usize = 6;

/// The kinds that only mark a type or a bracket around an expression.
const CASTS: &[&str] = &["as_expression", "type_assertion", "satisfies_expression"];

/// The receiver of the `exec` calls whose value starts on `line`, when all of them are known and
/// nothing else on that line could be the command that was reported. With several kinds on one line
/// the database decides.
pub(super) fn at_line(module: &Module<'_>, line: usize) -> Option<ExecReceiver> {
    if module.tree.damaged() {
        return None;
    }
    let file = File::of(module);
    let mut found = None;
    for call in &module.calls {
        if !file.stands_on(*call, line) {
            continue;
        }
        match file.runs(*call) {
            Runs::Known(_) if found == Some(ExecReceiver::SqlDatabase) => {}
            Runs::Known(receiver) => found = Some(receiver),
            Runs::NoCommand => {}
            Runs::MayBeACommand => return None,
        }
    }
    found
}

/// Where the call starts whose command, or a part of it, stands on `line`. `None` where no call on
/// the line may run a command, and where more than one does: a row there could mean either.
pub(super) fn command_around(module: &Module<'_>, line: usize) -> Option<usize> {
    let file = File::of(module);
    let may_run = |call: &NodeId| {
        file.stands_on(*call, line) && matches!(file.runs(*call), Runs::MayBeACommand)
    };
    let commands: Vec<NodeId> = module.calls.iter().copied().filter(may_run).collect();
    // `promisify(exec)(command)` is one command: the call that gives the function is no other one.
    let gives_the_function = |call: &NodeId| {
        let called = |other: &NodeId| {
            module
                .tree
                .child(*other, "function")
                .map(|f| module.bare(f))
        };
        commands.iter().any(|other| called(other) == Some(*call))
    };
    let mut commands = commands.iter().filter(|call| !gives_the_function(call));
    match (commands.next(), commands.next()) {
        (Some(only), None) => Some(module.tree.span(*only).0),
        _ => None,
    }
}

/// What a call runs, as far as the file shows it.
enum Runs {
    /// An `exec` that starts no program.
    Known(ExecReceiver),
    NoCommand,
    MayBeACommand,
}

#[derive(Clone, Copy)]
struct File<'m, 's> {
    module: &'m Module<'s>,
    /// The method of the call that is read: `exec` or `execSync`.
    method: &'m str,
    /// Read once for all calls of a line: see [`File::replaces`].
    exec_is_replaced: bool,
    exec_sync_is_replaced: bool,
}

impl<'m, 's: 'm> File<'m, 's> {
    fn of(module: &'m Module<'s>) -> Self {
        let mut file = File {
            module,
            method: "exec",
            exec_is_replaced: false,
            exec_sync_is_replaced: false,
        };
        file.exec_is_replaced = file.replaces("exec");
        file.exec_sync_is_replaced = file.replaces("execSync");
        file
    }

    fn runs(&self, call: NodeId) -> Runs {
        let Some((object, method)) = self.object_of_exec(call) else {
            return if self.may_run_a_command(call) {
                Runs::MayBeACommand
            } else {
                Runs::NoCommand
            };
        };
        let file = File { method, ..*self };
        if file.gets_only_a_callback(call, object) {
            return Runs::Known(ExecReceiver::OnlyACallback);
        }
        file.known(object).map_or(Runs::MayBeACommand, Runs::Known)
    }

    fn text(&self, node: NodeId) -> &'s str {
        self.module.tree.text(node)
    }

    /// Whether `call` could be what a row at `line` names: it starts there, its values do, or it
    /// holds them. A callback is no command, and a function inside a value that goes on before and
    /// after `line` holds other code.
    fn stands_on(&self, call: NodeId, line: usize) -> bool {
        let tree = &self.module.tree;
        let on = |node: NodeId| tree.line(node) as usize == line;
        let holds = |node: NodeId| {
            !is_function(tree.kind(self.module.bare(node)))
                && (tree.line(node) as usize) < line
                && line <= tree.end_line(node) as usize
                && !tree.subtree(node).any(|n| {
                    is_function(tree.kind(n))
                        && (tree.line(n) as usize) < line
                        && line < tree.end_line(n) as usize
                })
        };
        on(call)
            || self
                .module
                .arguments(call)
                .into_iter()
                .any(|argument| on(argument) || holds(argument))
    }

    /// `x` of a call `x.exec(...)` or `x.execSync(...)`, and which of the two it is.
    fn object_of_exec(&self, call: NodeId) -> Option<(NodeId, &'s str)> {
        let tree = &self.module.tree;
        let function = tree.child(call, "function")?;
        if !tree.is(function, "member_expression") {
            return None;
        }
        let method = self.text(tree.child(function, "property")?);
        matches!(method, "exec" | "execSync")
            .then(|| tree.child(function, "object"))
            .flatten()
            .map(|object| (object, method))
    }

    /// What `object` is, when the file shows every value it can have.
    fn known(&self, object: NodeId) -> Option<ExecReceiver> {
        let is_replaced = if self.method == "exec" {
            self.exec_is_replaced
        } else {
            self.exec_sync_is_replaced
        };
        if is_replaced {
            return None;
        }
        // A regular expression has no `execSync`.
        if self.method == "exec" && self.is_regex(object, STEPS) {
            return Some(ExecReceiver::RegularExpression);
        }
        self.is_sqlite(object, STEPS)
            .then_some(ExecReceiver::SqlDatabase)
    }

    /// Whether the file gives anything a `method` (`exec`, `execSync`) of its own, or changes what
    /// an object inherits.
    fn replaces(&self, method: &str) -> bool {
        const CHANGE: &[&str] = &[
            "defineProperty",
            "defineProperties",
            "setPrototypeOf",
            "__defineGetter__",
        ];
        let tree = &self.module.tree;
        self.module
            .members_called(method)
            .iter()
            .any(|m| self.is_assigned(*m))
            || CHANGE.iter().any(|name| {
                let places = self.module.members_called(name);
                places.iter().any(|place| !self.marks_the_module(*place))
            })
            || self
                .module
                .members_called("__proto__")
                .iter()
                .any(|m| self.is_assigned(*m))
            // `RegExp.prototype.x = ...`, `globalThis.RegExp = ...`
            || self.module.members_called("RegExp").iter().any(|m| self.is_assigned(*m))
            || self.module.calls.iter().any(|call| {
                tree.child(*call, "function")
                    .is_some_and(|f| self.text(f) == "Object.assign")
                    && self
                        .module
                        .arguments(*call)
                        .first()
                        .is_some_and(|to| self.text(*to).contains("RegExp"))
            })
    }

    /// `Object.defineProperty(exports, ...)`, which every compiled module starts with.
    fn marks_the_module(&self, called: NodeId) -> bool {
        let call = self.module.tree.parent(called);
        self.module
            .arguments(call)
            .first()
            .is_some_and(|on| matches!(self.text(*on), "exports" | "module.exports"))
    }

    /// Whether the member `node` is given a value, also inside a pattern.
    fn is_assigned(&self, node: NodeId) -> bool {
        let tree = &self.module.tree;
        let mut at = node;
        loop {
            let up = tree.parent(at);
            match tree.kind(up) {
                "assignment_expression" | "augmented_assignment_expression" => {
                    return tree.child(up, "left") == Some(at);
                }
                "for_in_statement" => return tree.child(up, "left") == Some(at),
                "update_expression" => return true,
                "object_pattern"
                | "array_pattern"
                | "pair_pattern"
                | "rest_pattern"
                | "assignment_pattern"
                | "object_assignment_pattern"
                | "parenthesized_expression"
                | "non_null_expression"
                | "as_expression" => at = up,
                _ => return false,
            }
        }
    }

    /// Whether `node` can only be a regular expression.
    fn is_regex(&self, node: NodeId, steps: usize) -> bool {
        let tree = &self.module.tree;
        if steps == 0 {
            return false;
        }
        let node = self.module.bare(node);
        match tree.kind(node) {
            "regex" => true,
            "new_expression" => tree
                .child(node, "constructor")
                .is_some_and(|c| self.is_the_built_in(c)),
            "call_expression" => tree
                .child(node, "function")
                .is_some_and(|f| self.is_the_built_in(f)),
            "identifier" => self.is_regex_name(node, steps - 1),
            "member_expression" => self.is_regex_member(node, steps - 1),
            _ => false,
        }
    }

    /// `RegExp`, and the file does not give this name a meaning of its own.
    fn is_the_built_in(&self, name: NodeId) -> bool {
        self.text(name) == "RegExp"
            && self.module.key_of("RegExp", name).is_none()
            && !self.is_set_without_a_declaration("RegExp")
    }

    fn is_regex_name(&self, name: NodeId, steps: usize) -> bool {
        let text = self.text(name);
        if self.module.is_changed(name, Some(self.method)) {
            return false;
        }
        match self.module.binding(text, name) {
            Some(Binding::Value(value)) => {
                !self.is_set_by_a_loop(text)
                    && (self.is_regex(*value, steps)
                        || (self.has_regex_type(self.module.tree.parent(*value))
                            && !self.holds_a_cast(*value)))
            }
            Some(Binding::Param(param)) => {
                param.path.is_empty()
                    && param.default.is_none_or(|d| self.is_regex(d, steps))
                    && !self.is_set_by_a_loop(text)
                    && (self
                        .parameter(param.function, param.index)
                        .is_some_and(|p| self.has_regex_type(p))
                        || (param.index == 0
                            && self.is_called_with_each_regex(param.function, steps)))
            }
            Some(Binding::Other) => self.is_regex_of_a_loop(name, steps),
            _ => false,
        }
    }

    /// `x: RegExp` or `x?: RegExp`.
    fn has_regex_type(&self, declared: NodeId) -> bool {
        let tree = &self.module.tree;
        tree.child(declared, "type").is_some_and(|t| {
            self.text(t).trim_start_matches(':').trim() == "RegExp"
                && self.module.key_of("RegExp", t).is_none()
                && !self.declares_a_type("RegExp")
        })
    }

    /// Whether the file declares an interface or a type of this name.
    fn declares_a_type(&self, name: &str) -> bool {
        let tree = &self.module.tree;
        tree.subtree(tree.root()).any(|n| {
            matches!(
                tree.kind(n),
                "interface_declaration" | "type_alias_declaration" | "type_parameter"
            ) && tree.child(n, "name").is_some_and(|c| self.text(c) == name)
        })
    }

    fn holds_a_cast(&self, value: NodeId) -> bool {
        let tree = &self.module.tree;
        tree.subtree(value).any(|n| CASTS.contains(&tree.kind(n)))
    }

    fn parameter(&self, function: NodeId, index: usize) -> Option<NodeId> {
        let tree = &self.module.tree;
        let list = tree.child(function, "parameters")?;
        let is_this = |p: &NodeId| {
            tree.child(*p, "pattern")
                .is_some_and(|p| tree.is(p, "this"))
        };
        let found = tree.children(list).filter(|p| !is_this(p)).nth(index);
        found
    }

    /// `for (x of list)` gives a name that stands outside the loop one value after the other.
    fn is_set_by_a_loop(&self, name: &str) -> bool {
        let tree = &self.module.tree;
        tree.subtree(tree.root()).any(|n| {
            tree.is(n, "for_in_statement")
                && tree.child(n, "kind").is_none()
                && tree
                    .child(n, "left")
                    .is_some_and(|left| tree.subtree(left).any(|part| self.text(part) == name))
        })
    }

    fn is_set_without_a_declaration(&self, name: &str) -> bool {
        self.is_set_by_a_loop(name)
            || !self
                .module
                .undeclared_where(name, |at| self.is_assigned(at))
                .is_empty()
    }

    /// `for (const x of [/a/, /b/])`.
    fn is_regex_of_a_loop(&self, name: NodeId, steps: usize) -> bool {
        let tree = &self.module.tree;
        let Some((scope, text)) = self.module.key_of(self.text(name), name) else {
            return false;
        };
        tree.is(scope, "for_in_statement")
            && tree
                .child(scope, "kind")
                .is_some_and(|k| self.text(k) == "const")
            && tree
                .child(scope, "operator")
                .is_some_and(|o| self.text(o) == "of")
            && tree
                .child(scope, "left")
                .is_some_and(|l| tree.is(l, "identifier") && self.text(l) == text)
            && tree
                .child(scope, "right")
                .is_some_and(|list| self.is_list_of_regexes(list, steps))
    }

    /// `[/a/, /b/].some((x) => ...)`.
    fn is_called_with_each_regex(&self, function: NodeId, steps: usize) -> bool {
        const EACH: &[&str] = &[
            "every", "filter", "find", "flatMap", "forEach", "map", "some",
        ];
        let tree = &self.module.tree;
        let arguments = tree.parent(function);
        let call = tree.parent(arguments);
        if !tree.is(arguments, "arguments")
            || self.module.arguments(call).first() != Some(&function)
        {
            return false;
        }
        let Some(called) = tree.child(call, "function") else {
            return false;
        };
        tree.is(called, "member_expression")
            && tree
                .child(called, "property")
                .is_some_and(|p| EACH.contains(&self.text(p)))
            && tree
                .child(called, "object")
                .is_some_and(|list| self.is_list_of_regexes(list, steps))
    }

    /// A list written in the file that holds regular expressions only and is only read.
    fn is_list_of_regexes(&self, list: NodeId, steps: usize) -> bool {
        const READS: &[&str] = &[
            "every", "filter", "find", "flatMap", "forEach", "includes", "length", "map", "some",
        ];
        let tree = &self.module.tree;
        if steps == 0 {
            return false;
        }
        let list = self.module.bare(list);
        if tree.is(list, "array") {
            let mut parts = tree.children(list).peekable();
            return parts.peek().is_some() && parts.all(|part| self.is_regex(part, steps - 1));
        }
        if !tree.is(list, "identifier") {
            return false;
        }
        let Some(Binding::Value(value)) = self.module.binding(self.text(list), list) else {
            return false;
        };
        let Some(key) = self.module.key_of(self.text(list), list) else {
            return false;
        };
        let only_read = self.module.places_of(key).iter().all(|place| {
            let up = tree.parent(*place);
            match tree.kind(up) {
                "variable_declarator" => tree.child(up, "name") == Some(*place),
                "for_in_statement" => tree.child(up, "right") == Some(*place),
                "member_expression" => tree
                    .child(up, "property")
                    .is_some_and(|p| READS.contains(&self.text(p))),
                "export_specifier" => true,
                _ => false,
            }
        });
        only_read && self.is_list_of_regexes(*value, steps - 1)
    }

    /// `this.x` of a class that declares `x`, `Class.x`, or `NAMES.x` of an object in this file.
    fn is_regex_member(&self, member: NodeId, steps: usize) -> bool {
        let tree = &self.module.tree;
        let (Some(object), Some(key)) =
            (tree.child(member, "object"), tree.child(member, "property"))
        else {
            return false;
        };
        let key = self.text(key);
        // Whoever holds the object: every value that the file writes under this key counts.
        let is_written_otherwise = self
            .module
            .members_called(key)
            .iter()
            .any(|m| self.is_assigned(*m) && !self.is_given_a_regex(*m, steps));
        if is_written_otherwise || self.is_copied_from_another(key, steps) {
            return false;
        }
        if tree.is(object, "this") {
            return self
                .class_around(object)
                .is_some_and(|class| self.is_regex_field(class, key, steps));
        }
        if !tree.is(object, "identifier") || self.module.is_changed(object, Some(key)) {
            return false;
        }
        match self.module.binding(self.text(object), object) {
            Some(Binding::Declared(class)) if is_class(tree.kind(*class)) => {
                self.is_regex_field(*class, key, steps)
            }
            Some(Binding::Value(value)) => {
                let value = self.module.bare(*value);
                if !tree.is(value, "object") || self.is_set_by_a_loop(self.text(object)) {
                    return false;
                }
                let mut given = Vec::new();
                for part in tree.children(value) {
                    let name = tree.child(part, "key");
                    match (tree.kind(part), name) {
                        ("pair", Some(name)) if tree.is(name, "property_identifier") => {
                            let value = tree.child(part, "value");
                            given.extend(value.filter(|_| self.text(name) == key));
                        }
                        // `...more`, `[name]: x` and a text as a key may set this one too.
                        ("pair", _) | ("spread_element", _) => return false,
                        _ if self.text(part) == key => return false,
                        // `get a() { ... }` behind `a: /x/` takes its place, and so may one whose
                        // name is a text or is worked out (`get 'a'()`, `get ['a']()`).
                        _ if tree.child(part, "name").is_some_and(|n| {
                            self.text(n) == key || !tree.is(n, "property_identifier")
                        }) =>
                        {
                            return false
                        }
                        _ => {}
                    }
                }
                !given.is_empty() && given.iter().all(|v| self.is_regex(*v, steps))
            }
            _ => false,
        }
    }

    /// Whether `Object.assign(x, { key: y })` may give the key something else, or a constructor
    /// declares it as its own (`constructor(public key: any)`).
    fn is_copied_from_another(&self, key: &str, steps: usize) -> bool {
        let tree = &self.module.tree;
        let copies = self.module.calls.iter().any(|call| {
            tree.child(*call, "function")
                .is_some_and(|f| self.text(f) == "Object.assign")
        });
        let is_other = |value: &NodeId| !self.is_regex(*value, steps);
        (copies && self.module.given_as(key).iter().any(is_other))
            || tree.subtree(tree.root()).any(|n| {
                tree.is(n, "accessibility_modifier")
                    && tree.is(tree.parent(n), "required_parameter")
                    && tree
                        .child(tree.parent(n), "pattern")
                        .is_some_and(|name| self.text(name) == key)
            })
    }

    /// Whether the assignment around the member `node` gives it a regular expression.
    fn is_given_a_regex(&self, node: NodeId, steps: usize) -> bool {
        let tree = &self.module.tree;
        let up = tree.parent(node);
        tree.is(up, "assignment_expression")
            && tree
                .child(up, "right")
                .is_some_and(|value| self.is_regex(value, steps))
    }

    /// The class whose instance (or which itself) `this` is.
    fn class_around(&self, this: NodeId) -> Option<NodeId> {
        let tree = &self.module.tree;
        let mut at = this;
        loop {
            let up = tree.parent(at);
            if up == at {
                return None;
            }
            at = up;
            match tree.kind(at) {
                kind if is_class(kind) => return Some(at),
                "arrow_function" => {}
                "method_definition" if tree.is(tree.parent(at), "class_body") => {}
                // Any other function has a `this` of its own, a method of an object as well.
                kind if is_function(kind) => return None,
                _ => {}
            }
        }
    }

    /// Whether `class` declares the field `key` with a regular expression, and every class of the
    /// file that has such a field (one may extend another) does the same.
    fn is_regex_field(&self, class: NodeId, key: &str, steps: usize) -> bool {
        let tree = &self.module.tree;
        // `Object.assign(this, options)` and `this[name] = x` may set any field.
        let sets_any_field = self.module.owns_in(class).any(|this| {
            let up = tree.parent(this);
            (tree.is(up, "subscript_expression") && self.is_assigned(up))
                || tree.is(up, "arguments")
        });
        if sets_any_field {
            return false;
        }
        let mut in_this_class = false;
        let all = tree
            .subtree(tree.root())
            .filter(|n| tree.is(tree.parent(*n), "class_body"))
            .filter(|n| {
                tree.child(*n, "name")
                    .or_else(|| tree.child(*n, "property"))
                    .is_some_and(|name| self.text(name) == key)
            })
            .all(|field| {
                in_this_class |= tree.parent(tree.parent(field)) == class;
                match tree.child(field, "value") {
                    Some(value) => self.is_regex(value, steps),
                    None => self.has_regex_type(field),
                }
            });
        all && in_this_class
    }

    /// Whether `node` can only be the client of a SQLite database, whose `exec` runs SQL text.
    fn is_sqlite(&self, node: NodeId, steps: usize) -> bool {
        let tree = &self.module.tree;
        if steps == 0 {
            return false;
        }
        let node = self.module.bare(node);
        match tree.kind(node) {
            "identifier" => {
                let text = self.text(node);
                !self.module.is_changed(node, Some(self.method))
                    && !self.is_set_by_a_loop(text)
                    && matches!(
                        self.module.binding(text, node),
                        Some(Binding::Value(value)) if self.is_sqlite(*value, steps - 1)
                    )
            }
            "new_expression" => tree
                .child(node, "constructor")
                .is_some_and(|class| self.is_sqlite_export(class, SQLITE_CLASSES)),
            "call_expression" => tree
                .child(node, "function")
                .is_some_and(|opens| self.is_sqlite_export(opens, SQLITE_OPENERS)),
            _ => false,
        }
    }

    /// Whether `name` is one of the exports `known`, imported straight from its package.
    fn is_sqlite_export(&self, name: NodeId, known: &[(&str, &str)]) -> bool {
        let tree = &self.module.tree;
        let imported = |name: NodeId, export: &str| {
            let Some(Binding::Import { specifier, origin }) =
                self.module.binding(self.text(name), name)
            else {
                return false;
            };
            let export = match origin {
                Origin::Named(named) => named,
                Origin::Default => "default",
                Origin::Require | Origin::Namespace => export,
            };
            known.contains(&(*specifier, export))
        };
        if tree.is(name, "identifier") {
            // `require("better-sqlite3")` is the class itself.
            return imported(name, "default");
        }
        // `new sqlite3.Database(...)`
        let (Some(object), Some(key)) = (tree.child(name, "object"), tree.child(name, "property"))
        else {
            return false;
        };
        let whole_module = matches!(
            self.module.binding(self.text(object), object),
            Some(Binding::Import {
                origin: Origin::Default | Origin::Require | Origin::Namespace,
                specifier,
            }) if known.contains(&(*specifier, self.text(key)))
        );
        tree.is(object, "identifier")
            && whole_module
            && !self.module.is_changed(object, Some(self.text(key)))
    }
}

/// The package and the export whose `new` gives a client with an `exec` for SQL text.
const SQLITE_CLASSES: &[(&str, &str)] = &[
    ("better-sqlite3", "default"),
    ("bun:sqlite", "Database"),
    ("bun:sqlite", "default"),
    ("node:sqlite", "DatabaseSync"),
    ("sqlite3", "Database"),
    ("@electric-sql/pglite", "PGlite"),
];

/// The same for a function that opens the database.
const SQLITE_OPENERS: &[(&str, &str)] = &[
    ("better-sqlite3", "default"),
    ("expo-sqlite", "openDatabaseSync"),
    ("sqlite", "open"),
];

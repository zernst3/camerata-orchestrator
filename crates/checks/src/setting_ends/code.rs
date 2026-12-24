//! The settings that JavaScript and TypeScript read: `process.env`, `import.meta.env`, `Bun.env`
//! and `Deno.env`, also under another name, taken apart, through a helper that gets the name, and
//! through a schema.

use std::collections::HashMap;

use super::form::{Ends, Hides, Need, NotRead, Read, SettingName, Side, Why};
use super::names::is_given;
use super::need::{function_stops, named, need};
use super::schema::{self, Field};
use crate::client_server::server::packages::Packages;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::Place;
use crate::model_calls::skipped;

/// Names followed from a setting to the code that uses it.
const MAX_NAMES: usize = 3;

pub(super) fn read(files: &[(String, String)], packages: &Packages, ends: &mut Ends) {
    let (program, unread) = Program::read(files, |path| !skipped(path));
    for path in unread.keys() {
        ends.not_read.push(NotRead {
            place: Place::top(path),
            why: Why::FileNotRead,
            hides: Hides::Read,
        });
    }
    let mut reader = Reader {
        program: &program,
        packages,
        helpers: HashMap::new(),
        ends,
    };
    for (file, _) in program.files() {
        reader.file(file);
    }
    reader.calls_of_helpers();
}

/// Whether the file at `path` belongs to a tool and not to the app.
pub(super) fn is_tool_settings(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    stem.ends_with(".config") || stem.ends_with("rc")
}

fn side(path: &str) -> Side {
    let is_folder_of_scripts = |f: &str| {
        matches!(
            f,
            "scripts" | "script" | "tools" | "bin" | "seeds" | "seed" | "examples" | "docs"
        )
    };
    let mut folders: Vec<&str> = path.split('/').collect();
    let file = folders.pop().unwrap_or_default();
    let is_script = is_tool_settings(path)
        || file.starts_with("seed.")
        || folders.into_iter().any(is_folder_of_scripts);
    if is_script {
        Side::Script
    } else {
        Side::App
    }
}

/// What holds all settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Env {
    Process,
    /// `import.meta.env`.
    Vite,
}

fn env_of(value: &Value<'_>) -> Option<Env> {
    match value {
        Value::Global(path) => match path.as_slice() {
            ["process" | "Bun", "env"] | ["globalThis" | "global" | "window", "process", "env"] => {
                Some(Env::Process)
            }
            ["import", "meta", "env"] => Some(Env::Vite),
            _ => None,
        },
        Value::Outside(o)
            if matches!(o.specifier, "process" | "node:process") && o.members() == ["env"] =>
        {
            Some(Env::Process)
        }
        _ => None,
    }
}

/// A function that gets the name of a setting.
struct Helper {
    /// The position of the name.
    index: usize,
    stops: bool,
}

struct Reader<'p, 's> {
    program: &'p Program<'s>,
    packages: &'p Packages,
    helpers: HashMap<At, Helper>,
    ends: &'p mut Ends,
}

impl<'s> Reader<'_, 's> {
    fn env(&self, at: At) -> Option<Env> {
        env_of(&self.program.value(at))
    }

    fn found(&mut self, name: &str, need: Need, at: At, env: Env) {
        // A name in another form is not compared: an example file writes capitals.
        let Some(name) = SettingName::read(name) else {
            return;
        };
        let path = self.program.path(at.file);
        self.ends.reads.push(Read {
            need,
            side: side(path),
            given: is_given(name.as_str(), path, env == Env::Vite),
            unit: self.packages.folder_of(path).to_string(),
            place: Place::of(self.program, at),
            name,
        });
    }

    fn hidden(&mut self, at: At, why: Why) {
        self.ends.not_read.push(NotRead {
            place: Place::of(self.program, at),
            why,
            hides: Hides::Read,
        });
    }

    fn file(&mut self, file: FileId) {
        let Some(module) = self.program.module(file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At { file, node };
        for node in tree.subtree(tree.root()) {
            match tree.kind(node) {
                "member_expression" => {
                    let (Some(object), Some(key)) =
                        (tree.child(node, "object"), tree.child(node, "property"))
                    else {
                        continue;
                    };
                    let key = tree.text(key);
                    if key == "env" {
                        // The whole of it; the members have a node of their own around this one.
                        if self.env(here(node)).is_some() {
                            self.whole(here(node));
                        }
                    } else if SettingName::read(key).is_some() {
                        if let Some(env) = self.env(here(object)) {
                            let need = need(self.program, file, node, MAX_NAMES);
                            self.found(key, need, here(node), env);
                        }
                    }
                }
                "subscript_expression" => {
                    let object = tree.child(node, "object");
                    let index = tree.child(node, "index");
                    if let (Some(object), Some(index)) = (object, index) {
                        if let Some(env) = self.env(here(object)) {
                            self.looked_up(here(node), here(index), env);
                        }
                    }
                }
                "call_expression" => self.call(here(node)),
                "variable_declarator" => {
                    let pattern = tree
                        .child(node, "name")
                        .filter(|n| tree.is(*n, "object_pattern"));
                    let value = tree.child(node, "value");
                    if let (Some(pattern), Some(value)) = (pattern, value) {
                        if let Some(env) = self.env(here(value)) {
                            self.taken_apart(here(pattern), env);
                        }
                    }
                }
                "binary_expression" => {
                    let is_in = tree
                        .child(node, "operator")
                        .is_some_and(|o| tree.text(o) == "in");
                    let sides = (tree.child(node, "left"), tree.child(node, "right"));
                    if let (true, (Some(left), Some(right))) = (is_in, sides) {
                        if let Some(env) = self.env(here(right)) {
                            if tree.is(left, "string") {
                                let name = plain_key(tree.text(left));
                                self.found(name, Need::Optional, here(node), env);
                            }
                        }
                    }
                }
                // Another name for all settings, where it is used whole.
                "identifier" | "shorthand_property_identifier"
                    if tree.text(node).to_ascii_lowercase().contains("env") =>
                {
                    let is_use = module
                        .binding(tree.text(node), node)
                        .is_some_and(|_| !self.is_declaration(here(node)));
                    if is_use && self.env(here(node)).is_some() {
                        self.whole(here(node));
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether the name at `at` is declared there and not used.
    fn is_declaration(&self, at: At) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        let tree = &module.tree;
        let up = tree.parent(at.node);
        matches!(
            tree.kind(up),
            "import_specifier" | "import_clause" | "namespace_import" | "export_specifier"
        ) || (tree.is(up, "variable_declarator") && tree.child(up, "name") == Some(at.node))
    }

    /// All settings at once, somewhere they are not read one by one.
    fn whole(&mut self, at: At) {
        let Some(module) = self.program.module(at.file) else {
            return;
        };
        let tree = &module.tree;
        let mut node = at.node;
        let mut up = tree.parent(node);
        while up != node {
            match tree.kind(up) {
                "as_expression"
                | "parenthesized_expression"
                | "satisfies_expression"
                | "non_null_expression"
                | "spread_element"
                | "object"
                | "pair" => {
                    node = up;
                    up = tree.parent(node);
                }
                _ => break,
            }
        }
        let is_whole = node == at.node || !tree.is(node, "object");
        let is = |field| tree.child(up, field) == Some(node);
        let is_read_elsewhere = match tree.kind(up) {
            // Its members, `x in env` and another name for it are looked at where they stand.
            "member_expression" | "subscript_expression" => is("object"),
            "variable_declarator" => is_whole && is("value"),
            "binary_expression" => tree
                .child(up, "operator")
                .is_some_and(|o| tree.text(o) == "in"),
            "arguments" => {
                let call = At {
                    file: at.file,
                    node: tree.parent(up),
                };
                schema::is_create_env(self.program, call)
                    || match schema::of_parse(self.program, call) {
                        Some(fields) => {
                            self.fields(fields);
                            true
                        }
                        None => false,
                    }
            }
            _ => false,
        };
        if !is_read_elsewhere {
            self.hidden(at, Why::HandedOnWhole);
        }
    }

    fn fields(&mut self, fields: Vec<Field<'s>>) {
        for field in fields {
            self.found(field.name, field.need, field.at, Env::Process);
        }
    }

    fn call(&mut self, call: At) {
        if schema::is_create_env(self.program, call) {
            match schema::of_create_env(self.program, call) {
                Some(fields) => self.fields(fields),
                None => self.hidden(call, Why::NameNotShown),
            }
            return;
        }
        let Some(module) = self.program.module(call.file) else {
            return;
        };
        let here = |node| At {
            file: call.file,
            node,
        };
        let Some(callee) = module.tree.child(call.node, "function") else {
            return;
        };
        // Cheaper than following every name of the program.
        if !module.tree.text(callee).contains("env") {
            return;
        }
        if let Value::Global(path) = self.program.value(here(callee)) {
            match path.as_slice() {
                ["Deno", "env", "get"] => {
                    if let Some(name) = module.arguments(call.node).first() {
                        self.looked_up(call, here(*name), Env::Process);
                    }
                }
                ["Deno", "env", "toObject"] => self.hidden(call, Why::HandedOnWhole),
                _ => {}
            }
        }
    }

    /// `env[key]` at `at`.
    fn looked_up(&mut self, at: At, key: At, env: Env) {
        match self.program.value(key) {
            Value::Code(text) if self.program.kind(text) == "string" => {
                let need = need(self.program, at.file, at.node, MAX_NAMES);
                self.found(plain_key(self.program.text(text)), need, at, env);
            }
            // The name comes in from the calls.
            Value::Param(file, param) if param.path.is_empty() => {
                let function = At {
                    file,
                    node: param.function,
                };
                let stops = self
                    .program
                    .module(file)
                    .is_some_and(|m| function_stops(m, param.function));
                self.helpers.insert(
                    function,
                    Helper {
                        index: param.index,
                        stops,
                    },
                );
            }
            _ => self.hidden(at, Why::NameNotShown),
        }
    }

    /// `const { A, B = "x", C: c, ...rest } = process.env`.
    fn taken_apart(&mut self, pattern: At, env: Env) {
        let Some(module) = self.program.module(pattern.file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At {
            file: pattern.file,
            node,
        };
        let of_name = |node: NodeId| {
            if tree.is(node, "identifier") || tree.is(node, "shorthand_property_identifier_pattern")
            {
                named(self.program, pattern.file, node, MAX_NAMES)
            } else {
                // Taken apart further, or with a default.
                Need::Optional
            }
        };
        let mut found = Vec::new();
        for member in tree.children(pattern.node) {
            match tree.kind(member) {
                "shorthand_property_identifier_pattern" => {
                    found.push((Some(tree.text(member)), of_name(member), member));
                }
                "object_assignment_pattern" => {
                    let name = tree.child(member, "left").map(|n| tree.text(n));
                    found.push((name, Need::Optional, member));
                }
                "pair_pattern" => {
                    let key = tree
                        .child(member, "key")
                        .filter(|k| !tree.is(*k, "computed_property_name"));
                    let need = tree.child(member, "value").map_or(Need::NotShown, of_name);
                    found.push((key.map(|k| plain_key(tree.text(k))), need, member));
                }
                _ => found.push((None, Need::NotShown, member)),
            }
        }
        for (name, need, at) in found {
            match name {
                Some(name) => self.found(name, need, here(at), env),
                None => self.hidden(here(at), Why::NameNotShown),
            }
        }
    }

    /// The names that the calls of a helper hand over.
    fn calls_of_helpers(&mut self) {
        if self.helpers.is_empty() {
            return;
        }
        let program = self.program;
        for (file, module) in program.files() {
            for node in &module.calls {
                let call = At { file, node: *node };
                let Some(helper) = program.callee(call).and_then(|f| self.helpers.get(&f)) else {
                    continue;
                };
                let arguments = module.arguments(*node);
                let name = arguments
                    .get(helper.index)
                    .map(|a| program.value(At { file, node: *a }));
                // What stands behind the name is a default or options.
                let need = match (arguments.len() > helper.index + 1, helper.stops) {
                    (true, _) => Need::Optional,
                    (false, true) => Need::Needed,
                    (false, false) => Need::NotShown,
                };
                match name {
                    Some(Value::Code(text)) if program.kind(text) == "string" => {
                        self.found(plain_key(program.text(text)), need, call, Env::Process);
                    }
                    _ => self.hidden(call, Why::NameNotShown),
                }
            }
        }
    }
}

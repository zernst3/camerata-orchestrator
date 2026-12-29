//! The settings that JavaScript and TypeScript read: `process.env`, `import.meta.env`, `Bun.env`
//! and `Deno.env`, also under another name, taken apart, through a helper that gets the name, and
//! through a schema.

use std::collections::HashMap;

use super::form::{Ends, Kind, Need, NotRead, Read, Set, SettingName, Why};
use super::loading::Loads;
use super::mentions::loads_env_file;
use super::schema::{self, Field};
use super::stops;
use super::tools::Tools;
use super::without::is_value;
use super::writes::{self, Write};
use crate::client_server::server::packages::Packages;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::Place;
use crate::model_calls::skipped;

pub(super) fn read(
    files: &[(String, String)],
    packages: &Packages,
    tools: &Tools,
    ends: &mut Ends,
    loads: &mut Loads,
) {
    let (program, unread) = Program::read(files, |path| !skipped(path));
    who_loads_whom(&program, loads);
    for path in unread.keys() {
        ends.not_read.push(NotRead {
            place: Place::top(path),
            why: Why::FileNotRead,
        });
    }
    let mut reader = Reader {
        program: &program,
        packages,
        tools,
        helpers: HashMap::new(),
        ends,
    };
    for (file, _) in program.files() {
        reader.file(file);
    }
    reader.calls_of_helpers();
}

/// The files that each file imports. `require` and `import()` may do so only in a branch.
fn who_loads_whom(program: &Program<'_>, loads: &mut Loads) {
    for (id, module) in program.files() {
        for (specifier, node) in module.imports() {
            if let Some(to) = program.import(id, specifier) {
                let in_any_case = stops::is_loaded_at_start(module, node);
                loads.add(program.path(id), program.path(to), in_any_case);
            }
        }
    }
}

/// Whether `value` is what holds all settings.
pub(super) fn env_of(value: &Value<'_>) -> bool {
    match value {
        Value::Global(path) => matches!(
            path.as_slice(),
            ["process" | "Bun", "env"]
                | ["globalThis" | "global" | "window", "process", "env"]
                | ["import", "meta", "env"]
        ),
        Value::Outside(o) => {
            matches!(o.specifier, "process" | "node:process") && o.members() == ["env"]
        }
        _ => false,
    }
}

struct Reader<'p, 's> {
    program: &'p Program<'s>,
    packages: &'p Packages,
    tools: &'p Tools,
    /// Functions that get the name of a setting, with the position of the name.
    helpers: HashMap<At, usize>,
    ends: &'p mut Ends,
}

impl<'s> Reader<'_, 's> {
    fn is_env(&self, at: At) -> bool {
        env_of(&self.program.value(at))
    }

    /// `c.env` of Hono, and what a worker gets as `env`: settings that come in as a parameter or
    /// with the object itself.
    fn is_other_env(&self, at: At) -> bool {
        let text = self.program.text(at);
        (text == "env" || text.ends_with(".env"))
            && (text.starts_with("this.")
                || matches!(self.program.value(at), Value::Param(..))
                || matches!(self.program.value(at),
                    Value::Outside(o) if o.specifier == "cloudflare:workers"))
    }

    /// Whether the settings at `at` are those of a build.
    fn is_build(&self, at: At) -> bool {
        matches!(self.program.value(at), Value::Global(path)
            if path.as_slice() == ["import", "meta", "env"])
    }

    /// What the code around `at` does without what it reads.
    fn need(&self, at: At) -> Need {
        let module = self.program.module(at.file);
        module.map_or(Need::Needed, |m| stops::need(m, at.node))
    }

    fn found(&mut self, name: &str, at: At, need: Need, in_build: bool) {
        // A name in another form is not compared: an example file writes capitals.
        let Some(name) = SettingName::read(name) else {
            return;
        };
        let (path, unit) = (self.program.path(at.file), self.unit(at));
        let module = self.program.module(at.file);
        let is_shared = module.is_none_or(|m| !m.exports.is_empty() || !m.star_exports.is_empty());
        let is_given = (self.tools).set(name.as_str(), in_build, (path, &unit), is_shared);
        self.ends.reads.push(Read {
            need: match is_given {
                true => Need::Given,
                false => need,
            },
            unit,
            place: Place::of(self.program, at),
            name,
        });
    }

    fn unit(&self, at: At) -> String {
        let path = self.program.path(at.file);
        self.packages.folder_of(path).to_string()
    }

    fn written(&mut self, writes: Vec<Write<'s>>) {
        for write in writes {
            match write {
                Write::Name(name, at) => {
                    if let Some(name) = SettingName::read(name) {
                        self.ends.sets.push(Set {
                            name,
                            kind: Kind::Code,
                            unit: self.unit(at),
                            place: Place::of(self.program, at),
                        });
                    }
                }
                Write::Any(at) => {
                    // Those of a `.env` file that the code reads itself are no more than what the
                    // example file shows.
                    let module = self.program.module(at.file);
                    let scope = module.map(|m| {
                        let function = m.function_of(at.node).unwrap_or(m.tree.root());
                        m.tree.text(function)
                    });
                    if !scope.is_some_and(loads_env_file) {
                        self.hidden(at, Why::WritesNotShown);
                    }
                }
            }
        }
    }

    fn hidden(&mut self, at: At, why: Why) {
        self.ends.not_read.push(NotRead {
            place: Place::of(self.program, at),
            why,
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
                        if self.is_env(here(node)) {
                            self.whole(here(node));
                        }
                    } else if SettingName::read(key).is_some() {
                        if self.is_env(here(object)) {
                            if writes::is_target(self.program, here(node)) {
                                self.written(vec![Write::Name(key, here(node))]);
                            } else if !schema::is_listed(self.program, here(node), key) {
                                let need = self.need(here(node));
                                self.found(key, here(node), need, self.is_build(here(object)));
                            }
                        } else if self.is_other_env(here(object)) {
                            self.hidden(here(node), Why::FormNotRead);
                        }
                    }
                }
                "subscript_expression" => {
                    let object = tree.child(node, "object");
                    let index = tree.child(node, "index");
                    if let (Some(object), Some(index)) = (object, index) {
                        if self.is_env(here(object)) {
                            self.looked_up(here(node), here(index), self.is_build(here(object)));
                        } else if self.is_other_env(here(object)) {
                            self.hidden(here(node), Why::FormNotRead);
                        }
                    }
                }
                "call_expression" => self.call(here(node)),
                "pair" => self.written(writes::of_member(self.program, here(node))),
                "variable_declarator" => {
                    let pattern = tree
                        .child(node, "name")
                        .filter(|n| tree.is(*n, "object_pattern"));
                    let value = tree.child(node, "value");
                    if let (Some(pattern), Some(value)) = (pattern, value) {
                        if self.is_env(here(value)) {
                            self.taken_apart(here(pattern), self.is_build(here(value)));
                        } else if self.is_other_env(here(value)) {
                            self.hidden(here(node), Why::FormNotRead);
                        }
                    }
                }
                "binary_expression" => {
                    let is_in = tree
                        .child(node, "operator")
                        .is_some_and(|o| tree.text(o) == "in");
                    let sides = (tree.child(node, "left"), tree.child(node, "right"));
                    if let (true, (Some(left), Some(right))) = (is_in, sides) {
                        if self.is_env(here(right)) && tree.is(left, "string") {
                            self.found(
                                plain_key(tree.text(left)),
                                here(node),
                                Need::CanDoWithout,
                                false,
                            );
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
                    if is_use && self.is_env(here(node)) {
                        self.whole(here(node));
                    } else if tree.is(node, "shorthand_property_identifier") {
                        self.written(writes::of_member(self.program, here(node)));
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
        if is_whole && writes::is_target(self.program, At { node, ..at }) {
            self.written(writes::assigned(self.program, At { node, ..at }));
            return;
        }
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
                if let Some(merged) = writes::merged(self.program, call, node) {
                    self.written(merged);
                    return;
                }
                schema::is_create_env(self.program, call)
                    || match schema::of_parse(self.program, call) {
                        Some(fields) => {
                            self.fields(fields, call);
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

    /// The fields of a schema that `call` holds against all settings.
    fn fields(&mut self, fields: Vec<Field<'s>>, call: At) {
        let module = self.program.module(call.file);
        let missing = match module.is_some_and(|m| stops::runs_at_start(m, call.node)) {
            true => Need::ToStart,
            false => Need::Must,
        };
        for field in fields {
            let need = match field.can_be_missing {
                true => Need::CanDoWithout,
                false => missing,
            };
            self.found(field.name, field.at, need, false);
        }
    }

    fn call(&mut self, call: At) {
        if schema::is_create_env(self.program, call) {
            match schema::of_create_env(self.program, call) {
                Some(fields) => self.fields(fields, call),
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
                        self.looked_up(call, here(*name), false);
                    }
                }
                ["Deno", "env", "set"] => {
                    let name = module.arguments(call.node).first().map(|n| here(*n));
                    self.written(vec![match name.map(|n| self.program.value(n)) {
                        Some(Value::Code(text)) if self.program.kind(text) == "string" => {
                            Write::Name(plain_key(self.program.text(text)), call)
                        }
                        _ => Write::Any(call),
                    }]);
                }
                ["Deno", "env", "toObject"] => self.hidden(call, Why::HandedOnWhole),
                _ => {}
            }
        }
    }

    /// `env[key]` at `at`.
    fn looked_up(&mut self, at: At, key: At, in_build: bool) {
        let is_written = writes::is_target(self.program, at);
        match self.program.value(key) {
            Value::Code(text) if self.program.kind(text) == "string" => {
                let name = plain_key(self.program.text(text));
                if is_written {
                    self.written(vec![Write::Name(name, at)]);
                } else {
                    self.found(name, at, self.need(at), in_build);
                }
            }
            _ if is_written => self.written(vec![Write::Any(at)]),
            // The name comes in from the calls.
            Value::Param(file, param) if param.path.is_empty() => {
                let function = At {
                    file,
                    node: param.function,
                };
                self.helpers.insert(function, param.index);
            }
            _ => self.hidden(at, Why::NameNotShown),
        }
    }

    /// `const { A, B = "x", C: c, ...rest } = process.env`.
    fn taken_apart(&mut self, pattern: At, in_build: bool) {
        let Some(module) = self.program.module(pattern.file) else {
            return;
        };
        let tree = &module.tree;
        let here = |node| At {
            file: pattern.file,
            node,
        };
        for member in tree.children(pattern.node) {
            let name = match tree.kind(member) {
                "shorthand_property_identifier_pattern" => Some(tree.text(member)),
                "object_assignment_pattern" => tree.child(member, "left").map(|n| tree.text(n)),
                "pair_pattern" => tree
                    .child(member, "key")
                    .filter(|k| !tree.is(*k, "computed_property_name"))
                    .map(|k| plain_key(tree.text(k))),
                "comment" => continue,
                _ => None,
            };
            let own = match tree.kind(member) {
                "pair_pattern" => tree
                    .child(member, "value")
                    .and_then(|v| tree.child(v, "right")),
                _ => tree.child(member, "right"),
            };
            let is_spare = own.is_some_and(|value| is_value(module, value));
            match name {
                Some(name) => {
                    let need = match is_spare {
                        true => Need::CanDoWithout,
                        false => Need::Needed,
                    };
                    self.found(name, here(member), need, in_build);
                }
                None => self.hidden(here(member), Why::NameNotShown),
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
                let Some(index) = program.callee(call).and_then(|f| self.helpers.get(&f)) else {
                    continue;
                };
                let arguments = module.arguments(*node);
                let name = arguments
                    .get(*index)
                    .map(|a| program.value(At { file, node: *a }));
                match name {
                    Some(Value::Code(text)) if program.kind(text) == "string" => {
                        self.found(plain_key(program.text(text)), call, self.need(call), false);
                    }
                    _ => self.hidden(call, Why::NameNotShown),
                }
            }
        }
    }
}

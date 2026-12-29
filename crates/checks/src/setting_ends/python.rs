//! The settings that Python reads and sets: `os.environ` and `os.getenv`, also under another name
//! or through a helper that gets the name, the packages that read settings ([`libraries`]) and
//! classes of settings ([`classes`]).

mod classes;
mod libraries;
mod need;

use std::collections::BTreeSet;

use self::need::{at_start, default_of, is_loaded_at_start, need_at, stops_in};
use super::form::{Ends, Kind, Need, NotRead, Read, Set, SettingName, Why};
use super::loading::Loads;
use super::mentions::loads_env_file;
use super::tools::of_system;
use crate::client_server::server::packages::Packages;
use crate::client_server::syntax::At;
use crate::client_server::Place;
use crate::extract::python_program::{Bound, PythonProgram, Star, Value};
use crate::model_calls::skipped;

/// Helpers that hand a name on to another helper.
const MAX_HELPERS: usize = 4;

pub(super) fn read(
    files: &[(String, String)],
    packages: &Packages,
    ends: &mut Ends,
    loads: &mut Loads,
) {
    let (program, unread) = PythonProgram::read(files, |path| !skipped(path));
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
        ends,
        seen: BTreeSet::new(),
    };
    for call in program.all("call") {
        crate::ends_stop::look();
        reader.call(call);
    }
    for item in program.all("subscript") {
        reader.subscript(item);
    }
    for test in program.all("comparison_operator") {
        reader.test(test);
    }
    for dict in program.all("dictionary") {
        reader.dict(dict);
    }
    classes::read(&mut reader);
}

/// The files that each file imports. A module loads the packages around it too.
fn who_loads_whom(program: &PythonProgram<'_>, loads: &mut Loads) {
    let paths: BTreeSet<&str> = program.files().map(|(id, _)| program.path(id)).collect();
    for (id, _) in program.files() {
        for (at, _, file) in program.imports(id) {
            let Some(file) = file else {
                continue;
            };
            let in_any_case = is_loaded_at_start(program, at);
            let to = program.path(file);
            loads.add(program.path(id), to, in_any_case);
            for (i, _) in to.match_indices('/') {
                let around = format!("{}/__init__.py", &to[..i]);
                if paths.contains(around.as_str()) {
                    loads.add(program.path(id), &around, in_any_case);
                }
            }
        }
    }
}

/// A name of a setting as the code writes it.
enum Key {
    Name(String),
    /// What the caller of a function gives.
    Param {
        function: At,
        index: usize,
    },
    NotShown,
}

struct Reader<'p, 's> {
    program: &'p PythonProgram<'s>,
    packages: &'p Packages,
    ends: &'p mut Ends,
    /// Reads that are noted already: two calls inside one helper lead to the same callers.
    seen: BTreeSet<(String, u32, String)>,
}

impl<'s> Reader<'_, 's> {
    fn outside(&self, at: At) -> Option<String> {
        match self.program.value(at) {
            Value::Outside(name) => Some(name),
            _ => None,
        }
    }

    /// The function a call calls, by its full name.
    fn called(&self, call: At) -> Option<String> {
        self.outside(self.program.child(call, "function")?)
    }

    /// Whether `at` holds all settings, or a copy of them.
    fn is_env(&self, at: At) -> bool {
        self.is_env_in(at, MAX_HELPERS)
    }

    fn is_env_in(&self, at: At, left: usize) -> bool {
        let Some(left) = left.checked_sub(1) else {
            return false;
        };
        match self.program.value(at) {
            Value::Outside(name) => name == "os.environ",
            Value::Code(code) if self.program.kind(code) == "call" => {
                match self.called(code).as_deref() {
                    Some("os.environ.copy") => true,
                    Some("builtins.dict") => {
                        let given = self.program.arguments(code);
                        let first = given.first().filter(|a| a.name.is_none());
                        first.is_some_and(|a| {
                            self.is_env_in(
                                At {
                                    node: a.value,
                                    ..code
                                },
                                left,
                            )
                        })
                    }
                    _ => false,
                }
            }
            Value::Code(code) if self.program.kind(code) == "dictionary" => {
                self.holds_all(code, left)
            }
            Value::Param { function, index } => {
                let given = |node| At { node, ..function };
                let parameters = self.program.parameters(function);
                let default = parameters.get(index).and_then(|p| p.default);
                default.is_some_and(|d| self.is_env_in(given(d), left))
                    || self
                        .given_to(function, index)
                        .any(|a| self.is_env_in(a, left))
            }
            _ => self.is_env_by_name(at),
        }
    }

    /// `env = os.environ if env is None else env`: one of the places that give the name its value
    /// takes all settings.
    fn is_env_by_name(&self, at: At) -> bool {
        if self.program.kind(at) != "identifier" {
            return false;
        }
        let Some(name) = self.program.name_at(at) else {
            return false;
        };
        let Some(tree) = self.program.tree(at.file) else {
            return false;
        };
        self.program.bound(at.file, name).iter().any(|bound| {
            let Bound::Value(value) = bound else {
                return false;
            };
            let parts: Vec<_> = match tree.kind(*value) {
                "conditional_expression" | "boolean_operator" => tree.children(*value).collect(),
                _ => vec![*value],
            };
            parts.into_iter().any(|node| {
                matches!(tree.kind(node), "attribute" | "identifier")
                    && self.outside(At { node, ..at }).as_deref() == Some("os.environ")
            })
        })
    }

    /// Whether a dict takes all settings in: `{**os.environ, ..}`.
    fn holds_all(&self, dict: At, left: usize) -> bool {
        let Some(tree) = self.program.tree(dict.file) else {
            return false;
        };
        let mut copied = tree
            .children(dict.node)
            .filter(|n| tree.is(*n, "dictionary_splat"))
            .filter_map(|n| tree.children(n).next());
        copied.any(|node| self.is_env_in(At { node, ..dict }, left))
    }

    /// What every caller of `function` gives its parameter `index`.
    fn given_to(&self, function: At, index: usize) -> impl Iterator<Item = At> + '_ {
        let callers = self.program.callers(function).iter();
        callers.filter_map(move |call| {
            let given = self.program.given(*call, function);
            given
                .into_iter()
                .find(|(i, _)| *i == index)
                .map(|(_, at)| at)
        })
    }

    fn key(&self, at: At) -> Key {
        if let Some(name) = self.program.text(at) {
            return Key::Name(name);
        }
        match self.program.value(at) {
            Value::Param { function, index } => Key::Param { function, index },
            _ => Key::NotShown,
        }
    }

    // ── what is found ──────────────────────────────────────────────────────────────────────

    fn found(&mut self, name: &str, at: At, need: Need) {
        // A name in another form is not compared: an example file writes capitals.
        let Some(name) = SettingName::read(name) else {
            return;
        };
        let place = self.program.place(at);
        let key = (place.file.clone(), place.line, name.as_str().to_string());
        if !self.seen.insert(key) {
            return;
        }
        self.ends.reads.push(Read {
            unit: self.packages.folder_of(&place.file).to_string(),
            need: match of_system(name.as_str()) {
                true => Need::Given,
                false => need,
            },
            name,
            place,
        });
    }

    /// The setting `name` may have the longer name in a file with settings.
    fn also(&mut self, name: &str, longer: &str) {
        if let (Some(name), Some(longer)) = (SettingName::read(name), SettingName::read(longer)) {
            self.ends.also.insert(longer, name);
        }
    }

    fn set(&mut self, name: &str, at: At) {
        let place = self.program.place(at);
        if let Some(name) = SettingName::read(name) {
            self.ends.sets.push(Set {
                name,
                kind: Kind::Code,
                unit: self.packages.folder_of(&place.file).to_string(),
                place,
            });
        }
    }

    fn hidden(&mut self, at: At, why: Why) {
        self.ends.not_read.push(NotRead {
            place: self.program.place(at),
            why,
        });
    }

    /// The setting that `key` names is read at `at`.
    fn read_as(&mut self, key: At, at: At, need: Need, left: usize) {
        match self.key(key) {
            Key::Name(name) => self.found(&name, at, need),
            Key::Param { function, index } => self.through(function, index, need, left),
            Key::NotShown => self.hidden(at, Why::NameNotShown),
        }
    }

    /// A function that gets the name in its parameter `index`: every caller reads a setting.
    fn through(&mut self, function: At, index: usize, need: Need, left: usize) {
        let Some(left) = left.checked_sub(1) else {
            return;
        };
        let stops = stops_in(self.program, function);
        let callers = self.program.callers(function).to_vec();
        for call in callers {
            let given = self.program.given(call, function);
            let Some((_, key)) = given.iter().find(|(i, _)| *i == index).copied() else {
                continue;
            };
            let first = self.program.first_given(call, function);
            let others = self.program.arguments(call).len() > 1;
            let default = default_of(self.program, call, 1);
            let need = match (need, default) {
                // What else it gets may be the value to go on with, or say that none is needed.
                _ if others && index == first && default.is_none() => Need::CanDoWithout,
                (_, Some(default)) => default,
                _ if stops && at_start(self.program, call) => Need::ToStart,
                _ if stops => Need::Must,
                (need, None) => need.max(need_at(self.program, call, None)),
            };
            self.read_as(key, call, need, left);
        }
    }

    // ── where settings are read and set ────────────────────────────────────────────────────

    fn call(&mut self, call: At) {
        if libraries::call(self, call) {
            return;
        }
        let Some(function) = self.program.child(call, "function") else {
            return;
        };
        let given = self.program.arguments(call);
        // `click.option(.., envvar="NAME")`, and the same of `typer`.
        for named in given.iter().filter(|a| a.name == Some("envvar")) {
            let at = At {
                node: named.value,
                ..call
            };
            if let Key::Name(name) = self.key(at) {
                self.found(&name, at, Need::CanDoWithout);
            }
        }
        let first = given
            .iter()
            .find(|a| a.star == Star::None && matches!(a.name, None | Some("key")))
            .map(|a| At {
                node: a.value,
                ..call
            });
        // `os.getenv(..)`, and `environ.get(..)` of whatever holds all settings.
        let name = self.outside(function);
        let act = match name.as_deref() {
            Some("os.getenv") => "get",
            Some("os.putenv") => "setdefault",
            Some("os.unsetenv") => return,
            _ if self.program.kind(function) == "attribute" => {
                let object = self.program.child(function, "object");
                let method = self.program.child(function, "attribute");
                let (Some(object), Some(method)) = (object, method) else {
                    return;
                };
                let method = self.program.source(method);
                if !matches!(method, "get" | "pop" | "setdefault" | "update") {
                    return;
                }
                if !self.is_env(object) {
                    return;
                }
                method
            }
            _ => {
                if name.as_deref() == Some("builtins.dict") && self.is_env(call) {
                    let named = given.iter().filter_map(|a| a.name);
                    named.for_each(|name| self.set(name, call));
                }
                return;
            }
        };
        match (act, first) {
            ("get", Some(key)) => {
                let need = default_of(self.program, call, 1);
                let need = need_at(self.program, call, need);
                self.read_as(key, call, need, MAX_HELPERS);
            }
            // Taken out for a program that is started, unless something is done with it.
            ("pop", Some(key)) => {
                let tree = self.program.tree(call.file);
                let is_used =
                    tree.is_some_and(|t| !t.is(t.parent(call.node), "expression_statement"));
                if is_used {
                    self.read_as(key, call, Need::CanDoWithout, MAX_HELPERS);
                }
            }
            ("setdefault", Some(key)) => match self.key(key) {
                Key::Name(name) => self.set(&name, call),
                _ => self.sets_more(call),
            },
            ("update", _) => {
                given
                    .iter()
                    .filter_map(|a| a.name)
                    .for_each(|name| self.set(name, call));
                let whole = given.iter().filter(|a| a.name.is_none());
                for node in whole.map(|a| a.value) {
                    match self.program.value(At { node, ..call }) {
                        Value::Code(code) if self.program.kind(code) == "dictionary" => {
                            self.keys_of(code);
                        }
                        _ => self.sets_more(call),
                    }
                }
            }
            _ => {}
        }
    }

    fn subscript(&mut self, item: At) {
        let Some(object) = self.program.child(item, "value") else {
            return;
        };
        let Some(key) = self.program.child(item, "subscript") else {
            return;
        };
        if !self.is_env(object) {
            return;
        }
        let Some(tree) = self.program.tree(item.file) else {
            return;
        };
        let up = tree.parent(item.node);
        match tree.kind(up) {
            "assignment" | "augmented_assignment" if tree.child(up, "left") == Some(item.node) => {
                match self.key(key) {
                    Key::Name(name) => self.set(&name, item),
                    _ => self.sets_more(item),
                }
            }
            "delete_statement" => {}
            _ => {
                let need = need_at(self.program, item, Some(Need::Must));
                self.read_as(key, item, need, MAX_HELPERS);
            }
        }
    }

    /// Settings without a name at `at`. Those of a `.env` file that the code reads itself are no
    /// more than what the example file shows.
    fn sets_more(&mut self, at: At) {
        let Some(tree) = self.program.tree(at.file) else {
            return;
        };
        if !loads_env_file(tree.text(tree.scope(at.node))) {
            self.hidden(at, Why::WritesNotShown);
        }
    }

    /// `"NAME" in os.environ`.
    fn test(&mut self, test: At) {
        let Some(tree) = self.program.tree(test.file) else {
            return;
        };
        let parts: Vec<_> = tree.children(test.node).collect();
        let (Some(left), Some(right)) = (parts.first().copied(), parts.last().copied()) else {
            return;
        };
        let here = |node| At { node, ..test };
        if tree.is(left, "string") && self.is_env(here(right)) {
            if let Key::Name(name) = self.key(here(left)) {
                self.found(&name, test, Need::CanDoWithout);
            }
        }
    }

    /// `{**os.environ, "NAME": ..}`: what a program that is started gets.
    fn dict(&mut self, dict: At) {
        if self.holds_all(dict, MAX_HELPERS) {
            self.keys_of(dict);
        }
    }

    fn keys_of(&mut self, dict: At) {
        let Some(tree) = self.program.tree(dict.file) else {
            return;
        };
        let pairs = tree.children(dict.node).filter(|n| tree.is(*n, "pair"));
        for key in pairs.filter_map(|pair| tree.child(pair, "key")) {
            match self.key(At { node: key, ..dict }) {
                Key::Name(name) => self.set(&name, At { node: key, ..dict }),
                _ => self.sets_more(dict),
            }
        }
    }
}

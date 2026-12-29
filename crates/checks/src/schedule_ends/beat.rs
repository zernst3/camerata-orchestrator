//! Schedules in Python: the lists of Celery's beat (`{"task": "app.tasks.send", "schedule": ..}`),
//! `add_periodic_task`, the lists of `django-crontab`, and the times of `crontab(..)` and
//! `CronTrigger(..)`.
//!
//! A task has the name of its module and its function unless its decorator gives it another.

use std::collections::{BTreeMap, BTreeSet};

use super::form::{Ends, Why};
use super::starts::{is_near, shown, End, Start, Thing, Time};
use super::times::{self, Field, Form, DAY, HOUR, MINUTE, MONTH, WEEKDAY};
use crate::client_server::server::packages::Packages;
use crate::client_server::syntax::{At, FileId};
use crate::client_server::Place;
use crate::extract::python_program::{Bound, PythonProgram, Star, Value};
use crate::model_calls::skipped;
use crate::setting_ends::installed;

/// Decorators that make a function a task, by their last word.
const MAKES_TASK: [&str; 3] = ["task", "shared_task", "periodic_task"];
/// The parts of `crontab(..)` and `CronTrigger(..)`, by their names.
static PARTS: [(&str, &Field); 7] = [
    ("minute", &MINUTE),
    ("hour", &HOUR),
    ("day_of_month", &DAY),
    ("day", &DAY),
    ("month_of_year", &MONTH),
    ("month", &MONTH),
    ("day_of_week", &WEEKDAY),
];
/// What stands in a file that has a schedule of one of these forms.
const SIGNS: [&str; 6] = [
    "\"schedule\"",
    "'schedule'",
    "crontab(",
    "CronTrigger(",
    "add_periodic_task",
    "CRONJOBS",
];

pub(super) fn read(files: &[(String, String)], ends: &mut Ends) {
    let has_one = |(path, text): &(String, String)| {
        path.ends_with(".py") && !skipped(path) && SIGNS.iter().any(|s| text.contains(s))
    };
    if !files.iter().any(has_one) {
        return;
    }
    let (program, unread) = PythonProgram::read(files, |path| !skipped(path));
    let mut reader = Reader {
        tasks: Tasks::read(&program, files, unread.keys().map(String::as_str)),
        program: &program,
        ends,
    };
    for dict in program.all("dictionary") {
        crate::ends_stop::look();
        reader.entry(dict);
    }
    for call in program.all("call") {
        reader.call(call);
    }
    for pair in program.all("tuple") {
        reader.crontab_line(pair);
    }
}

struct Reader<'p, 's> {
    program: &'p PythonProgram<'s>,
    tasks: Tasks<'p, 's>,
    ends: &'p mut Ends,
}

impl Reader<'_, '_> {
    /// `{"task": "app.tasks.send", "schedule": crontab(..)}`.
    fn entry(&mut self, dict: At) {
        let Some(tree) = self.program.tree(dict.file) else {
            return;
        };
        let value = |key: &str| {
            let mut pairs = tree.children(dict.node).filter(|n| tree.is(*n, "pair"));
            pairs.find_map(|pair| {
                let text = tree.text(tree.child(pair, "key")?);
                (text.trim_matches(['"', '\'']) == key).then(|| tree.child(pair, "value"))?
            })
        };
        let (Some(task), Some(_)) = (value("task"), value("schedule")) else {
            return;
        };
        let task = At { node: task, ..dict };
        let place = self.program.place(task);
        match self.program.text(task) {
            Some(name) => self.start(&name, place),
            // `"task": send.name` follows the function.
            None => {
                let is_name = self.program.source(task).ends_with(".name");
                let end = if is_name {
                    End::Found
                } else {
                    End::NotShown(Why::NameNotShown)
                };
                self.push("(not shown)".to_string(), end, place);
            }
        }
    }

    fn start(&mut self, name: &str, place: Place) {
        let (name, end) = match shown(name) {
            Some(name) => {
                let end = self.tasks.find(&name);
                (name, end)
            }
            None => ("(not shown)".to_string(), End::NotShown(Why::NameNotShown)),
        };
        self.push(name, end, place);
    }

    fn push(&mut self, name: String, end: End, place: Place) {
        self.ends.starts.push(Start {
            thing: Thing::Task,
            name,
            end,
            place,
        });
    }

    fn call(&mut self, call: At) {
        let Some(function) = self.program.child(call, "function") else {
            return;
        };
        let source = self.program.source(function);
        match source.rsplit('.').next().unwrap_or(source) {
            "crontab" | "CronTrigger" => self.time(call),
            "add_periodic_task" => self.periodic(call),
            _ => {}
        }
    }

    /// `crontab(minute=0, hour="*/3")`. A part that isn't written there takes every value.
    fn time(&mut self, call: At) {
        let mut parts: Vec<(&Field, String)> = Vec::new();
        for (i, given) in self.program.arguments(call).iter().enumerate() {
            let at = At {
                node: given.value,
                ..call
            };
            let source = self.program.source(at);
            let is_number = source.chars().all(|c| c.is_ascii_digit());
            let written = match is_number {
                true => Some(source.to_string()),
                false => self.program.text(at),
            };
            let order = [
                "minute",
                "hour",
                "day_of_week",
                "day_of_month",
                "month_of_year",
            ];
            let name = given.name.or(order.get(i).copied()).unwrap_or_default();
            let part = PARTS.iter().find(|(n, _)| *n == name);
            match (part, written) {
                (Some((_, field)), Some(written)) if given.star == Star::None => {
                    parts.push((field, written));
                }
                // Another part, such as the time zone, or a value that the code doesn't show.
                (None, _) if given.star == Star::None => {}
                _ => return,
            }
        }
        for field in [&DAY, &MONTH] {
            if !parts.iter().any(|(f, _)| std::ptr::eq(*f, field)) {
                parts.push((field, "*".to_string()));
            }
        }
        let all: Vec<(&Field, &str)> = parts.iter().map(|(f, t)| (*f, t.as_str())).collect();
        let Some(fault) = times::judge(&all) else {
            return;
        };
        let written: String = self.program.source(call).split_whitespace().collect();
        self.ends.times.push(Time {
            written: written.chars().take(120).collect(),
            fault,
            place: self.program.place(call),
        });
    }

    /// `app.add_periodic_task(crontab(), send.s())`.
    fn periodic(&mut self, call: At) {
        let given = self.program.arguments(call);
        let is_task =
            |a: &&crate::extract::python_program::Argument<'_>| a.name.is_none_or(|n| n == "sig");
        let Some(sig) = given.iter().filter(is_task).nth(1) else {
            return;
        };
        let at = |node| At { node, ..call };
        let place = self.program.place(at(sig.value));
        let function = self.program.child(at(sig.value), "function");
        let object = function.and_then(|f| self.program.child(f, "object"));
        let Some(object) = object else {
            self.push(
                "(not shown)".to_string(),
                End::NotShown(Why::NameNotShown),
                place,
            );
            return;
        };
        let end = match self.program.value(object) {
            Value::Code(_) | Value::Param { .. } => End::Found,
            // No line of the file gives the name a value, and Python itself has none like it.
            Value::Outside(name) if name.starts_with("builtins.") => {
                let near = self.tasks.near(self.program.source(object));
                End::NotThere(near)
            }
            Value::Outside(_) => End::Elsewhere,
            Value::Module(_) | Value::Unknown => match self.member_missing(object) {
                Some(end) => end,
                None => End::NotShown(Why::NameNotShown),
            },
        };
        let name = shown(self.program.source(object)).unwrap_or_else(|| "(not shown)".to_string());
        self.push(name, end, place);
    }

    /// `tasks.send` and `from .tasks import send` when that file has no such name.
    fn member_missing(&self, object: At) -> Option<End> {
        let program = self.program;
        let (module, name) = if program.kind(object) == "attribute" {
            let Value::Module(file) = program.value(program.child(object, "object")?) else {
                return None;
            };
            (file, program.source(program.child(object, "attribute")?))
        } else {
            let (full, file) =
                program
                    .imports(object.file)
                    .into_iter()
                    .find_map(|(_, full, file)| {
                        let last = full.rsplit('.').next()?;
                        (last == program.source(object)).then_some((full, file?))
                    })?;
            let is_file = program
                .path(file)
                .trim_end_matches(".py")
                .ends_with(&full.replace('.', "/"));
            if is_file {
                return None;
            }
            (file, program.source(object))
        };
        self.tasks.in_file(module, name)
    }

    /// `CRONJOBS = [("0 3 * * *", "app.jobs.clean")]`.
    fn crontab_line(&mut self, tuple: At) {
        let Some(tree) = self.program.tree(tuple.file) else {
            return;
        };
        let mut parts = tree.children(tuple.node).map(|node| At { node, ..tuple });
        let (Some(time), Some(job)) = (parts.next(), parts.next()) else {
            return;
        };
        if self.program.kind(time) != "string" || self.program.kind(job) != "string" {
            return;
        }
        let (Some(written), Some(name)) = (self.program.text(time), self.program.text(job)) else {
            return;
        };
        let place = self.program.place(time);
        let line = usize::try_from(place.line).unwrap_or(1);
        let is_name = name.contains('.') && !name.contains([' ', '/']);
        let Some(time) = times::time(&written, Form::Five, &place.file, line).filter(|_| is_name)
        else {
            return;
        };
        self.ends.times.push(time);
        // Any function will do here: this list needs no task.
        let end = match self.tasks.find(&name) {
            End::NoTask(_) => End::Found,
            end => end,
        };
        if let Some(name) = shown(&name) {
            self.push(name, end, place);
        }
    }
}

/// Every task of the repository.
struct Tasks<'p, 's> {
    program: &'p PythonProgram<'s>,
    /// Names that a decorator gives, with their places.
    named: BTreeMap<String, Place>,
    /// A decorator gives a name that the code doesn't show, or tasks are registered otherwise.
    has_more: bool,
    /// Each file by its name as a module, a package by its folder.
    modules: BTreeMap<String, FileId>,
    unread: BTreeSet<String>,
    installed: BTreeSet<String>,
}

fn module_of(path: &str) -> String {
    let path = path.trim_end_matches(".py");
    path.trim_end_matches("/__init__").replace('/', ".")
}

impl<'p, 's> Tasks<'p, 's> {
    fn read<'u>(
        program: &'p PythonProgram<'s>,
        files: &[(String, String)],
        unread: impl Iterator<Item = &'u str>,
    ) -> Self {
        let mut tasks = Tasks {
            program,
            named: BTreeMap::new(),
            has_more: files.iter().any(|(path, text)| {
                path.ends_with(".py")
                    && (text.contains("gen_task_name") || text.contains("register_task("))
            }),
            modules: program
                .files()
                .map(|(id, _)| (module_of(program.path(id)), id))
                .collect(),
            unread: unread.map(module_of).collect(),
            installed: installed::read(files, &Packages::read(files)),
        };
        for function in program.all("function_definition") {
            match tasks.kind_of(function) {
                IsTask::Named(name) => {
                    tasks.named.insert(name, program.place(function));
                }
                IsTask::NameNotShown => tasks.has_more = true,
                _ => {}
            }
        }
        tasks
    }

    fn kind_of(&self, function: At) -> IsTask {
        let mut found = IsTask::No;
        for decorator in self.program.decorators(function) {
            let is_call = self.program.kind(decorator) == "call";
            let called = match is_call {
                true => self.program.child(decorator, "function"),
                false => Some(decorator),
            };
            let source = called.map_or("", |c| self.program.source(c));
            if !MAKES_TASK.contains(&source.rsplit('.').next().unwrap_or(source)) {
                // Another decorator may make it a task as well.
                if found == IsTask::No {
                    found = IsTask::NotShown;
                }
                continue;
            }
            let given = if is_call {
                self.program.arguments(decorator)
            } else {
                Vec::new()
            };
            if given.iter().any(|a| a.star == Star::Two) {
                return IsTask::NameNotShown;
            }
            return match given.iter().find(|a| a.name == Some("name")) {
                None => IsTask::Yes,
                Some(name) => {
                    let name = self.program.text(At {
                        node: name.value,
                        ..decorator
                    });
                    name.map_or(IsTask::NameNotShown, IsTask::Named)
                }
            };
        }
        found
    }

    /// The module called `name`, from whatever folder the program starts in.
    fn module(&self, name: &str) -> Option<FileId> {
        let end = format!(".{name}");
        let mut all = self.modules.iter();
        let exact = self.modules.get(name);
        exact
            .or_else(|| all.find(|(m, _)| m.ends_with(&end)).map(|(_, id)| id))
            .copied()
    }

    fn find(&self, name: &str) -> End {
        if self.named.contains_key(name) {
            return End::Found;
        }
        let near = || {
            let mut all = self.named.iter();
            all.find(|(other, _)| is_near(other, name))
                .map(|(_, place)| place.clone())
        };
        let otherwise = |end: End| {
            if self.has_more {
                End::NotShown(Why::MayBeRegistered)
            } else {
                end
            }
        };
        let Some((module, own)) = name.rsplit_once('.') else {
            return otherwise(match near() {
                Some(place) => End::Missing(Some(place)),
                None => End::NotShown(Why::OtherProgram),
            });
        };
        if let Some(file) = self.module(module) {
            return self
                .in_file(file, own)
                .map_or(End::NotShown(Why::MayBeRegistered), |end| match end {
                    End::NotThere(place) => otherwise(End::NotThere(place.or_else(near))),
                    end => end,
                });
        }
        if self
            .unread
            .iter()
            .any(|m| m == module || m.ends_with(&format!(".{module}")))
        {
            return End::NotShown(Why::PartNotRead);
        }
        let first = name.split('.').next().unwrap_or(name);
        let as_package = first.replace('_', "-").to_ascii_lowercase();
        let is_installed =
            first == "celery" || self.installed.iter().any(|p| p.contains(&as_package));
        // The folder the name begins with: an import starts at one that no package lies around.
        let start = format!("{first}.");
        let is_own = self.modules.keys().any(|m| {
            m.starts_with(&start)
                || m.split_once(&format!(".{start}"))
                    .is_some_and(|(before, _)| !self.modules.contains_key(before))
        });
        if is_own && !is_installed {
            // `app.task.send` for `app.tasks.send`.
            let mut all = self.modules.iter();
            let beside = all.find(|(m, id)| {
                let folder = |m: &str| m.rsplit_once('.').map(|(f, _)| f.to_string());
                let is_beside = folder(m).is_some_and(|f| Some(f) == folder(module));
                is_beside && matches!(self.in_file(**id, own), Some(End::Found))
            });
            let place = beside.and_then(|(_, id)| {
                let root = self.program.tree(*id)?.root();
                match self.program.bound(*id, (root, own)) {
                    [Bound::Definition(node)] => Some(self.first_line(At {
                        file: *id,
                        node: *node,
                    })),
                    _ => None,
                }
            });
            return otherwise(End::Missing(place.or_else(near)));
        }
        match (is_installed, near()) {
            (true, _) => End::Elsewhere,
            (false, Some(place)) => otherwise(End::Missing(Some(place))),
            (false, None) => End::NotShown(Why::OtherProgram),
        }
    }

    /// What `name` is in a file. `None` when the file brings it from somewhere else.
    fn in_file(&self, file: FileId, name: &str) -> Option<End> {
        let tree = self.program.tree(file)?;
        let source = tree.text(tree.root());
        let bound = self.program.bound(file, (tree.root(), name));
        if bound.is_empty() {
            let is_open = source.contains("import *") || source.contains("globals()");
            let near = || {
                let own = tree.children(tree.root()).filter(|n| {
                    tree.is(*n, "function_definition") || tree.is(*n, "decorated_definition")
                });
                let own = own.map(|n| tree.child(n, "definition").unwrap_or(n));
                let mut named = own.filter_map(|n| Some((tree.text(tree.child(n, "name")?), n)));
                named
                    .find(|(other, _)| is_near(other, name))
                    .map(|(_, n)| self.first_line(At { file, node: n }))
            };
            return (!is_open).then(|| End::NotThere(near()));
        }
        let [Bound::Definition(node)] = bound else {
            return None;
        };
        let at = At { file, node: *node };
        let place = self.first_line(at);
        if !tree.is(*node, "function_definition") {
            return Some(End::Found);
        }
        match self.kind_of(at) {
            IsTask::Yes => Some(End::Found),
            // It is a task under another name.
            IsTask::Named(_) => Some(End::NotThere(Some(place))),
            IsTask::No if !source.contains(&format!("task({name}")) => Some(End::NoTask(place)),
            _ => None,
        }
    }

    fn first_line(&self, at: At) -> Place {
        let place = self.program.place(at);
        Place {
            end_line: place.line,
            ..place
        }
    }

    /// The task called almost like `name`.
    fn near(&self, name: &str) -> Option<Place> {
        let mut all = self.program.all("function_definition");
        let own = |f: At| {
            self.program
                .child(f, "name")
                .map_or("", |n| self.program.source(n))
        };
        all.find(|f| self.kind_of(*f) != IsTask::No && is_near(own(*f), name))
            .map(|f| self.first_line(f))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum IsTask {
    Yes,
    Named(String),
    /// A task whose name the code doesn't show.
    NameNotShown,
    /// It has a decorator that nobody knows.
    NotShown,
    No,
}

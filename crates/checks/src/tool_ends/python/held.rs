//! Functions that are called through something that holds them: a parameter, an attribute of an
//! object, a dataclass that is handed on. `Agent(run_tool)`, and `context.run_tool(..)` later.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::dicts::members;
use super::makers::fields_in_order;
use super::passed::function_in;
use crate::client_server::syntax::{At, FileId};
use crate::extract::python_program::{is_function, PythonProgram, Star, Value};
use crate::tool_ends::quick::ByPlace;

/// Names, attributes and parameters followed into one another for one call.
const MAX_STEPS: usize = 24;
/// Places that call one function that are looked at.
const MAX_PLACES: usize = 40;

/// Which function of the repository a call runs, and which calls run a function.
#[derive(Default)]
pub(super) struct Held {
    known: OnceCell<Known>,
    returns: RefCell<ByPlace<Rc<[At]>>>,
}

#[derive(Default)]
struct Known {
    /// Every function a call that goes through something can run. A call is left out when the code
    /// does not show all of them.
    functions: HashMap<At, Vec<At>>,
    /// The calls of each function that is held somewhere, the plain ones included.
    calls: HashMap<At, Vec<At>>,
}

impl Held {
    /// The calls that run `function`.
    pub(super) fn callers<'a>(&'a self, program: &'a PythonProgram<'_>, function: At) -> &'a [At] {
        match self.known(program).calls.get(&function) {
            Some(calls) => calls,
            None => program.callers(function),
        }
    }

    /// The one function a call runs.
    pub(super) fn callee(&self, program: &PythonProgram<'_>, call: At) -> Option<At> {
        program.callee(call).or_else(|| {
            match self.known(program).functions.get(&call)?.as_slice() {
                [only] => Some(*only),
                _ => None,
            }
        })
    }

    /// The functions a call may run, when there are several and the code shows all of them.
    pub(super) fn choices(&self, program: &PythonProgram<'_>, call: At) -> &[At] {
        let functions = self.known(program).functions.get(&call);
        let several = functions.filter(|all| all.len() > 1 && program.callee(call).is_none());
        several.map_or(&[], Vec::as_slice)
    }

    fn known(&self, program: &PythonProgram<'_>) -> &Known {
        self.known.get_or_init(|| Known::read(program))
    }

    /// The expressions a function can give back. Many places ask it of the same function.
    pub(super) fn returns(&self, program: &PythonProgram<'_>, function: At) -> Rc<[At]> {
        if let Some(known) = self.returns.borrow().get(&function) {
            return Rc::clone(known);
        }
        let found: Rc<[At]> = program.returns(function).into();
        let mut returns = self.returns.borrow_mut();
        returns.insert(function, Rc::clone(&found));
        found
    }
}

impl Known {
    fn read(program: &PythonProgram<'_>) -> Self {
        let mut known = Known::default();
        let outside = SetOutside::read(program);
        for call in program.all("call") {
            let Some(callee) = program.child(call, "function") else {
                continue;
            };
            if program.callee(call).is_some() {
                continue;
            }
            let mut functions = Vec::new();
            let mut left = MAX_STEPS;
            // `asyncio.to_thread(run, call)` runs `run`.
            let callee = function_in(program, call).unwrap_or(callee);
            let is_all = functions_of((program, &outside), callee, &[], &mut left, &mut functions);
            if is_all && !functions.is_empty() {
                known.functions.insert(call, functions);
            }
        }
        for (call, functions) in &known.functions {
            for function in functions {
                let calls = known.calls.entry(*function);
                let calls = calls.or_insert_with(|| program.callers(*function).to_vec());
                calls.push(*call);
            }
        }
        for calls in known.calls.values_mut() {
            calls.sort_unstable();
        }
        known
    }
}

/// Collect the functions that the value at `at`, or what lies in it under `path`, can be. False
/// when that is not all of them.
fn functions_of<'s>(
    (program, outside): (&PythonProgram<'s>, &SetOutside),
    at: At,
    path: &[&'s str],
    left: &mut usize,
    found: &mut Vec<At>,
) -> bool {
    match left.checked_sub(1) {
        Some(less) => *left = less,
        None => return false,
    }
    if program.kind(at) == "attribute" && outside.has(program, at) {
        return false;
    }
    // Nothing to call is no function that is hidden.
    if path.is_empty() && program.source(at) == "None" {
        return true;
    }
    match program.value(at) {
        Value::Code(code) => match (program.kind(code), path.split_first()) {
            (kind, None) if is_function(kind) => {
                if !found.contains(&code) {
                    found.push(code);
                }
                true
            }
            ("dictionary", Some((key, rest))) => {
                let entries = members(program, code).list;
                let entry = entries.iter().find(|(name, _)| name == key);
                entry
                    .is_some_and(|(_, at)| functions_of((program, outside), *at, rest, left, found))
            }
            ("call", Some((key, rest))) => {
                let given = given_to_class(program, code, key);
                given.is_some_and(|at| functions_of((program, outside), at, rest, left, found))
            }
            _ => false,
        },
        Value::Param { function, index } => {
            let calls = program.callers(function);
            if calls.is_empty() || calls.len() > MAX_PLACES {
                return false;
            }
            calls.iter().all(|call| {
                let given = program.given(*call, function).into_iter();
                let given = given
                    .filter(|(to, _)| *to == index)
                    .map(|(_, at)| at)
                    .next();
                given.is_some_and(|at| functions_of((program, outside), at, path, left, found))
            })
        }
        // A step on the way there is not shown by `value`: a field that a dataclass declares.
        Value::Unknown if program.kind(at) == "attribute" => {
            let (object, key) = (program.child(at, "object"), program.child(at, "attribute"));
            let (Some(object), Some(key)) = (object, key) else {
                return false;
            };
            let mut longer = vec![program.source(key)];
            longer.extend(path);
            functions_of((program, outside), object, &longer, left, found)
        }
        _ => false,
    }
}

/// The attributes that code beside their class gives a value, each with the files that do it:
/// `agent.run_tool = wrapped`, `setattr(agent, "run_tool", wrapped)`.
struct SetOutside(HashMap<String, Vec<FileId>>);

impl SetOutside {
    fn read(program: &PythonProgram<'_>) -> Self {
        let mut found: HashMap<String, Vec<FileId>> = HashMap::new();
        let assigned = program.all("assignment").filter_map(|one| {
            let left = program.child(one, "left")?;
            let key = program.child(left, "attribute")?;
            let on = program.source(program.child(left, "object")?);
            let is_own = matches!(on, "self" | "cls");
            (!is_own).then(|| (program.source(key).to_string(), one.file))
        });
        let named = program.all("call").filter_map(|call| {
            let callee = program.child(call, "function")?;
            if program.source(callee) != "setattr" {
                return None;
            }
            let node = program.arguments(call).get(1)?.value;
            Some((program.text(At { node, ..call })?, call.file))
        });
        for (key, file) in assigned.chain(named) {
            found.entry(key).or_default().push(file);
        }
        SetOutside(found)
    }

    /// Whether the attribute at `at` may be one of them.
    fn has(&self, program: &PythonProgram<'_>, at: At) -> bool {
        let key = program
            .child(at, "attribute")
            .map(|key| program.source(key));
        let Some(files) = key.and_then(|key| self.0.get(key)) else {
            return false;
        };
        // The class the attribute is one of, where the code shows it.
        let on = program.child(at, "object");
        let is_own = on.is_some_and(|on| matches!(program.source(on), "self" | "cls"));
        let class = program
            .function_of(at)
            .filter(|_| is_own)
            .and_then(|function| program.class_of_method(function))
            .and_then(|class| program.child(class, "name"));
        files.iter().any(|file| {
            let source = program
                .tree(*file)
                .map_or("", |tree| tree.text(tree.root()));
            class.is_none_or(|class| source.contains(program.source(class)))
        })
    }
}

/// What `Context(run_tool=run_tool)` keeps under `key`, for a class whose fields stand in its body
/// or are set in its `__init__`.
pub(super) fn given_to_class(program: &PythonProgram<'_>, call: At, key: &str) -> Option<At> {
    let Value::Code(class) = program.value(program.child(call, "function")?) else {
        return None;
    };
    if program.kind(class) != "class_definition" {
        return None;
    }
    let arguments = program.arguments(call);
    let index = match program.callee(call) {
        Some(init) => {
            let Value::Param { function, index } = program.attribute(call, key) else {
                return None;
            };
            let mut given = program.given(call, init).into_iter();
            let (_, at) = given.find(|(to, _)| function == init && *to == index)?;
            return Some(at);
        }
        None => {
            let fields = fields_in_order(program, class);
            fields.iter().position(|(name, _)| *name == key)?
        }
    };
    let named = arguments.iter().find(|a| a.name == Some(key));
    let by_place = || {
        let before = arguments.iter().take(index + 1);
        let is_plain = before
            .clone()
            .all(|a| a.name.is_none() && a.star == Star::None);
        arguments.get(index).filter(|_| is_plain)
    };
    let node = named.or_else(by_place)?.value;
    Some(At { node, ..call })
}

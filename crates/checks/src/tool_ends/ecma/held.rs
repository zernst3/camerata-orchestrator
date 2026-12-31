//! Functions that are called through something that holds them: a parameter, a field of a class,
//! an object that is handed on. `new Agent({ runTool })`, and `context.runTool(..)` later.

use std::cell::OnceCell;
use std::collections::HashMap;

use super::changed::Changed;
use super::injected::Injected;
use super::objects::members;
use super::schema::method;
use crate::client_server::syntax::module::{is_function, Binding, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Program, Value};

/// Names, fields and parameters followed into one another for one call.
const MAX_STEPS: usize = 24;
/// Places that make an object of one class, or call one function, that are looked at.
const MAX_PLACES: usize = 40;

/// Which function of the repository a call runs, and which calls run a function.
#[derive(Default)]
pub(super) struct Held<'s> {
    known: OnceCell<Known>,
    /// What code changes later, for whoever follows a table or an object.
    pub(super) changed: Changed<'s>,
}

#[derive(Default)]
struct Known {
    /// Every function a call that goes through something can run. A call is left out when the code
    /// does not show all of them.
    functions: HashMap<At, Vec<At>>,
    /// The calls of each function, the plain ones included.
    calls: HashMap<At, Vec<At>>,
}

impl<'s> Held<'s> {
    /// The calls that run `function`, in the order of the files.
    pub(super) fn callers_of(&self, program: &Program<'s>, function: At) -> &[At] {
        let calls = &self.known(program).calls;
        calls.get(&function).map_or(&[], Vec::as_slice)
    }

    /// The one function a call runs.
    pub(super) fn callee(&self, program: &Program<'s>, call: At) -> Option<At> {
        program.callee(call).or_else(|| {
            match self.known(program).functions.get(&call)?.as_slice() {
                [only] => Some(*only),
                _ => None,
            }
        })
    }

    /// The functions a call may run, when there are several and the code shows all of them.
    pub(super) fn choices(&self, program: &Program<'s>, call: At) -> &[At] {
        let functions = self.known(program).functions.get(&call);
        let several = functions.filter(|all| all.len() > 1 && program.callee(call).is_none());
        several.map_or(&[], Vec::as_slice)
    }

    fn known(&self, program: &Program<'s>) -> &Known {
        self.known
            .get_or_init(|| Known::read(program, &self.changed))
    }
}

impl Known {
    fn read<'s>(program: &Program<'s>, changed: &Changed<'s>) -> Self {
        let mut known = Known::default();
        let mut open = Vec::new();
        let mut made: HashMap<At, Vec<At>> = HashMap::new();
        for (file, module) in program.files() {
            for node in &module.calls {
                let call = At { file, node: *node };
                if module.tree.is(*node, "new_expression") {
                    if let Value::Instance(class) = program.value(call) {
                        made.entry(class).or_default().push(call);
                    }
                    continue;
                }
                match program.callee(call) {
                    Some(function) => known.calls.entry(function).or_default().push(call),
                    None => open.push(call),
                }
            }
        }
        let search = Search {
            program,
            calls: &known.calls,
            made: &made,
            changed,
            injected: Injected::default(),
        };
        let mut found = Vec::new();
        for call in open {
            let Some(callee) = program
                .module(call.file)
                .and_then(|m| m.tree.child(call.node, "function"))
            else {
                continue;
            };
            let mut functions = Vec::new();
            let mut left = MAX_STEPS;
            let is_all = search.functions(
                At {
                    node: callee,
                    ..call
                },
                &[],
                &mut left,
                &mut functions,
            );
            if !functions.is_empty() && is_all {
                found.push((call, functions));
            }
        }
        for (call, functions) in found {
            for function in &functions {
                known.calls.entry(*function).or_default().push(call);
            }
            known.functions.insert(call, functions);
        }
        for calls in known.calls.values_mut() {
            calls.sort_unstable();
        }
        known
    }
}

struct Search<'a, 'p, 's> {
    program: &'p Program<'s>,
    calls: &'a HashMap<At, Vec<At>>,
    /// Where objects of a class are made.
    made: &'a HashMap<At, Vec<At>>,
    changed: &'a Changed<'s>,
    injected: Injected,
}

impl<'s> Search<'_, '_, 's> {
    /// Collect the functions that the value at `at`, or what lies in it under `path`, can be.
    /// False when that is not all of them.
    fn functions(&self, at: At, path: &[&'s str], left: &mut usize, found: &mut Vec<At>) -> bool {
        let Some(module) = self.program.module(at.file) else {
            return false;
        };
        match left.checked_sub(1) {
            Some(less) => *left = less,
            None => return false,
        }
        let tree = &module.tree;
        let node = module.bare(at.node);
        let here = |node| At { node, ..at };
        match self.program.value(here(node)) {
            Value::Code(code) => match (self.program.kind(code), path.split_first()) {
                (kind, None) if is_function(kind) => {
                    if !found.contains(&code) {
                        found.push(code);
                    }
                    true
                }
                ("object", Some((key, rest))) => {
                    let is_changed = self.changed.has_key(self.program, code, key);
                    let inner = members(self.program, code).get(key);
                    let inner = inner.filter(|_| !is_changed);
                    inner.is_some_and(|inner| self.functions(inner, rest, left, found))
                }
                // `this.runTool.bind(this)` is the same function, and `makeRunTool(client)` gives
                // one back.
                ("call_expression", None) => {
                    let bound = method(self.program, code).filter(|(_, name)| *name == "bind");
                    match bound {
                        Some((on, _)) => self.functions(on, path, left, found),
                        None => self.given_back(code, path, left, found),
                    }
                }
                // `null` calls nothing.
                ("null", None) => true,
                // `makeContext()` with one object it gives back.
                ("call_expression", Some(_)) => self.given_back(code, path, left, found),
                _ => false,
            },
            Value::Instance(class) => match path.split_first() {
                Some((key, rest)) => self.of_field(class, key, rest, left, found),
                None => false,
            },
            Value::Param(file, param) => {
                let whole: Vec<&'s str> = param.path.iter().chain(path).copied().collect();
                let function = At {
                    file,
                    node: param.function,
                };
                self.of_parameter(function, param.index, &whole, left, found)
            }
            // A step on the way there is not shown by `value`: a field that gets its value later.
            Value::Unknown => match tree.kind(node) {
                "member_expression" => {
                    let object = tree.child(node, "object");
                    let key = tree.child(node, "property");
                    let (Some(object), Some(key)) = (object, key) else {
                        return false;
                    };
                    let mut longer = vec![tree.text(key)];
                    longer.extend(path);
                    self.functions(here(object), &longer, left, found)
                }
                "identifier" | "shorthand_property_identifier" => {
                    match module.binding(tree.text(node), node) {
                        Some(Binding::Value(value)) => {
                            self.functions(here(*value), path, left, found)
                        }
                        Some(Binding::Taken { from, path: keys }) => {
                            let longer: Vec<&'s str> = keys.iter().chain(path).copied().collect();
                            self.functions(here(*from), &longer, left, found)
                        }
                        _ => false,
                    }
                }
                _ => false,
            },
            Value::Global(name) => path.is_empty() && name == ["undefined"],
            Value::Module(_) | Value::Outside(_) | Value::Absent => false,
        }
    }

    /// What the function that `call` runs gives back at its only end.
    fn given_back(
        &self,
        call: At,
        path: &[&'s str],
        left: &mut usize,
        found: &mut Vec<At>,
    ) -> bool {
        let function = self.program.callee(call);
        let returns = function.map(|function| self.program.returns(function));
        match returns.as_deref() {
            Some([only]) => self.functions(*only, path, left, found),
            _ => false,
        }
    }

    /// What every place that calls `function` gives this parameter.
    fn of_parameter(
        &self,
        function: At,
        index: usize,
        path: &[&'s str],
        left: &mut usize,
        found: &mut Vec<At>,
    ) -> bool {
        let calls = match self.constructor_of(function) {
            Some(class) => self.made.get(&class),
            None => self.calls.get(&function),
        };
        let Some(calls) = calls.filter(|calls| calls.len() <= MAX_PLACES) else {
            return false;
        };
        calls.iter().all(|call| {
            let module = self.program.module(call.file);
            let given = module.and_then(|m| {
                let arguments = m.arguments(call.node);
                let before = arguments.iter().take(index + 1);
                let mut spread = before.filter(|a| m.tree.is(**a, "spread_element"));
                let is_shown = spread.next().is_none();
                arguments.get(index).copied().filter(|_| is_shown)
            });
            given.is_some_and(|node| self.functions(At { node, ..*call }, path, left, found))
        })
    }

    /// The class whose constructor a function is.
    fn constructor_of(&self, function: At) -> Option<At> {
        let tree = &self.program.module(function.file)?.tree;
        let name = tree.child(function.node, "name")?;
        (tree.is(function.node, "method_definition") && tree.text(name) == "constructor")
            .then(|| self.program.class_of(function))?
    }

    /// Whether code beside the class may give the field `key` of its objects another value:
    /// `agent.runTool = wrapped`.
    fn is_set_outside(&self, of_class: &Module<'s>, class: At, key: &str) -> bool {
        let name = of_class.tree.child(class.node, "name");
        let name = name.map(|name| of_class.tree.text(name));
        self.program.files().any(|(file, module)| {
            let tree = &module.tree;
            module.members_called(key).iter().any(|member| {
                let up = tree.parent(*member);
                let is_set = tree.field(*member) == "left"
                    && tree.is(up, "assignment_expression")
                    && tree.child(up, "right").is_some();
                let on = tree.child(*member, "object").map(|on| module.bare(on));
                let Some(on) = on.filter(|on| is_set && !tree.is(*on, "this")) else {
                    return false;
                };
                match self.program.value(At { file, node: on }) {
                    Value::Instance(of) => of == class,
                    Value::Code(_) | Value::Global(_) | Value::Outside(_) => false,
                    // Nobody says what it is, and the file knows the class.
                    _ => name.is_none_or(|name| tree.text(tree.root()).contains(name)),
                }
            })
        })
    }

    /// What a field holds that a framework gives an object: `constructor(private rates: Rates)`.
    /// No code makes that object, so the type of the field says which one it is.
    fn of_injected(
        &self,
        class: At,
        key: &'s str,
        path: &[&'s str],
        left: &mut usize,
        found: &mut Vec<At>,
    ) -> bool {
        let Some((method, rest)) = path.split_first() else {
            return false;
        };
        let given = self.injected.class_of(self.program, class, key);
        given.is_some_and(|given| {
            !self.injected.is_replaced(self.program, given, method)
                && self.of_field(given, method, rest, left, found)
        })
    }

    /// What a field of an object of the repository's own class holds.
    fn of_field(
        &self,
        class: At,
        key: &'s str,
        path: &[&'s str],
        left: &mut usize,
        found: &mut Vec<At>,
    ) -> bool {
        let Some(module) = self.program.module(class.file) else {
            return false;
        };
        let here = |node| At { node, ..class };
        if self.is_set_outside(module, class, key) {
            return false;
        }
        if module.is_field_written(key) {
            let value = module.field_written(key).map(here);
            let own = value.filter(|value| self.program.class_of(*value) == Some(class));
            return own.is_some_and(|value| self.functions(value, path, left, found));
        }
        if let Some((constructor, index)) = property_of_constructor(module, class.node, key) {
            if self.made.contains_key(&class) {
                return self.of_parameter(here(constructor), index, path, left, found);
            }
        }
        match self.program.member_of(Value::Instance(class), key) {
            Value::Code(code) => self.functions(code, path, left, found),
            _ => self.of_injected(class, key, path, left, found),
        }
    }
}

/// `constructor(private readonly runTool: ..)`: the parameter that is a field as well.
pub(super) fn property_of_constructor(
    module: &Module<'_>,
    class: NodeId,
    key: &str,
) -> Option<(NodeId, usize)> {
    let tree = &module.tree;
    let body = tree.child(class, "body")?;
    let constructor = tree.children(body).find(|member| {
        let name = tree.child(*member, "name");
        tree.is(*member, "method_definition")
            && tree.child(*member, "body").is_some()
            && name.is_some_and(|name| tree.text(name) == "constructor")
    })?;
    let list = tree.child(constructor, "parameters")?;
    let index = tree.children(list).position(|parameter| {
        let pattern = tree.child(parameter, "pattern");
        let before = pattern.map(|pattern| {
            let (start, name) = (tree.span(parameter).0, tree.span(pattern).0);
            &tree.text(parameter)[..name - start]
        });
        let is_field = before.is_some_and(|before| {
            let mut words = before.split_whitespace();
            words.any(|word| matches!(word, "private" | "protected" | "public" | "readonly"))
        });
        is_field && pattern.is_some_and(|pattern| tree.text(pattern) == key)
    })?;
    Some((constructor, index))
}

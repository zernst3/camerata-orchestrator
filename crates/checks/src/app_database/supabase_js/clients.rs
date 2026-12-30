//! What was found out about the clients of one program, each thing once.
//!
//! One name is asked for by many queries, and one function is met on many ways. Without a memory
//! every way walks the same code again, and with a few names that lead to each other the work grows
//! with the number of ways instead of the number of names. What is remembered belongs to the number
//! of steps that were left, so an answer is the same as without the memory.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;

use super::client::{is_supabase, Client};
use crate::client_server::syntax::module::{is_class, Binding, Export, Module, Origin};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program, Value};

/// One thing that is asked, with the steps that are left for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Asked<'s> {
    Value(At, usize),
    Type(At, usize),
    Name(FileId, &'s str, usize),
}

/// A place that gives a name a value or a type.
pub(super) struct Given {
    pub(super) value: Option<NodeId>,
    pub(super) typed: Option<NodeId>,
}

/// A parameter: its function, its place there and the keys that are taken out of it.
pub(super) type ParamOf<'s> = (At, usize, Vec<&'s str>);

/// The names of one file.
#[derive(Default)]
pub(super) struct Names<'s> {
    /// Every place that gives a name something, in the order of the file.
    pub(super) given: HashMap<&'s str, Vec<Given>>,
    /// What the file says a type is, the first one of a name.
    pub(super) types: HashMap<&'s str, NodeId>,
    /// `({ supabase } = data)`: the value that each such name comes from, the first one.
    pub(super) taken: HashMap<&'s str, NodeId>,
}

/// The fields of one class with a type or a value, by their name.
type Fields<'s> = HashMap<&'s str, Vec<NodeId>>;

/// A program with the clients that were found in it.
pub(super) struct Clients<'p, 's> {
    program: &'p Program<'s>,
    names: RefCell<HashMap<FileId, Rc<Names<'s>>>>,
    known: RefCell<HashMap<Asked<'s>, Option<Client>>>,
    /// What the callers of a function give one of its parameters. `None` as long as it is looked for,
    /// so that a function that calls itself ends.
    given: RefCell<HashMap<ParamOf<'s>, Option<Client>>>,
    /// What a function of this name gives back everywhere in the code.
    named: RefCell<HashMap<&'s str, Option<Client>>>,
    /// The class of what stands behind a name of a file.
    classes: RefCell<HashMap<(FileId, &'s str), Option<At>>>,
    fields: RefCell<HashMap<At, Rc<Fields<'s>>>>,
    looks: Cell<usize>,
    names_a_schema: OnceCell<bool>,
    contexts: OnceCell<Vec<At>>,
    provided: OnceCell<Vec<(&'s str, At)>>,
}

impl<'s> Deref for Clients<'_, 's> {
    type Target = Program<'s>;

    fn deref(&self) -> &Program<'s> {
        self.program
    }
}

impl<'p, 's> Clients<'p, 's> {
    pub(super) fn new(program: &'p Program<'s>) -> Self {
        Clients {
            program,
            names: RefCell::default(),
            known: RefCell::default(),
            given: RefCell::default(),
            named: RefCell::default(),
            classes: RefCell::default(),
            fields: RefCell::default(),
            looks: Cell::new(0),
            names_a_schema: OnceCell::new(),
            contexts: OnceCell::new(),
            provided: OnceCell::new(),
        }
    }

    /// Whether some options in the code may give a client a schema: `{ db: { schema: "shop" } }`, or
    /// a `db` beside a package of Supabase that is not written out.
    pub(super) fn names_a_schema(&self) -> bool {
        *self.names_a_schema.get_or_init(|| {
            self.program.files().any(|(file, module)| {
                let tree = &module.tree;
                let is_near = module.specifiers().iter().any(|s| is_supabase(s));
                let mut set = module.members_called("db").iter();
                // `options.db = ...`
                if is_near && set.any(|m| tree.field(*m) == "left") {
                    return true;
                }
                let is_one = |at: &NodeId| {
                    let value = tree.child(*at, "value").unwrap_or(*at);
                    match self.program.value(At { file, node: value }) {
                        Value::Code(at) if self.program.kind(at) == "object" => {
                            let made = self.program.module(at.file);
                            made.is_some_and(|m| m.tree.text(at.node).contains("schema"))
                        }
                        // `{ db }` with a client of another package, as a context hands it on.
                        Value::Code(_) | Value::Module(_) | Value::Outside(_) => false,
                        Value::Instance(_) | Value::Absent => false,
                        _ => is_near,
                    }
                };
                module.given_as("db").iter().any(is_one)
            })
        })
    }

    /// The same for a parameter, however many steps led to it.
    pub(super) fn once_given(
        &self,
        param: ParamOf<'s>,
        look: impl FnOnce() -> Option<Client>,
    ) -> Option<Client> {
        if let Some(known) = self.given.borrow().get(&param) {
            return known.clone();
        }
        self.given.borrow_mut().insert(param.clone(), None);
        let found = look();
        self.given.borrow_mut().insert(param, found.clone());
        found
    }

    pub(super) fn once_class(
        &self,
        name: (FileId, &'s str),
        look: impl FnOnce() -> Option<At>,
    ) -> Option<At> {
        if let Some(known) = self.classes.borrow().get(&name) {
            return *known;
        }
        self.classes.borrow_mut().insert(name, None);
        let found = look();
        self.classes.borrow_mut().insert(name, found);
        found
    }

    pub(super) fn once_named(
        &self,
        key: &'s str,
        look: impl FnOnce() -> Option<Client>,
    ) -> Option<Client> {
        if let Some(known) = self.named.borrow().get(key) {
            return known.clone();
        }
        self.named.borrow_mut().insert(key, None);
        let found = look();
        self.named.borrow_mut().insert(key, found.clone());
        found
    }

    /// The answer, looked up only when nobody asked before.
    pub(super) fn once(
        &self,
        asked: Asked<'s>,
        look: impl FnOnce() -> Option<Client>,
    ) -> Option<Client> {
        if let Some(known) = self.known.borrow().get(&asked) {
            return known.clone();
        }
        self.looks.set(self.looks.get() + 1);
        let found = look();
        self.known.borrow_mut().insert(asked, found.clone());
        found
    }

    /// How often something was looked up.
    #[cfg(test)]
    pub(super) fn looks(&self) -> usize {
        self.looks.get()
    }

    /// The fields of a class: those that it declares, and those that the parameters of its constructor
    /// make.
    pub(super) fn fields(&self, class: At) -> Option<Rc<Fields<'s>>> {
        if let Some(known) = self.fields.borrow().get(&class) {
            return Some(known.clone());
        }
        let tree = &self.program.module(class.file)?.tree;
        let mut found: Fields<'s> = HashMap::new();
        for node in tree.subtree_without(class.node, is_class) {
            let name = match tree.kind(node) {
                "public_field_definition" | "field_definition" => tree.child(node, "name"),
                "required_parameter" => tree.child(node, "pattern"),
                _ => None,
            };
            if let Some(name) = name {
                found.entry(tree.text(name)).or_default().push(node);
            }
        }
        let found = Rc::new(found);
        self.fields.borrow_mut().insert(class, found.clone());
        Some(found)
    }

    /// The types that the app gives tRPC as its context: `initTRPC.context<Context>().create()`.
    /// What the plugins of the app give to every file.
    pub(super) fn provided(&self) -> &[(&'s str, At)] {
        self.provided.get_or_init(|| super::plugins::all(self))
    }

    pub(super) fn contexts(&self) -> &[At] {
        self.contexts.get_or_init(|| {
            let mut found = Vec::new();
            for (file, module) in self.program.files() {
                let tree = &module.tree;
                if !tree.text(tree.root()).contains("initTRPC") {
                    continue;
                }
                for call in &module.calls {
                    let called = tree.child(*call, "function");
                    let is_it = called.is_some_and(|f| tree.text(f).ends_with(".context"));
                    let typed = tree.child(*call, "type_arguments").filter(|_| is_it);
                    let typed = typed.and_then(|all| tree.children(all).next());
                    found.extend(typed.map(|node| At { file, node }));
                }
            }
            found
        })
    }

    /// The names of a file, read from its tree once.
    pub(super) fn names(&self, file: FileId) -> Option<Rc<Names<'s>>> {
        if let Some(known) = self.names.borrow().get(&file) {
            return Some(known.clone());
        }
        let names = Rc::new(self.read(file)?);
        self.names.borrow_mut().insert(file, names.clone());
        Some(names)
    }

    /// Where a file that does not declare a type has it from.
    pub(super) fn given_on(&self, file: FileId, name: &'s str) -> Option<(FileId, &'s str)> {
        let module = self.program.module(file)?;
        match module.exports.get(name) {
            Some(Export::From {
                specifier,
                origin: Origin::Named(name),
            }) => Some((self.program.import(file, specifier)?, *name)),
            Some(Export::Local(local)) => match module.binding_of_file(local) {
                Some(Binding::Import {
                    specifier,
                    origin: Origin::Named(name),
                }) => Some((self.program.import(file, specifier)?, *name)),
                _ => (*local != name).then_some((file, *local)),
            },
            Some(_) => None,
            None => {
                let mut from = module.star_exports.iter();
                from.find_map(|specifier| {
                    let next = self.program.import(file, specifier)?;
                    let has = self.names(next)?.types.contains_key(name)
                        || self.program.module(next)?.exports.contains_key(name);
                    has.then_some((next, name))
                })
            }
        }
    }

    fn read(&self, file: FileId) -> Option<Names<'s>> {
        let module = self.program.module(file)?;
        let tree = &module.tree;
        let mut names = Names::default();
        for node in tree.subtree(tree.root()) {
            let (target, value) = match tree.kind(node) {
                "variable_declarator" => ("name", "value"),
                "assignment_expression" | "augmented_assignment_expression" => ("left", "right"),
                kind @ ("type_alias_declaration" | "interface_declaration") => {
                    let holds = if kind == "interface_declaration" {
                        "body"
                    } else {
                        "value"
                    };
                    let name = tree.child(node, "name");
                    if let (Some(name), Some(is)) = (name, tree.child(node, holds)) {
                        names.types.entry(tree.text(name)).or_insert(is);
                    }
                    continue;
                }
                _ => continue,
            };
            let list = tree
                .child(node, target)
                .filter(|t| tree.is(*t, "array_pattern"));
            if let (Some(list), Some(value)) = (list, tree.child(node, value)) {
                if let Some(all) = waited_for(module, value) {
                    // A hole in the list would move the names: `[, supabase]`
                    let written = tree.text(list).replace(char::is_whitespace, "");
                    if written.starts_with("[,") || written.contains(",,") {
                        continue;
                    }
                    for (one, value) in tree.children(list).zip(all) {
                        if tree.is(one, "identifier") {
                            let given = names.given.entry(tree.text(one)).or_default();
                            given.push(Given {
                                value: Some(value),
                                typed: None,
                            });
                        }
                    }
                    continue;
                }
            }
            // `const [supabase] = useState(...)` gives the first name.
            let target = tree.child(node, target).and_then(|target| {
                match tree.is(target, "array_pattern") {
                    true => tree.children(target).next(),
                    false => Some(target),
                }
            });
            if let Some(pattern) = target.filter(|n| tree.is(*n, "object_pattern")) {
                let is_later = tree.is(node, "assignment_expression");
                if let Some(value) = tree.child(node, value).filter(|_| is_later) {
                    for one in tree.children(pattern) {
                        names.taken.entry(tree.text(one)).or_insert(value);
                    }
                }
                continue;
            }
            let Some(name) = target.filter(|n| tree.is(*n, "identifier")) else {
                continue;
            };
            names.given.entry(tree.text(name)).or_default().push(Given {
                value: tree.child(node, value),
                typed: tree.child(node, "type"),
            });
        }
        Some(names)
    }
}

/// The parts of `await Promise.all([getUser(), createClient()])`.
fn waited_for(module: &Module<'_>, value: NodeId) -> Option<Vec<NodeId>> {
    let tree = &module.tree;
    let call = module.bare(value);
    let called = tree.child(call, "function")?;
    if !tree.is(call, "call_expression") || tree.text(called) != "Promise.all" {
        return None;
    }
    let first = module.bare(*module.arguments(call).first()?);
    let is_list = tree.is(first, "array");
    is_list.then(|| tree.children(first).collect())
}

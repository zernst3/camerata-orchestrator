//! What was found out about the clients of one program, each thing once.
//!
//! One name is asked for by many queries, and one function is met on many ways. Without a memory
//! every way walks the same code again, and with a few names that lead to each other the work grows
//! with the number of ways instead of the number of names. What is remembered belongs to the number
//! of steps that were left, so an answer is the same as without the memory.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;

use super::client::Client;
use crate::client_server::syntax::module::{Binding, Export, Origin};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, FileId, Program};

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

/// The names of one file.
#[derive(Default)]
pub(super) struct Names<'s> {
    /// Every place that gives a name something, in the order of the file.
    pub(super) given: HashMap<&'s str, Vec<Given>>,
    /// What the file says a type is, the first one of a name.
    pub(super) types: HashMap<&'s str, NodeId>,
}

/// A program with the clients that were found in it.
pub(super) struct Clients<'p, 's> {
    program: &'p Program<'s>,
    names: RefCell<HashMap<FileId, Rc<Names<'s>>>>,
    known: RefCell<HashMap<Asked<'s>, Option<Client>>>,
    looks: Cell<usize>,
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
            looks: Cell::new(0),
        }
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
        let tree = &self.program.module(file)?.tree;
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
            // `const [supabase] = useState(...)` gives the first name.
            let target = tree.child(node, target).and_then(|target| {
                match tree.is(target, "array_pattern") {
                    true => tree.children(target).next(),
                    false => Some(target),
                }
            });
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

//! Every value a name gets, for a name that gets more than one: `let client = null;` that a
//! function fills on first use. [`Program::value`] shows no value for such a name.

use super::module::{Binding, Export, Module, Origin, Scoped};
use super::{At, FileId, NodeId, Program, MAX_FOLLOW};

/// Values of one name that are looked at.
const MAX_GIVEN: usize = 20;

impl<'s> Module<'s> {
    /// Keep that `target` gets `value`, also with `??=` and `||=`.
    pub(super) fn give(&mut self, target: NodeId, value: NodeId) {
        let target = self.bare(target);
        if self.tree.is(target, "identifier") {
            if let Some(key) = self.key_of(self.tree.text(target), target) {
                self.given.entry((key, None)).or_default().push(value);
            }
            return;
        }
        let (Some(object), Some(key)) = (
            self.tree.child(target, "object").map(|o| self.bare(o)),
            self.tree.child(target, "property"),
        ) else {
            return;
        };
        let key = self.tree.text(key);
        if self.tree.is(object, "this") {
            self.fields_given.entry(key).or_default().push(value);
        } else if self.tree.is(object, "identifier") {
            if let Some(name) = self.key_of(self.tree.text(object), object) {
                self.given.entry((name, Some(key))).or_default().push(value);
            }
        }
    }

    /// `const [first] = list`
    pub(super) fn take_from(&mut self, scope: NodeId, pattern: NodeId, list: NodeId) {
        if self.tree.is(pattern, "array_pattern") {
            let names: Vec<NodeId> = self.tree.children(pattern).take(MAX_GIVEN).collect();
            for name in names {
                self.take_one(scope, name, list);
            }
        }
    }

    /// `for (const one of list)`
    pub(super) fn take_one(&mut self, scope: NodeId, name: NodeId, list: NodeId) {
        if self.tree.is(name, "identifier") {
            let key = (scope, self.tree.text(name));
            self.out_of.insert(key, list);
        }
    }

    /// Whether `node` holds something: `null` and its like stand for "not made yet".
    fn is_something(&self, node: NodeId) -> bool {
        !matches!(self.tree.kind(node), "null" | "undefined" | "false")
            && self.tree.text(node) != "undefined"
    }
}

impl<'s> Program<'s> {
    /// The file and scope that declare the name at `at`, through imports.
    fn declared(&self, at: At) -> Option<(FileId, Scoped<'s>)> {
        let module = self.module(at.file)?;
        let name = module.tree.text(at.node);
        let mut found = (at.file, module.key_of(name, at.node)?);
        for _ in 0..MAX_FOLLOW {
            let (file, key) = found;
            let Some(Binding::Import { specifier, origin }) = self.module(file)?.bindings.get(&key)
            else {
                return Some(found);
            };
            found = self.behind_export(file, specifier, *origin)?;
        }
        None
    }

    fn behind_export(
        &self,
        from: FileId,
        specifier: &'s str,
        origin: Origin<'s>,
    ) -> Option<(FileId, Scoped<'s>)> {
        let (mut from, mut specifier, mut origin) = (from, specifier, origin);
        for _ in 0..MAX_FOLLOW {
            let file = self.import(from, specifier)?;
            let module = self.module(file)?;
            let name = match origin {
                Origin::Named(name) => name,
                Origin::Default => "default",
                Origin::Namespace | Origin::Require => return None,
            };
            match module.exports.get(name)? {
                Export::Local(local) => {
                    return Some((file, module.key_of(local, module.tree.root())?));
                }
                Export::Node(node) if module.tree.is(*node, "identifier") => {
                    return Some((file, module.key_of(module.tree.text(*node), *node)?));
                }
                Export::Node(_) => return None,
                Export::From {
                    specifier: next,
                    origin: other,
                } => (from, specifier, origin) = (file, next, *other),
            }
        }
        None
    }

    /// The list that the name at `at` is one of: `list` in `for (const one of list)`.
    pub(crate) fn list_of(&self, at: At) -> Option<At> {
        let module = self.module(at.file)?;
        let node = module.bare(at.node);
        let key = module.key_of(module.tree.text(node), node)?;
        let is_name = module.tree.is(node, "identifier");
        let list = module.out_of.get(&key).filter(|_| is_name)?;
        Some(At {
            file: at.file,
            node: *list,
        })
    }

    /// The file whose code declares the name at `at`.
    pub(crate) fn declared_in(&self, at: At) -> Option<FileId> {
        self.declared(at).map(|(file, _)| file)
    }

    /// Every value the code gives to the name, the `object.key` or the `this.key` at `at`.
    pub(crate) fn given(&self, at: At) -> Vec<At> {
        let Some(module) = self.module(at.file) else {
            return Vec::new();
        };
        let node = module.bare(at.node);
        let here = At {
            file: at.file,
            node,
        };
        if module.tree.is(node, "identifier") {
            let Some((file, key)) = self.declared(here) else {
                return Vec::new();
            };
            return self.values(file, key, None);
        }
        let (Some(object), Some(key)) = (
            module.tree.child(node, "object").map(|o| module.bare(o)),
            module.tree.child(node, "property"),
        ) else {
            return Vec::new();
        };
        let key = module.tree.text(key);
        if module.tree.is(object, "this") {
            let of_class = self.class_of(here);
            let written = module.fields_given.get(key).into_iter().flatten();
            return written
                .filter(|v| module.is_something(**v))
                .take(MAX_GIVEN)
                .map(|node| At {
                    file: at.file,
                    node: *node,
                })
                .filter(|v| self.class_of(*v) == of_class)
                .collect();
        }
        let object = At {
            file: at.file,
            node: object,
        };
        match self.declared(object) {
            Some((file, name)) if module.tree.is(object.node, "identifier") => {
                self.values(file, name, Some(key))
            }
            _ => Vec::new(),
        }
    }

    fn values(&self, file: FileId, name: Scoped<'s>, key: Option<&'s str>) -> Vec<At> {
        let Some(module) = self.module(file) else {
            return Vec::new();
        };
        let declared = match module.bindings.get(&name) {
            Some(Binding::Value(node)) if key.is_none() => Some(*node),
            _ => None,
        };
        let written = module.given.get(&(name, key)).into_iter().flatten();
        declared
            .into_iter()
            .chain(written.copied())
            .filter(|v| module.is_something(*v))
            .take(MAX_GIVEN)
            .map(|node| At { file, node })
            .collect()
    }
}

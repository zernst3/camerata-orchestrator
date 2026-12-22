//! Where other files get at what a file gives out: the names they import it under, and the names
//! they have for the whole module with the key it is found under there.

use std::collections::{HashMap, HashSet};

use super::module::{Binding, Export, Origin, Scoped};
use super::{in_parallel, At, FileId, Named, Program};
use crate::client_server::limits::MAX_FOLLOW;

/// What an export stands for in the file that gives it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Given<'s> {
    /// A name of the file.
    Name(FileId, &'s str),
    /// An expression: `export default <expression>`, `module.exports.x = <expression>`.
    Node(At),
}

/// What another file has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reader<'s> {
    /// A name for it.
    Name(Named<'s>),
    /// A name for the module, which holds it under the key.
    Whole(Named<'s>, &'s str),
    /// A `require` or an `import()` that is no declaration, for the module.
    Call(At, &'s str),
}

/// Built once for all files, in one pass over their imports and exports.
#[derive(Debug, Default)]
pub(crate) struct Readers<'s> {
    names: HashMap<Given<'s>, Vec<Named<'s>>>,
    /// The keys a file gives something out under. What `export *` adds is in [`Self::above`].
    keys: HashMap<Given<'s>, Vec<(FileId, &'s str)>>,
    whole: HashMap<FileId, Vec<Named<'s>>>,
    calls: HashMap<FileId, Vec<At>>,
    /// The files that `export * from` a file.
    above: HashMap<FileId, Vec<FileId>>,
}

enum Found<'s> {
    Import(Named<'s>, &'s str, Origin<'s>),
    Export(&'s str, Given<'s>),
    Call(FileId, At),
    Above(FileId),
}

impl<'s> Readers<'s> {
    pub(super) fn read(program: &Program<'s>) -> Self {
        let files: Vec<FileId> = program.files().map(|(file, _)| file).collect();
        let found = in_parallel(&files, |file| found_in(program, *file));
        let mut readers = Readers::default();
        for (file, one) in files
            .iter()
            .zip(found)
            .flat_map(|(f, all)| all.into_iter().map(move |one| (*f, one)))
        {
            match one {
                Found::Export(key, given) => {
                    readers.keys.entry(given).or_default().push((file, key));
                }
                Found::Call(of, call) => readers.calls.entry(of).or_default().push(call),
                Found::Above(of) => readers.above.entry(of).or_default().push(file),
                Found::Import(name, specifier, origin) => {
                    let Some(of) = program.import(file, specifier) else {
                        continue;
                    };
                    let given = match origin {
                        Origin::Named(key) => given(program, of, key),
                        Origin::Default => given(program, of, "default"),
                        Origin::Namespace | Origin::Require => None,
                    };
                    if let Some(given) = given {
                        readers.names.entry(given).or_default().push(name);
                    }
                    let whole = matches!(origin, Origin::Namespace | Origin::Require);
                    if whole {
                        readers.whole.entry(of).or_default().push(name);
                    }
                    // `require` gives what `module.exports` holds.
                    if let (Origin::Require, Some(given)) =
                        (origin, self::given(program, of, "default"))
                    {
                        readers.names.entry(given).or_default().push(name);
                    }
                }
            }
        }
        readers
    }

    /// Who reads `given`. `step` is asked before each file that is looked at.
    pub(crate) fn of(&self, given: Given<'s>, mut step: impl FnMut() -> bool) -> Vec<Reader<'s>> {
        let mut out: Vec<Reader<'s>> = Vec::new();
        let direct = self.names.get(&given).into_iter().flatten();
        out.extend(direct.map(|name| Reader::Name(*name)));
        for (file, key) in self.keys.get(&given).into_iter().flatten() {
            let mut seen: HashSet<FileId> = HashSet::from([*file]);
            let mut open = vec![*file];
            while let Some(at) = open.pop() {
                if !step() {
                    return out;
                }
                let whole = self.whole.get(&at).into_iter().flatten();
                out.extend(whole.map(|name| Reader::Whole(*name, key)));
                let calls = self.calls.get(&at).into_iter().flatten();
                out.extend(calls.map(|call| Reader::Call(*call, key)));
                let above = self.above.get(&at).into_iter().flatten();
                open.extend(above.filter(|f| seen.insert(**f)));
            }
        }
        out
    }
}

fn found_in<'s>(program: &Program<'s>, file: FileId) -> Vec<Found<'s>> {
    let mut found = Vec::new();
    let Some(module) = program.module(file) else {
        return found;
    };
    for (name, binding) in module.bindings() {
        if let Binding::Import { specifier, origin } = binding {
            found.push(Found::Import((file, name), specifier, *origin));
        }
    }
    for (key, export) in &module.exports {
        let given = match export {
            Export::Local(local) => Some(local_name(program, file, local)),
            Export::Node(node) => Some(node_of(program, file, *node)),
            Export::From { specifier, origin } => {
                program.import(file, specifier).and_then(|of| match origin {
                    Origin::Named(key) => given(program, of, key),
                    Origin::Default => given(program, of, "default"),
                    Origin::Namespace | Origin::Require => None,
                })
            }
        };
        if let Some(given) = given {
            found.push(Found::Export(key, given));
        }
    }
    for specifier in &module.star_exports {
        if let Some(of) = program.import(file, specifier) {
            found.push(Found::Above(of));
        }
    }
    for call in &module.calls {
        let Some(specifier) = module.required(*call) else {
            continue;
        };
        // A declaration is among the names.
        if module.is_declared_module(*call) {
            continue;
        }
        if let Some(of) = program.import(file, specifier) {
            found.push(Found::Call(of, At { file, node: *call }));
        }
    }
    found
}

/// What the export `key` of `file` stands for, through the files that hand it on.
fn given<'s>(program: &Program<'s>, file: FileId, key: &'s str) -> Option<Given<'s>> {
    let (mut file, mut key) = (file, key);
    for _ in 0..MAX_FOLLOW {
        let module = program.module(file)?;
        match module.exports.get(key) {
            Some(Export::Local(local)) => match module.binding_of_file(local) {
                // `import { a } from "./a"; export { a };`
                Some(Binding::Import { specifier, origin }) => {
                    let of = program.import(file, specifier);
                    match (of, origin) {
                        (Some(of), Origin::Named(name)) => (file, key) = (of, name),
                        (Some(of), Origin::Default) => (file, key) = (of, "default"),
                        _ => return Some(Given::Name(file, local)),
                    }
                }
                _ => return Some(Given::Name(file, local)),
            },
            Some(Export::Node(node)) => return Some(node_of(program, file, *node)),
            Some(Export::From { specifier, origin }) => {
                let of = program.import(file, specifier)?;
                (file, key) = match origin {
                    Origin::Named(name) => (of, *name),
                    Origin::Default => (of, "default"),
                    Origin::Namespace | Origin::Require => return None,
                };
            }
            None => file = program.star_source(file, key)?,
        }
    }
    None
}

fn local_name<'s>(program: &Program<'s>, file: FileId, local: &'s str) -> Given<'s> {
    // A name that is imported here stands for what the other file gives.
    given_by_name(program, file, local).unwrap_or(Given::Name(file, local))
}

fn given_by_name<'s>(program: &Program<'s>, file: FileId, local: &'s str) -> Option<Given<'s>> {
    let Some(Binding::Import { specifier, origin }) = program.module(file)?.binding_of_file(local)
    else {
        return None;
    };
    let of = program.import(file, specifier)?;
    match origin {
        Origin::Named(name) => given(program, of, name),
        Origin::Default => given(program, of, "default"),
        Origin::Namespace | Origin::Require => None,
    }
}

/// `export default api;` gives out the name, `export default axios.create()` the expression.
fn node_of<'s>(program: &Program<'s>, file: FileId, node: super::tree::NodeId) -> Given<'s> {
    let Some(module) = program.module(file) else {
        return Given::Node(At { file, node });
    };
    let bare = module.bare(node);
    let tree = &module.tree;
    let named = match tree.kind(bare) {
        "identifier" | "shorthand_property_identifier" => Some(bare),
        // `export default function load() {}`.
        kind if kind.ends_with("_declaration") => tree.child(bare, "name"),
        _ => None,
    };
    let local = named
        .map(|n| tree.text(n))
        .filter(|name| module.is_top_level(name, tree.root()));
    match local {
        Some(local) => local_name(program, file, local),
        None => Given::Node(At { file, node: bare }),
    }
}

/// The name as [`super::flow`] knows it.
pub(crate) fn scoped<'s>(
    program: &Program<'s>,
    file: FileId,
    name: Scoped<'s>,
) -> Option<Given<'s>> {
    let module = program.module(file)?;
    (name.0 == module.tree.root()).then_some(Given::Name(file, name.1))
}

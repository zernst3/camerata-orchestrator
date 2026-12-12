//! The stores walker of one file, written once over [`Syntax`]: find each client a table
//! library makes and each store class constructed, follow every use of each, and report what is
//! done to which store as [`Event`]s. [`super::stores`] merges the events of every file.
//!
//! # Following a value
//!
//! A client, or an open store, is followed through the variable that holds it (every use the
//! name table resolves to that declaration), or through a chain on the value itself
//! (`new Pinecone().index("docs").query(...)`). Each use is a method call the table classifies,
//! or anything else: passed to a function, returned, stored on an object, exported or imported
//! by another file. Anything else, and any method the table does not list, makes the store's
//! access not determined with the reason, so a write done out of sight never reads as "read".

use std::collections::{BTreeSet, HashMap};

use tree_sitter::Node;

use super::elsewhere;
use super::names::{shown, shown_module, Bound, Names, Resolved};
use super::store_table::{self, Access, ClientCall, NameArg, StoreCall, StoreLib};
use super::stores::{Event, Key, Place, ReadAt, What};
use super::syntax::{line, position, text, Arg, Member, Syntax};
use crate::ai_app::inventory::{Fact, Reason};
use crate::model_calls::table::SdkLang;

/// The walker's view of one file.
pub(super) struct Walk<'a, 't, S: Syntax> {
    pub path: &'a str,
    pub source: &'t str,
    pub names: &'a Names<'t>,
    pub files: &'a [(String, String)],
    /// The declaration whose stated value is a node, by the value's id.
    by_value: HashMap<usize, usize>,
    pub events: Vec<Event>,
    /// The libraries the file makes a client or a store of.
    pub made: BTreeSet<&'static str>,
    _syntax: std::marker::PhantomData<S>,
}

/// What a call constructs.
enum Made {
    Client(&'static StoreLib),
    /// A store class, or one of its class methods, with the name's position and what the call
    /// does to the store on its own.
    Store(&'static StoreLib, Option<NameArg>, Option<Access>),
}

/// Where a handle's events go: a named store, or the bucket of the client or construction
/// whose store name the code does not settle.
#[derive(Clone)]
struct Target {
    lib: &'static StoreLib,
    key: Key,
    name: Fact<String>,
}

impl<'a, 't, S: Syntax> Walk<'a, 't, S> {
    pub(super) fn new(
        path: &'a str,
        source: &'t str,
        names: &'a Names<'t>,
        files: &'a [(String, String)],
    ) -> Self {
        let by_value = names
            .all()
            .filter_map(|(i, d)| match d.bound {
                Bound::Value(v) => Some((S::inner(v).id(), i)),
                _ => None,
            })
            .collect();
        Walk {
            path,
            source,
            names,
            files,
            by_value,
            events: Vec::new(),
            made: BTreeSet::new(),
            _syntax: std::marker::PhantomData,
        }
    }

    /// Walk every call of the file.
    pub(super) fn run(&mut self, calls: &[Node<'t>]) {
        for call in calls {
            match self.made_by(*call) {
                Some(Made::Client(lib)) => {
                    self.made.insert(lib.library());
                    self.client(*call, lib);
                }
                Some(Made::Store(lib, name, access)) => {
                    self.made.insert(lib.library());
                    let target = self.store_target(*call, lib, name);
                    self.open(*call, &target, access);
                }
                None => {}
            }
        }
    }

    fn place(&self, node: Node<'_>) -> Place {
        let (line, column) = position(node);
        Place {
            file: self.path.to_string(),
            line,
            column,
            scope: S::scope_of(node, self.source),
        }
    }

    fn emit(&mut self, target: &Target, at: Node<'_>, what: What) {
        let place = self.place(at);
        self.events.push(Event {
            key: target.key.clone(),
            library: target.lib.library(),
            name: target.name.clone(),
            at: place,
            what,
        });
    }

    /// What `call` constructs, by the table.
    fn made_by(&self, call: Node<'t>) -> Option<Made> {
        let callee = S::callee(call)?;
        let (module, path) = S::qualified(callee, self.names, self.source)?;
        let (lib, tail) = match S::LANG {
            SdkLang::Ecma => {
                let module = normalize_specifier(&module);
                let lib =
                    store_table::libs(S::LANG).find(|l| l.modules.contains(&module.as_str()))?;
                (lib, path)
            }
            SdkLang::Python => {
                let mut full: Vec<String> = module.split('.').map(str::to_string).collect();
                full.extend(path);
                let joined = full.join(".");
                store_table::libs(S::LANG)
                    .flat_map(|l| l.modules.iter().map(move |m| (l, *m)))
                    .filter(|(_, m)| joined.starts_with(&format!("{m}.")))
                    .max_by_key(|(_, m)| m.len())
                    .map(|(l, m)| {
                        let skip = m.split('.').count();
                        (l, full[skip..].to_vec())
                    })?
            }
        };
        let last = tail.last()?;
        if lib.clients.contains(&last.as_str()) {
            return Some(Made::Client(lib));
        }
        if let Some(class) = lib.classes.iter().find(|c| c.class == last) {
            return Some(Made::Store(lib, class.name, None));
        }
        let [.., class, method] = tail.as_slice() else {
            return None;
        };
        let class = lib.classes.iter().find(|c| c.class == class)?;
        let opener = class.statics.iter().find(|o| o.method == method)?;
        let name = class.name.map(|_| opener.name);
        Some(Made::Store(lib, name, opener.access))
    }

    /// Follow a client made at `call`.
    fn client(&mut self, call: Node<'t>, lib: &'static StoreLib) {
        let bucket = Target {
            lib,
            key: Key::At {
                file: self.path.to_string(),
                line: position(call).0,
                column: position(call).1,
                library: lib.library(),
            },
            name: Fact::not_determined(because(
                "the store is reached through a client whose store name the code does not \
                 settle here",
            )),
        };
        let mut seen = Seen::default();
        match self.holder(call) {
            Holder::Name(decl) => {
                if let Some(reason) = self.reached_elsewhere(decl, "client") {
                    seen.unfollowed.push(reason);
                }
                for use_ in self.names.uses(decl).to_vec() {
                    self.client_use(use_, lib, &bucket, &mut seen);
                }
            }
            Holder::Chain => self.client_use(call, lib, &bucket, &mut seen),
            Holder::Other(at) => seen.unfollowed.push(passed_on("client", at)),
        }
        if !seen.unfollowed.is_empty() {
            for reason in &seen.unfollowed {
                self.emit(&bucket, call, What::Unfollowed(reason.clone()));
            }
            // Whatever is done with the client out of sight may touch every store it opens here.
            for target in seen.named.clone() {
                for reason in &seen.unfollowed {
                    let text = format!("the client that opens it: {reason}");
                    self.emit(&target, call, What::Unfollowed(text));
                }
            }
        } else if !seen.any {
            let target = Target {
                name: Fact::not_determined(because(
                    "no store is opened through this client in the code",
                )),
                ..bucket.clone()
            };
            self.emit(&target, call, What::Open);
        }
    }

    /// One use of a client: a method chain ending in a call the table classifies, or anything
    /// else.
    fn client_use(
        &mut self,
        node: Node<'t>,
        lib: &'static StoreLib,
        bucket: &Target,
        seen: &mut Seen,
    ) {
        let Some((path, call)) = self.method_call(node) else {
            seen.unfollowed.push(passed_on("client", node));
            return;
        };
        match lib.classify_client(&path) {
            ClientCall::Open(opener) => {
                seen.any = true;
                let target = self.named_or(call, lib, opener.name, bucket);
                if matches!(target.key, Key::Named { .. }) {
                    seen.named.push(target.clone());
                }
                self.open(call, &target, opener.access);
            }
            ClientCall::Op(op) => {
                seen.any = true;
                let target = self.named_or(call, lib, op.name, bucket);
                if matches!(target.key, Key::Named { .. }) {
                    seen.named.push(target.clone());
                }
                self.emit(&target, call, What::Open);
                let read_at = self.read_at(call, op.access);
                self.emit(&target, call, What::Access(op.access, read_at));
            }
            ClientCall::Neutral => {}
            ClientCall::Unlisted => seen.unfollowed.push(format!(
                "it calls {} at line {}, a method the inventory does not read",
                shown(&path),
                line(call)
            )),
        }
    }

    /// The target of a store a call opens or names: named when the code states the name, else
    /// the bucket.
    fn named_or(
        &self,
        call: Node<'t>,
        lib: &'static StoreLib,
        arg: NameArg,
        bucket: &Target,
    ) -> Target {
        match self.name_in(call, arg, lib) {
            Fact::Determined { value } => Target {
                lib,
                key: Key::Named {
                    library: lib.library(),
                    name: value.clone(),
                },
                name: Fact::determined(value),
            },
            Fact::NotDetermined { reason } => Target {
                name: Fact::not_determined(reason),
                ..bucket.clone()
            },
        }
    }

    /// The target of a store class constructed at `call`.
    fn store_target(
        &self,
        call: Node<'t>,
        lib: &'static StoreLib,
        name: Option<NameArg>,
    ) -> Target {
        let (l, c) = position(call);
        let own = Target {
            lib,
            key: Key::At {
                file: self.path.to_string(),
                line: l,
                column: c,
                library: lib.library(),
            },
            name: Fact::not_determined(because(
                "the store object is made from another store object passed in, whose name \
                 this entry does not repeat",
            )),
        };
        match name {
            Some(arg) => self.named_or(call, lib, arg, &own),
            None => own,
        }
    }

    /// A store opened at `node` (an opener call or a store class): record it and follow it.
    fn open(&mut self, node: Node<'t>, target: &Target, access: Option<Access>) {
        self.emit(target, node, What::Open);
        if let Some(access) = access {
            let read_at = self.read_at(node, access);
            self.emit(target, node, What::Access(access, read_at));
        }
        self.follow_store(node, target, 0);
    }

    /// Follow an open store's value from the node that makes it.
    fn follow_store(&mut self, node: Node<'t>, target: &Target, depth: usize) {
        if depth > 4 {
            self.emit(
                target,
                node,
                What::Unfollowed("the store object is narrowed more than four times".into()),
            );
            return;
        }
        match self.holder(node) {
            Holder::Name(decl) => {
                if let Some(reason) = self.reached_elsewhere(decl, "store object") {
                    self.emit(target, node, What::Unfollowed(reason));
                }
                for use_ in self.names.uses(decl).to_vec() {
                    self.store_use(use_, target, depth);
                }
            }
            Holder::Chain => self.store_use(node, target, depth),
            Holder::Other(at) => self.emit(
                target,
                node,
                What::Unfollowed(passed_on("store object", at)),
            ),
        }
    }

    fn store_use(&mut self, node: Node<'t>, target: &Target, depth: usize) {
        let Some((path, call)) = self.method_call(node) else {
            self.emit(
                target,
                node,
                What::Unfollowed(passed_on("store object", node)),
            );
            return;
        };
        match target.lib.methods.classify(&path) {
            StoreCall::Access(access) => {
                let read_at = self.read_at(call, access);
                self.emit(target, call, What::Access(access, read_at));
            }
            StoreCall::Neutral => {}
            StoreCall::Narrow => self.follow_store(call, target, depth + 1),
            StoreCall::Retriever => {
                let read_at = self.read_at(call, Access::Read);
                self.emit(target, call, What::Access(Access::Read, read_at));
                self.follow_retriever(call, target);
            }
            StoreCall::Unlisted => self.emit(
                target,
                call,
                What::Unfollowed(format!(
                    "the code calls {} on it at line {}, a method the inventory does not read",
                    shown(&path),
                    line(call)
                )),
            ),
        }
    }

    /// Follow a retriever over a store: it reads, and its `add_documents` writes.
    fn follow_retriever(&mut self, node: Node<'t>, target: &Target) {
        let uses = match self.holder(node) {
            Holder::Name(decl) => {
                if let Some(reason) = self.reached_elsewhere(decl, "retriever") {
                    self.emit(target, node, What::Unfollowed(reason));
                }
                self.names.uses(decl).to_vec()
            }
            Holder::Chain => vec![node],
            Holder::Other(_) => Vec::new(),
        };
        for use_ in uses {
            if let Some((path, call)) = self.method_call(use_) {
                if store_table::RETRIEVER_WRITES.contains(&path.as_str()) {
                    self.emit(target, call, What::Access(Access::Write, None));
                }
            }
        }
    }

    /// Where a read happens, for linking it to the model calls of the same function.
    fn read_at(&self, call: Node<'t>, access: Access) -> Option<ReadAt> {
        (access == Access::Read).then(|| ReadAt {
            file: self.path.to_string(),
            function: S::function_around(call),
        })
    }

    /// The method path and call a use starts: `x.a.b(...)` from `x` is (`a.b`, the call).
    fn method_call(&self, node: Node<'t>) -> Option<(String, Node<'t>)> {
        let mut segments = Vec::new();
        let mut current = node;
        while let Some((member, prop)) = S::member_of(current, self.source) {
            segments.push(prop.to_string());
            if let Some(call) = S::call_of(member) {
                return Some((segments.join("."), call));
            }
            current = member;
        }
        None
    }

    /// Who holds the value a node makes.
    fn holder(&self, node: Node<'t>) -> Holder<'t> {
        if let Some(decl) = self.by_value.get(&S::inner(node).id()) {
            return Holder::Name(*decl);
        }
        if S::member_of(node, self.source).is_some() {
            return Holder::Chain;
        }
        Holder::Other(S::outer(node))
    }

    /// Why a value held by `decl` may be used in another file, when it may.
    fn reached_elsewhere(&self, decl: usize, what: &str) -> Option<String> {
        let d = self.names.decl(decl);
        if d.exported {
            return Some(format!(
                "the {what} is exported as {}, and other files are not followed",
                shown(&d.name)
            ));
        }
        let top_level = S::function_around(d.at).is_none();
        if top_level && S::LANG == SdkLang::Python {
            if let Some(other) = elsewhere::importer(self.files, self.path, &d.name) {
                return Some(format!(
                    "the {what} {} is imported by {other}, which is not followed",
                    shown(&d.name)
                ));
            }
        }
        None
    }

    /// A store's name in a call's arguments.
    fn name_in(&self, call: Node<'t>, arg: NameArg, lib: &StoreLib) -> Fact<String> {
        let what = store_word(lib);
        let args = S::args(call, self.source);
        let splat = args.iter().any(|a| matches!(a, Arg::Splat));
        if let Some(position) = arg.position {
            let positional: Vec<Node<'t>> = args
                .iter()
                .filter_map(|a| match a {
                    Arg::Positional(n) => Some(*n),
                    _ => None,
                })
                .collect();
            if let Some(node) = positional.get(position) {
                if !S::is_object(*node) {
                    return self.value_name(*node, &what);
                }
            }
        }
        // An argument held in a name the code does not settle may be the options: when no
        // argument states the key, that one makes the name not determined.
        let mut unsettled: Option<Fact<String>> = None;
        for a in &args {
            match a {
                Arg::Keyword(k, v) if arg.keys.contains(k) => return self.value_name(*v, &what),
                Arg::Positional(object) if S::LANG == SdkLang::Ecma && !arg.keys.is_empty() => {
                    match self.key_in_object(*object, arg.keys, &what, 0) {
                        Some(KeyRead::Found(found)) => return found,
                        Some(KeyRead::Unsettled(fact)) => {
                            unsettled.get_or_insert(fact);
                        }
                        None => {}
                    }
                }
                _ => {}
            }
        }
        if let Some(fact) = unsettled {
            return fact;
        }
        if splat {
            return Fact::not_determined(because(format!(
                "the call's arguments are built elsewhere, so {what} is not determined"
            )));
        }
        Fact::not_determined(because(format!("the call does not state {what}")))
    }

    /// A key's value in an object argument (or a same-file object a name holds): found, or
    /// possibly there but in a part the code does not settle, or not there.
    fn key_in_object(
        &self,
        node: Node<'t>,
        keys: &[&str],
        what: &str,
        hops: usize,
    ) -> Option<KeyRead> {
        let node = S::inner(node);
        if S::is_identifier(node) && hops < 4 {
            if let Resolved::One(decl) = self
                .names
                .resolve(text(node, self.source), node.start_byte())
            {
                if let Bound::Value(value) = self.names.decl(decl).bound {
                    return self.key_in_object(value, keys, what, hops + 1);
                }
            }
            return Some(KeyRead::Unsettled(Fact::not_determined(because(format!(
                "the options are held in {}, which the code does not settle, so {what} is not \
                 determined",
                shown(text(node, self.source))
            )))));
        }
        if !S::is_object(node) {
            return None;
        }
        let mut unsettled = None;
        for member in S::members(node, self.source).into_iter().rev() {
            match member {
                Member::Pair { key, value, .. } if keys.contains(&key) => {
                    return Some(KeyRead::Found(self.value_name(value, what)));
                }
                Member::Pair { key, value, .. } => {
                    // A nested key (`pineconeConfig.indexName`): look inside this member.
                    let inner: Vec<&str> = keys
                        .iter()
                        .filter_map(|k| k.strip_prefix(key).and_then(|r| r.strip_prefix('.')))
                        .collect();
                    if !inner.is_empty() {
                        match self.key_in_object(value, &inner, what, hops + 1) {
                            Some(KeyRead::Found(found)) => return Some(KeyRead::Found(found)),
                            Some(read) => unsettled = unsettled.or(Some(read)),
                            None => {}
                        }
                    }
                }
                Member::Spread(_) | Member::Other(_) => {
                    unsettled = unsettled.or(Some(KeyRead::Unsettled(Fact::not_determined(
                        because(format!(
                            "the options are partly built elsewhere, so {what} is not determined"
                        )),
                    ))));
                }
            }
        }
        unsettled
    }

    /// A name from a value node: a literal, or a same-file name holding one.
    fn value_name(&self, node: Node<'t>, what: &str) -> Fact<String> {
        value_name::<S>(self.names, self.source, node, what, 0)
    }
}

/// A store or tool name from a value node: a string literal (bounded and never a secret), or a
/// same-file name that holds one. `what` names the position in the reasons.
pub(super) fn value_name<S: Syntax>(
    names: &Names<'_>,
    source: &str,
    node: Node<'_>,
    what: &str,
    hops: usize,
) -> Fact<String> {
    let node = S::inner(node);
    if let Some(literal) = S::string(node, source) {
        return match super::names::refusal(&literal, what) {
            Some(reason) => Fact::not_determined(because(reason)),
            None => Fact::determined(literal),
        };
    }
    if S::is_identifier(node) {
        let name = text(node, source);
        return match names.resolve(name, node.start_byte()) {
            Resolved::One(decl) => match &names.decl(decl).bound {
                Bound::Value(value) if hops < 8 => {
                    value_name::<S>(names, source, *value, what, hops + 1)
                }
                Bound::Param => Fact::not_determined(because(format!(
                    "{what} is the parameter {}, set by the caller",
                    shown(name)
                ))),
                Bound::Import { module, .. } => Fact::not_determined(because(format!(
                    "{what} is {}, imported from {}, and imports are not followed",
                    shown(name),
                    shown_module(module)
                ))),
                _ => Fact::not_determined(because(format!(
                    "{what} is {}, which the code does not settle",
                    shown(name)
                ))),
            },
            Resolved::Several => Fact::not_determined(because(format!(
                "{what} is {}, which is assigned more than once",
                shown(name)
            ))),
            Resolved::Free => Fact::not_determined(because(format!(
                "{what} is {}, which is not defined in this file",
                shown(name)
            ))),
        };
    }
    Fact::not_determined(because(format!("{what} is computed by the code")))
}

/// What reading a key in an options object found.
enum KeyRead {
    /// The key is there: its value's name (which may itself be not determined).
    Found(Fact<String>),
    /// The key may be in a part the code does not settle.
    Unsettled(Fact<String>),
}

/// What a use of a value reached.
enum Holder<'t> {
    /// A variable: its declaration.
    Name(usize),
    /// A method chain on the value itself.
    Chain,
    /// Anything else, at the node that takes the value.
    Other(Node<'t>),
}

#[derive(Default)]
struct Seen {
    any: bool,
    unfollowed: Vec<String>,
    named: Vec<Target>,
}

fn passed_on(what: &str, at: Node<'_>) -> String {
    format!(
        "the {what} is passed on at line {}, and what is done with it there is not followed",
        line(at)
    )
}

/// "the index name" or "the collection name", by the library.
fn store_word(lib: &StoreLib) -> String {
    if lib.modules.iter().any(|m| m.contains("pinecone")) {
        "the index name".to_string()
    } else {
        "the collection name".to_string()
    }
}

pub(super) fn because(text: impl Into<String>) -> Reason {
    Reason::new(text).unwrap_or_else(|_| Reason::not_extracted())
}

/// A JavaScript import specifier's package: `npm:` and `jsr:` dropped, a version dropped
/// (`npm:chromadb@1` is `chromadb`); a path under a package is kept
/// (`@langchain/community/vectorstores/chroma`).
pub(super) fn normalize_specifier(specifier: &str) -> String {
    let mut s = specifier.trim();
    for prefix in ["npm:", "jsr:"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
        }
    }
    let mut parts = s.split('/');
    let mut out: Vec<String> = Vec::new();
    if let Some(first) = parts.next() {
        if first.starts_with('@') {
            out.push(first.to_string());
            if let Some(second) = parts.next() {
                out.push(second.split('@').next().unwrap_or(second).to_string());
            }
        } else {
            out.push(first.split('@').next().unwrap_or(first).to_string());
        }
    }
    out.extend(parts.map(str::to_string));
    out.join("/")
}

//! The names a file holds a model API host in, for both plain HTTP readers ([`super::http_ecma`],
//! [`super::http_python`]): which writes and reads are of one name, which names hold a provider
//! host and how much work reading the file may take.
//!
//! **Bounded work.** Code can lead a name back to itself (`url = url + "&page=2"`, written once
//! for each option) and one name to many others, so a reader that followed every path would take
//! a time that multiplies with each write. Two things bound it here:
//!
//! - Each name of a scope is one [`Bound`], and each fact about it (its reads, whether it is
//!   written again, whether it holds a host) is worked out once for the file. A reader goes on
//!   from a place once ([`Seen`]), and a second time only when it brings a reason the first
//!   visit did not have.
//! - Every step is counted ([`HostNames::step`]) and the file has a budget that grows with its
//!   size ([`BASE_STEPS`], [`STEPS_PER_NODE`]). A file over it is not followed further, and each
//!   host left is listed with that as its reason: never dropped and never settled.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use camerata_ai_detect::provider_host_of;
use tree_sitter::Node;

use super::http::Unsettled;
use super::resolve::MAX_CONSTANT_HOPS;
use crate::extract::ecma_walk::text;

/// The steps every file may take, whatever its size.
pub(super) const BASE_STEPS: usize = 20_000;
/// The steps a file may take on top for each node of its syntax tree.
pub(super) const STEPS_PER_NODE: usize = 16;

/// What a language's syntax tells [`HostNames`].
pub(super) trait Syntax {
    /// Whether `node` is a scope that can hold a name of its own (a function, a Python class).
    fn is_scope(node: Node<'_>) -> bool;
    /// The names the scope `node` hides from the scopes around it for the code inside it.
    fn hides(node: Node<'_>, source: &str) -> HashSet<String>;
    /// A URL expression's text as the provider table reads it, and whether it has any text.
    fn url_text(node: Node<'_>, source: &str) -> (String, bool);
    /// The parts of a URL expression whose own value can be the URL's: branches, operands,
    /// arguments of a URL builder.
    fn parts<'t>(node: Node<'t>, source: &str) -> Vec<Node<'t>>;
}

/// A write that gives a name its value: `const NAME = value`, `NAME = value`.
pub(super) struct Write<'t> {
    pub(super) name: Node<'t>,
    pub(super) value: Option<Node<'t>>,
}

/// One name of one scope.
struct Bound<'t> {
    values: Vec<Node<'t>>,
    reads: Vec<Node<'t>>,
    /// The file writes the name more than once.
    rewritten: bool,
    /// One of its values names a provider host, itself or through other names.
    names_host: bool,
}

/// A name of a scope, as [`HostNames`] holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct NameId(usize);

/// The names of one file.
pub(super) struct HostNames<'r, 't, S> {
    source: &'r str,
    bound: Vec<Bound<'t>>,
    /// Each name, then the scope that holds it (`None` for the file's own).
    by_name: HashMap<&'r str, HashMap<Option<usize>, NameId>>,
    hidden: RefCell<HashMap<usize, HashSet<String>>>,
    replaceable: RefCell<HashMap<usize, bool>>,
    steps: Cell<usize>,
    budget: usize,
    syntax: std::marker::PhantomData<S>,
}

impl<'r, 't, S: Syntax> HostNames<'r, 't, S> {
    /// The names `writes` give a value, with the `reads` of each. `size` is the file's number of
    /// syntax nodes.
    pub(super) fn new(
        source: &'r str,
        size: usize,
        writes: Vec<Write<'t>>,
        reads: impl Iterator<Item = Node<'t>>,
    ) -> Self {
        let mut names = Self {
            source,
            bound: Vec::new(),
            by_name: HashMap::new(),
            hidden: RefCell::default(),
            replaceable: RefCell::default(),
            steps: Cell::new(0),
            budget: BASE_STEPS + size.saturating_mul(STEPS_PER_NODE),
            syntax: std::marker::PhantomData,
        };
        for write in writes {
            let home = enclosing::<S>(write.name).map(|n| n.id());
            let next = NameId(names.bound.len());
            let id = *names
                .by_name
                .entry(text(write.name, source))
                .or_default()
                .entry(home)
                .or_insert(next);
            if id == next {
                names.bound.push(Bound {
                    values: Vec::new(),
                    reads: Vec::new(),
                    rewritten: false,
                    names_host: false,
                });
            }
            names.bound[id.0].values.extend(write.value);
        }
        for read in reads {
            for id in names.at(read) {
                names.bound[id.0].reads.push(read);
            }
        }
        names.find_hosts();
        names
    }

    /// Mark the names the file writes more than once.
    pub(super) fn mark_rewritten(&mut self, rewritten: impl Fn(NameId) -> bool) {
        for (i, bound) in self.bound.iter_mut().enumerate() {
            bound.rewritten = rewritten(NameId(i));
        }
    }

    /// Count `steps` of work.
    pub(super) fn step(&self, steps: usize) {
        self.steps.set(self.steps.get().saturating_add(steps));
    }

    /// The steps taken so far.
    pub(super) fn steps(&self) -> usize {
        self.steps.get()
    }

    /// Whether the file has used up its steps.
    pub(super) fn over_budget(&self) -> bool {
        self.steps.get() > self.budget
    }

    pub(super) fn reads(&self, id: NameId) -> &[Node<'t>] {
        &self.bound[id.0].reads
    }

    /// Why a host that comes through the name is not settled, when the file writes it again.
    pub(super) fn rewritten(&self, id: NameId, name: Node<'_>) -> Option<Unsettled<'r>> {
        self.bound[id.0]
            .rewritten
            .then(|| Unsettled::Rewritten(text(name, self.source)))
    }

    /// The name a write at `name` gives a value.
    pub(super) fn written(&self, name: Node<'_>) -> Option<NameId> {
        let home = enclosing::<S>(name).map(|n| n.id());
        self.by_name
            .get(text(name, self.source))?
            .get(&home)
            .copied()
    }

    /// The names an identifier can stand for where it is: the one its scope holds and the ones
    /// of the scopes around it, up to a scope that hides them.
    pub(super) fn at(&self, node: Node<'_>) -> Vec<NameId> {
        let name = text(node, self.source);
        let Some(homes) = self.by_name.get(name) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut current = node.parent();
        while let Some(scope) = current {
            self.step(1);
            if S::is_scope(scope) {
                out.extend(homes.get(&Some(scope.id())));
                if self.hides(scope, name) {
                    return out;
                }
            }
            current = scope.parent();
        }
        out.extend(homes.get(&None));
        out
    }

    /// Whether `scope` hides the outer `name`, its names read once for the file.
    fn hides(&self, scope: Node<'_>, name: &str) -> bool {
        self.hidden
            .borrow_mut()
            .entry(scope.id())
            .or_insert_with(|| {
                self.step(scope.descendant_count());
                S::hides(scope, self.source)
            })
            .contains(name)
    }

    /// Find the names that hold a provider host: first those whose value names one, then those
    /// whose value reads such a name, as far as a reader follows names.
    fn find_hosts(&mut self) {
        for _ in 0..MAX_CONSTANT_HOPS {
            let found: Vec<bool> = self
                .bound
                .iter()
                .map(|b| b.names_host || b.values.iter().any(|v| self.names_host(*v)))
                .collect();
            let grew = found.iter().filter(|f| **f).count()
                > self.bound.iter().filter(|b| b.names_host).count();
            for (bound, names_host) in self.bound.iter_mut().zip(found) {
                bound.names_host = names_host;
            }
            if !grew {
                return;
            }
        }
    }

    /// Whether a URL expression names a provider host: itself, in one of its parts or through a
    /// name that holds one. A branch of its own that names none is that branch's literal to
    /// report. Over the budget the answer is no, which leaves a host beside it not settled.
    fn names_host(&self, node: Node<'t>) -> bool {
        if self.over_budget() {
            return false;
        }
        let (url, _) = S::url_text(node, self.source);
        self.step(1 + url.len() / 64);
        if provider_host_of(&url).is_some() {
            return true;
        }
        if node.kind() == "identifier" {
            return self.at(node).iter().any(|id| self.bound[id.0].names_host);
        }
        S::parts(node, self.source)
            .into_iter()
            .any(|part| self.names_host(part))
    }

    /// Whether another value can take the place of `from` on the way up to `top`: `replaced`
    /// says it of one parent and the child the value is in, given what tells whether a branch
    /// names a provider host. Worked out once for each `from`.
    pub(super) fn replaceable(
        &self,
        from: Node<'t>,
        top: Node<'t>,
        replaced: impl Fn(Node<'t>, Node<'t>, &dyn Fn(Node<'t>) -> bool) -> bool,
    ) -> bool {
        if let Some(known) = self.replaceable.borrow().get(&from.id()) {
            return *known;
        }
        let mut node = from;
        let mut answer = false;
        while node.id() != top.id() {
            self.step(1);
            let Some(parent) = node.parent() else {
                break;
            };
            if replaced(parent, node, &|branch| self.names_host(branch)) {
                answer = true;
                break;
            }
            node = parent;
        }
        self.replaceable.borrow_mut().insert(from.id(), answer);
        answer
    }
}

/// The scope that holds `node`, or `None` at the top of the file.
pub(super) fn enclosing<S: Syntax>(node: Node<'_>) -> Option<Node<'_>> {
    let mut current = node.parent();
    while let Some(n) = current {
        if S::is_scope(n) {
            return Some(n);
        }
        current = n.parent();
    }
    None
}

/// The places a host has been followed from, so none is gone on from twice.
#[derive(Default)]
pub(super) struct Seen(HashMap<(Place, Option<&'static str>), bool>);

/// A place a host is followed from: a value in the tree, or a name with all its reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Place {
    Value(usize),
    Name(NameId),
}

impl Seen {
    /// Whether to go on from `place`, reached under the options key `key` and with a reason or
    /// not: the first time, and once more when only the second visit brings a reason.
    pub(super) fn is_new(
        &mut self,
        place: Place,
        key: Option<&'static str>,
        unsettled: bool,
    ) -> bool {
        match self.0.insert((place, key), unsettled) {
            None => true,
            Some(had_reason) => {
                if had_reason {
                    self.0.insert((place, key), true);
                }
                unsettled && !had_reason
            }
        }
    }
}

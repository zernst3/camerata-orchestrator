//! Following a place from function to function and from file to file: what it reads or changes,
//! and whether anything on the way asks who is there.
//!
//! Three answers are possible for every step, never two: it is a check, it is no check, or the
//! code does not show it ([`Who::Maybe`], with the reason). A step that cannot be followed is
//! never read as "no check", because that would report correct code, and never dropped, because
//! that would hide a fault.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::data::{self, DataOp, Source};
use super::facts::{self, dep_param, Call, CallKind, Dep, Export, FileFacts, Func, Refusal, Shape};
use super::names::package_name;
use super::words;
use crate::extract::resolver::{directory_of, parse_json_with_comments, EcmaResolver};

/// A function: the file's position in the repository, then the function's in the file.
pub(super) type Id = (usize, usize);

/// Which of a function's parameter slots the caller filled with something that depends on who is
/// signed in, one bit each.
pub(super) type Mask = u64;

/// How sure it is that a value or a step depends on who is asking.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Who {
    No,
    /// Only whether a cookie or a header is there, which anybody can send.
    Weak,
    /// The code does not show it. The reason is a client sentence without its full stop.
    Maybe(Rc<str>),
    Yes,
}

/// Where a call leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Target {
    Func(Id),
    External {
        specifier: String,
        name: String,
    },
    /// The code it should be in is not there.
    Missing {
        name: String,
        from: String,
    },
    Unknown,
}

/// What a call is to this check.
#[derive(Debug, Clone)]
pub(super) enum Class {
    /// Asks who is signed in and hands back the answer.
    Lookup,
    /// Refuses by itself.
    Enforce,
    /// Reads a cookie or a secret header.
    Credential,
    Data(DataOp),
    Follow(Id),
    Maybe(Rc<str>),
    Plain,
}

/// One thing a place reaches with no check on the way.
#[derive(Debug, Clone)]
pub(super) struct Found {
    /// `None`: a step that could not be followed, with the reason in `maybe`.
    pub op: Option<DataOp>,
    pub maybe: Option<Rc<str>>,
    /// The line in the function the question was asked about.
    pub line: usize,
}

/// Steps of one inspection. Far above what a large repository takes; it only keeps a hostile
/// one from running forever, and passing it is said in the report.
const STEP_LIMIT: usize = 3_000_000;
/// Calls inside calls beyond this depth are not followed, and that is said in the report.
const DEPTH_LIMIT: usize = 60;

const TOO_DEEP: &str = "the chain of calls is too long to follow";

/// Packages that take a request and answer it from their own list of addresses.
const ROUTER_PACKAGES: &[&str] = &[
    "@trpc/server",
    "hono",
    "graphql-yoga",
    "@apollo/server",
    "@as-integrations/next",
    "elysia",
    "next-connect",
    "@ts-rest/next",
];

type Memo<T> = RefCell<HashMap<(Id, Mask), T>>;

pub(super) struct World<'a> {
    files: &'a [(String, String)],
    index: HashMap<&'a str, usize>,
    facts: Vec<OnceCell<Option<FileFacts>>>,
    pub(super) resolver: EcmaResolver<'a>,
    /// Package name to its folder, for the packages of the repository itself.
    pub(super) packages: HashMap<String, String>,
    /// Folder to the dependencies its `package.json` lists; `None` when it cannot be read.
    pub(super) manifests: Vec<(String, Option<HashSet<String>>)>,
    steps: Cell<usize>,
    depth: Cell<usize>,
    cut_short: Cell<usize>,
    open: RefCell<HashSet<(u8, Id, Mask)>>,
    classes: RefCell<HashMap<(Id, usize), Class>>,
    guards: Memo<Who>,
    throws: Memo<Who>,
    lookups: Memo<Who>,
    found: Memo<Vec<Found>>,
}

impl<'a> World<'a> {
    pub(super) fn new(files: &'a [(String, String)]) -> Self {
        let mut packages = HashMap::new();
        let mut manifests = Vec::new();
        for (path, text) in files {
            if !(path == "package.json" || path.ends_with("/package.json"))
                || path.contains("node_modules/")
            {
                continue;
            }
            let dir = directory_of(path).to_string();
            let json = parse_json_with_comments(text);
            if let Some(name) = json.as_ref().and_then(|j| j.get("name")?.as_str()) {
                packages.insert(name.to_string(), dir.clone());
            }
            let deps = json.map(|j| {
                ["dependencies", "devDependencies", "peerDependencies"]
                    .iter()
                    .filter_map(|k| j.get(*k)?.as_object())
                    .flat_map(|o| o.iter())
                    // A dependency on another folder of the repository is code of the repository.
                    .filter(|(_, v)| {
                        !v.as_str().is_some_and(|v| {
                            ["workspace:", "file:", "link:"]
                                .iter()
                                .any(|p| v.starts_with(p))
                        })
                    })
                    .map(|(k, _)| k.clone())
                    .collect()
            });
            manifests.push((dir, deps));
        }
        manifests.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        World {
            files,
            index: files
                .iter()
                .enumerate()
                .map(|(i, (p, _))| (p.as_str(), i))
                .collect(),
            facts: files.iter().map(|_| OnceCell::new()).collect(),
            resolver: EcmaResolver::new(files),
            packages,
            manifests,
            steps: Cell::new(0),
            depth: Cell::new(0),
            cut_short: Cell::new(0),
            open: RefCell::default(),
            classes: RefCell::default(),
            guards: RefCell::default(),
            throws: RefCell::default(),
            lookups: RefCell::default(),
            found: RefCell::default(),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.files.len()
    }
    /// The files a file loads.
    pub(super) fn loads(&self, file: usize) -> Vec<usize> {
        let Some(facts) = self.facts(file) else {
            return Vec::new();
        };
        let mut specifiers: Vec<&str> = facts
            .imports
            .values()
            .map(|(s, _)| s.as_str())
            .chain(facts.namespaces.values().map(String::as_str))
            .chain(facts.stars.iter().map(String::as_str))
            .chain(facts.exports.values().filter_map(|e| match e {
                Export::From { specifier, .. } => Some(specifier.as_str()),
                Export::Local(_) => None,
            }))
            .chain(
                facts
                    .funcs
                    .iter()
                    .flat_map(|f| &f.calls)
                    .filter(|c| c.root() == "import" && c.path.len() == 1)
                    .filter_map(|c| c.strings.first().map(String::as_str)),
            )
            .collect();
        specifiers.sort_unstable();
        specifiers.dedup();
        specifiers
            .into_iter()
            .filter_map(|s| self.resolve(file, s).ok())
            .collect()
    }
    pub(super) fn path(&self, file: usize) -> &'a str {
        &self.files[file].0
    }
    pub(super) fn source(&self, file: usize) -> &'a str {
        &self.files[file].1
    }
    pub(super) fn file(&self, path: &str) -> Option<usize> {
        self.index.get(path).copied()
    }
    pub(super) fn facts(&self, file: usize) -> Option<&FileFacts> {
        self.facts[file]
            .get_or_init(|| facts::read(self.path(file), self.source(file)))
            .as_ref()
    }
    pub(super) fn func(&self, id: Id) -> &Func {
        static EMPTY: std::sync::OnceLock<Func> = std::sync::OnceLock::new();
        self.facts(id.0)
            .and_then(|f| f.funcs.get(id.1))
            .unwrap_or_else(|| EMPTY.get_or_init(Func::default))
    }

    // ── what a call is ──────────────────────────────────────────────────────────────────

    pub(super) fn class(&self, id: Id, index: usize) -> Class {
        if let Some(c) = self.classes.borrow().get(&(id, index)) {
            return c.clone();
        }
        let class = self.classify(id, index);
        self.classes.borrow_mut().insert((id, index), class.clone());
        class
    }

    fn is_credential(call: &Call) -> bool {
        let named = |ignore: &[&str]| {
            call.strings
                .first()
                .is_some_and(|s| ignore.iter().any(|i| s.to_ascii_lowercase().contains(i)))
        };
        if call
            .path
            .iter()
            .any(|p| p == "cookies" || p == "cookieStore")
            && call.last() != "set"
        {
            return !named(&[
                "theme", "locale", "lang", "currency", "consent", "sidebar", "timezone", "layout",
            ]);
        }
        call.last() == "get"
            && call.path.len() > 1
            && call
                .strings
                .first()
                .is_some_and(|s| words::is_credential_header(s))
    }

    fn classify(&self, id: Id, index: usize) -> Class {
        let func = self.func(id);
        let call = &func.calls[index];
        let target = self.target(id, call);
        if call.kind == CallKind::Jsx || call.kind == CallKind::Passed {
            return match target {
                Target::Func(f) if !self.in_browser(f.0) => {
                    let passed_value = call.kind == CallKind::Passed && self.func(f).is_value;
                    if passed_value && !self.func(f).calls.iter().any(|c| !c.inside.is_empty()) {
                        Class::Plain
                    } else {
                        Class::Follow(f)
                    }
                }
                Target::Missing { name, from } if call.kind == CallKind::Jsx => {
                    Class::Maybe(missing(&name, &from))
                }
                _ => Class::Plain,
            };
        }
        if Self::is_credential(call) {
            return Class::Credential;
        }
        let external = match &target {
            Target::External { specifier, .. } => Some(specifier.as_str()),
            _ => None,
        };
        let from_auth = external.is_some_and(words::is_auth_package);
        if !matches!(target, Target::Func(_))
            && words::refuses_by_itself(&call.path, &call.args_text)
        {
            return Class::Enforce;
        }
        if !matches!(target, Target::Func(_)) {
            if let Some(op) = data::read(self, id, index) {
                // A row found by the token in a cookie is how a session is looked up.
                return if self.carries_credential(func, &op.deps) {
                    Class::Lookup
                } else {
                    Class::Data(op)
                };
            }
        }
        if !matches!(target, Target::Func(_))
            && (words::is_lookup_method(&call.path) || call.last() == "timingSafeEqual")
        {
            return Class::Lookup;
        }
        if self.carries_credential(func, &call.arg_deps)
            && !matches!(
                call.root(),
                "console" | "logger" | "log" | "Boolean" | "String"
            )
            && !matches!(
                call.last(),
                "json" | "set" | "startsWith" | "replace" | "split" | "slice" | "trim"
            )
        {
            return Class::Lookup;
        }
        match target {
            Target::Func(f) => {
                if self.is_auth_instance(f) {
                    let name = &self.func(f).name;
                    return if words::is_lookup_export(name) && name != "handlers" {
                        Class::Lookup
                    } else {
                        Class::Plain
                    };
                }
                if self.in_browser(f.0) {
                    Class::Plain
                } else {
                    Class::Follow(f)
                }
            }
            Target::External { specifier, name } => {
                if from_auth {
                    if words::is_lookup_export(&name)
                        && !name.starts_with("NextAuth")
                        && name != "default"
                    {
                        Class::Lookup
                    } else {
                        Class::Plain
                    }
                } else if ROUTER_PACKAGES
                    .iter()
                    .any(|p| specifier == *p || specifier.starts_with(&format!("{p}/")))
                    && call.kind == CallKind::Call
                {
                    Class::Maybe(Rc::from(format!(
                        "it hands the request to `{name}` from `{specifier}`, which answers from its own list of addresses"
                    )))
                } else if words::sounds_like_a_check(&name)
                    && !matches!(package_name(&specifier), "next" | "react" | "zod")
                {
                    Class::Maybe(missing(&name, &specifier))
                } else {
                    Class::Plain
                }
            }
            Target::Missing { name, from } => Class::Maybe(missing(&name, &from)),
            Target::Unknown => {
                let handed_in = call.path.len() > 1
                    && call.on.is_none()
                    && (call.root() == "this" || func.params.iter().any(|p| p.name == call.root()));
                if handed_in && words::sounds_like_a_check(call.last()) {
                    Class::Maybe(Rc::from(format!(
                        "it calls `{}`, which is handed in and could not be followed",
                        call.path.join(".")
                    )))
                } else {
                    Class::Plain
                }
            }
        }
    }

    fn carries_credential(&self, func: &Func, deps: &std::collections::BTreeSet<Dep>) -> bool {
        deps.iter()
            .filter(|d| dep_param(**d).is_none())
            .filter_map(|d| func.calls.get(*d))
            .any(|c| Self::is_credential(c) && (c.path.len() > 1 || c.last() == "cookies"))
    }

    /// `export const { auth, handlers } = NextAuth(...)`: a value made by an auth package.
    pub(super) fn is_auth_instance(&self, id: Id) -> bool {
        let func = self.func(id);
        func.is_value
            && func.calls.iter().any(|c| {
                c.inside.is_empty()
                    && c.kind != CallKind::Passed
                    && matches!(self.target(id, c),
                        Target::External { specifier, .. } if words::is_auth_package(&specifier))
            })
    }

    pub(super) fn in_browser(&self, file: usize) -> bool {
        self.facts(file).is_some_and(|f| f.use_client)
    }

    // ── does it depend on who is asking ─────────────────────────────────────────────────

    /// Run one recursive question once per function and mask, stopping at a cycle.
    fn once<T: Clone>(
        &self,
        kind: u8,
        memo: &Memo<T>,
        id: Id,
        mask: Mask,
        stopped: impl Fn(bool) -> T,
        work: impl FnOnce() -> T,
    ) -> T {
        if let Some(v) = memo.borrow().get(&(id, mask)) {
            return v.clone();
        }
        let steps = self.steps.get() + 1;
        self.steps.set(steps);
        if steps > STEP_LIMIT || self.depth.get() > DEPTH_LIMIT {
            self.cut_short.set(self.cut_short.get() + 1);
            return stopped(true);
        }
        if !self.open.borrow_mut().insert((kind, id, mask)) {
            self.cut_short.set(self.cut_short.get() + 1);
            return stopped(false);
        }
        let before = self.cut_short.get();
        self.depth.set(self.depth.get() + 1);
        let out = work();
        self.depth.set(self.depth.get() - 1);
        self.open.borrow_mut().remove(&(kind, id, mask));
        // An answer that leaned on a cycle or a limit is only right where it was asked.
        if self.cut_short.get() == before || self.depth.get() == 0 {
            memo.borrow_mut().insert((id, mask), out.clone());
        }
        out
    }

    fn stopped(too_deep: bool) -> Who {
        if too_deep {
            Who::Maybe(Rc::from(TOO_DEEP))
        } else {
            Who::No
        }
    }

    fn who(&self, id: Id, deps: &std::collections::BTreeSet<Dep>, mask: Mask) -> Who {
        let mut best = Who::No;
        for &dep in deps {
            if best == Who::Yes {
                break;
            }
            best = best.max(self.who_dep(id, dep, mask));
        }
        best
    }

    fn who_dep(&self, id: Id, dep: Dep, mask: Mask) -> Who {
        if let Some(slot) = dep_param(dep) {
            return if mask & (1 << slot) != 0 {
                Who::Yes
            } else {
                Who::No
            };
        }
        let Some(call) = self.func(id).calls.get(dep) else {
            return Who::No;
        };
        match self.class(id, dep) {
            Class::Lookup | Class::Enforce => Who::Yes,
            Class::Credential => Who::Weak,
            Class::Follow(f) if call.kind != CallKind::Jsx => {
                self.looks_up(f, self.mask_for(id, call, f, mask))
            }
            Class::Data(op) => match self.who(id, &op.deps, mask) {
                Who::Yes => Who::Yes,
                _ => Who::No,
            },
            Class::Maybe(reason) if words::sounds_like_a_check(call.last()) => Who::Maybe(reason),
            _ => Who::No,
        }
    }

    /// The parameter slots of `callee` that `call` fills with something about who is asking.
    fn mask_for(&self, id: Id, call: &Call, callee: Id, mask: Mask) -> Mask {
        let mut out = 0;
        for (i, slot) in self.func(callee).params.iter().enumerate().take(64) {
            let Some(arg) = call.args.get(slot.position) else {
                continue;
            };
            let deps = match (&slot.key, &arg.shape) {
                (Some(key), Shape::Object(pairs)) => match pairs.iter().find(|(k, _)| k == key) {
                    Some((_, a)) => &a.deps,
                    None => continue,
                },
                _ => &arg.deps,
            };
            if !deps.is_empty() && self.who(id, deps, mask) == Who::Yes {
                out |= 1 << i;
            }
        }
        out
    }

    /// Whether what a function gives back depends on who is asking.
    pub(super) fn looks_up(&self, id: Id, mask: Mask) -> Who {
        self.once(0, &self.lookups, id, mask, Self::stopped, || {
            let func = self.func(id);
            let mut best = self.who(id, &func.returns, mask);
            for cond in func.conds.iter().filter(|c| c.refuses.is_some()) {
                best = best.max(self.condition(id, cond, mask));
            }
            let unread = self.unread_check(id, &best);
            best.max(unread)
        })
    }

    fn condition(&self, id: Id, cond: &facts::Cond, mask: Mask) -> Who {
        match self.who(id, &cond.deps, mask) {
            Who::Weak if cond.compares => Who::Yes,
            w => w,
        }
    }

    /// A function that calls itself a check and leans on a package this check does not know.
    fn unread_check(&self, id: Id, so_far: &Who) -> Who {
        let func = self.func(id);
        let name = func.name.rsplit('.').next().unwrap_or(&func.name);
        if *so_far != Who::No || !words::sounds_like_a_check(name) {
            return Who::No;
        }
        let opaque = func.calls.iter().find_map(|c| match self.target(id, c) {
            Target::External { specifier, name }
                if !matches!(
                    package_name(&specifier),
                    "next" | "react" | "zod" | "server-only"
                ) && c.kind == CallKind::Call =>
            {
                Some((name, specifier))
            }
            _ => None,
        });
        match opaque {
            Some((f, s)) => Who::Maybe(Rc::from(format!(
                "it calls `{name}`, which leans on `{f}` from `{s}`, and the code does not show what that looks at"
            ))),
            None => Who::No,
        }
    }

    /// Whether a function turns somebody away before its own work is done.
    pub(super) fn guard(&self, id: Id, mask: Mask) -> Who {
        self.once(1, &self.guards, id, mask, Self::stopped, || {
            self.refuses(id, mask, Refusal::Return)
        })
    }

    /// Whether calling a function stops the caller too.
    fn throws(&self, id: Id, mask: Mask) -> Who {
        self.once(2, &self.throws, id, mask, Self::stopped, || {
            let w = self.refuses(id, mask, Refusal::Throw);
            // A check that answers instead of throwing is only a check when the answer is read,
            // so an unread one is not hidden behind "could not be followed".
            w.clone().max(self.unread_check(id, &w))
        })
    }

    fn refuses(&self, id: Id, mask: Mask, at_least: Refusal) -> Who {
        let func = self.func(id);
        let mut best = Who::No;
        for cond in &func.conds {
            if cond.refuses.is_some_and(|r| r >= at_least) {
                let w = match self.condition(id, cond, mask) {
                    Who::Weak => Who::Maybe(Rc::from(
                        "it only looks at whether a cookie or a header is there, which is no proof of who is asking",
                    )),
                    w => w,
                };
                best = best.max(w);
            }
        }
        for (i, call) in func.calls.iter().enumerate() {
            if best == Who::Yes {
                break;
            }
            if matches!(call.kind, CallKind::Jsx | CallKind::Passed) {
                continue;
            }
            let w = match self.class(id, i) {
                Class::Enforce => Who::Yes,
                Class::Follow(f) => self.throws(f, self.mask_for(id, call, f, mask)),
                // A step nobody can read may be the check.
                Class::Maybe(reason) if call.inside.is_empty() => Who::Maybe(reason),
                Class::Plain
                    if matches!(call.root(), "invariant" | "assert" | "tiny_invariant") =>
                {
                    self.who(id, &call.arg_deps, mask)
                }
                _ => Who::No,
            };
            best = best.max(w);
        }
        best
    }

    /// Whether code handed to `call` only runs for somebody the call has let through:
    /// `withAuth(handler)`, `authedAction.schema(s).action(run)`, `<SignedInOnly>...`.
    fn wraps(&self, id: Id, index: usize, depth: usize) -> Who {
        let call = &self.func(id).calls[index];
        let by_target = match self.class(id, index) {
            Class::Enforce => Who::Yes,
            Class::Follow(f) => self.guard(f, 0),
            Class::Maybe(reason) => Who::Maybe(reason),
            _ => Who::No,
        };
        if by_target == Who::Yes || call.path.len() < 2 || depth > 8 {
            return by_target;
        }
        // The first link of the chain is a constant: `actionClient.use(check)`.
        let Target::Func(root) = self.top_level(id.0, call.root()) else {
            return by_target;
        };
        let func = self.func(root);
        if !func.is_value || root == id {
            return by_target;
        }
        let mut best = by_target.max(self.guard(root, 0));
        for i in 0..func.calls.len() {
            if func.calls[i].kind == CallKind::Call && func.calls[i].inside.is_empty() {
                best = best.max(self.wraps(root, i, depth + 1));
            }
        }
        best
    }

    // ── what is reached with no check ───────────────────────────────────────────────────

    /// Everything a function reads, changes or cannot be followed into with no check on the way.
    pub(super) fn found(&self, id: Id, mask: Mask) -> Vec<Found> {
        self.once(
            3,
            &self.found,
            id,
            mask,
            |too_deep| {
                if too_deep {
                    vec![Found {
                        op: None,
                        maybe: Some(Rc::from(TOO_DEEP)),
                        line: self.func(id).line,
                    }]
                } else {
                    Vec::new()
                }
            },
            || self.find(id, mask),
        )
    }

    fn find(&self, id: Id, mask: Mask) -> Vec<Found> {
        let func = self.func(id);
        let guard = self.guard(id, mask);
        if guard == Who::Yes {
            return Vec::new();
        }
        let mut whole: Option<Rc<str>> = match guard {
            Who::Maybe(r) => Some(r),
            _ => None,
        };
        if func.damaged && whole.is_none() {
            whole = Some(Rc::from("a part of this code could not be read"));
        }
        let mut out: Vec<Found> = Vec::new();
        for (i, call) in func.calls.iter().enumerate() {
            let class = self.class(id, i);
            if matches!(
                class,
                Class::Plain | Class::Lookup | Class::Enforce | Class::Credential
            ) {
                continue;
            }
            let mut around = Who::No;
            for cond in &func.conds {
                if cond.covers.iter().any(|r| r.contains(&call.at)) {
                    around = around.max(self.condition(id, cond, mask));
                }
            }
            for &w in &call.inside {
                around = around.max(self.wraps(id, w, 0));
            }
            if around == Who::Yes {
                continue;
            }
            let mut here = match class {
                Class::Data(op) => match self.who(id, &op.deps, mask) {
                    Who::Yes => continue,
                    w => vec![Found {
                        op: Some(op),
                        maybe: reason(w),
                        line: call.line,
                    }],
                },
                Class::Follow(f) => self
                    .found(f, self.mask_for(id, call, f, mask))
                    .into_iter()
                    .map(|mut found| {
                        if let Some(op) = &mut found.op {
                            if let Source::Handed(client) = op.source.clone() {
                                op.source = data::hand_over(self, id, call, f, client);
                            }
                        }
                        found.line = call.line;
                        found
                    })
                    .collect(),
                Class::Maybe(r) => vec![Found {
                    op: None,
                    maybe: Some(r),
                    line: call.line,
                }],
                _ => continue,
            };
            let doubt = reason(around).or_else(|| whole.clone());
            for f in &mut here {
                if f.maybe.is_none() {
                    f.maybe.clone_from(&doubt);
                }
            }
            out.extend(here);
        }
        dedup(out)
    }

    /// Whether anything reachable from `id` satisfies `test`; for reading the proxy and the
    /// layouts, where the question is only whether a check exists at all.
    pub(super) fn reaches(&self, id: Id, test: &dyn Fn(Id, usize) -> bool) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![id];
        while let Some(f) = stack.pop() {
            if !seen.insert(f) || seen.len() > 400 {
                continue;
            }
            for i in 0..self.func(f).calls.len() {
                if test(f, i) {
                    return true;
                }
                if let Target::Func(next) = self.target(f, &self.func(f).calls[i]) {
                    stack.push(next);
                }
            }
        }
        false
    }

    /// Whether the whole inspection ran into its step limit.
    pub(super) fn gave_up(&self) -> bool {
        self.steps.get() > STEP_LIMIT
    }
}

impl Func {
    /// Whether `name` is taken out of the module that `import` loads.
    pub(super) fn imported_names(&self, import: &Call, name: &str) -> bool {
        self.dynamic_names
            .iter()
            .any(|(n, at)| n == name && *at == import.at)
    }
}

/// One entry for each thing found, the first line of each.
fn dedup(found: Vec<Found>) -> Vec<Found> {
    let mut seen = HashSet::new();
    found
        .into_iter()
        .filter(|f| {
            seen.insert((
                f.line,
                f.op.as_ref()
                    .map(|o| (o.op, o.table.clone(), o.source.clone())),
                f.maybe.clone(),
            ))
        })
        .collect()
}

fn reason(who: Who) -> Option<Rc<str>> {
    match who {
        Who::Maybe(r) => Some(r),
        Who::Weak => Some(Rc::from(
            "it only looks at whether a cookie or a header is there, which is no proof of who is asking",
        )),
        _ => None,
    }
}

fn missing(name: &str, from: &str) -> Rc<str> {
    Rc::from(format!(
        "it calls `{name}` from `{from}`, and that code is not in what was inspected"
    ))
}

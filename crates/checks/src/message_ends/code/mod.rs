//! What every reader asks of the code: which text a name is, also through constants and helper
//! functions, who made a value, and every place a value goes.

mod anew;
pub(super) mod behind;
mod handed;
mod loops;
mod makers;
mod names;
mod prototypes;
mod stored;
mod uses;
pub(super) mod written;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::constants::Climbed;
use super::fields::Body;
use super::form::{End, Gap, OtherEnd, Road, Side};
use super::pattern::{Pattern, Piece};
use super::reach::Elsewhere;
use crate::client_server::app::flow::{self, Act, Reach, Start};
use crate::client_server::app::request::member_call;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::{is_function, Module};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{given, Given, ParamRef, Piece as TextPiece, Reader, Text};
use crate::client_server::Place;
use crate::ends_shared::{called, CallsByFunction};
use crate::model_calls::normalize_specifier;

/// Helper functions followed from a call of the library to the code that writes the name.
const MAX_HELPERS: usize = 3;
/// Names found for one place. Past them it counts as built at run time.
const MAX_NAMES: usize = 200;
/// Steps one walk may take. Past them the value counts as handed to code that isn't followed.
const MAX_STEPS: usize = 50_000;
/// Functions and lists followed for what is sent.
const MAX_DEPTH: usize = 6;

/// A name as the code writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Written {
    pub(super) pattern: Pattern,
    /// The call of a helper function that gives the name, when it is not written in place.
    pub(super) by: Option<By>,
    /// The texts, the keys and the expressions in the code that it was read from.
    pub(super) from: Vec<At>,
    /// What stands beside the name in the table it was read from: `show` in `{ paid: show }`.
    pub(super) beside: Option<At>,
}

/// A call of a helper function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct By {
    pub(super) call: At,
    /// Whether the code shows that this call, and each one on the way, runs that very helper.
    /// `bus.on(name)` may run any method `on` when nothing shows what `bus` is.
    pub(super) sure: bool,
}

/// The helper that gives an object and the one that gives a name in it, the name's first.
pub(super) fn both(name: Option<By>, object: Option<By>) -> Option<By> {
    match (name, object) {
        (Some(name), Some(object)) => Some(By {
            call: name.call,
            sure: name.sure && object.sure,
        }),
        (name, object) => name.or(object),
    }
}

impl Written {
    pub(super) fn open() -> Self {
        Written::of(Pattern::open())
    }

    /// A name that the reader knows, and that stands nowhere in the code.
    pub(super) fn of(pattern: Pattern) -> Self {
        Written {
            pattern,
            by: None,
            from: Vec::new(),
            beside: None,
        }
    }
}

/// Who made a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Maker<'s> {
    /// A package: its name and what of it was called.
    Package(String, Vec<&'s str>),
    /// The code shows it, and it is no package.
    Other,
    /// It is imported from a file or a package of our own that this repository doesn't hold.
    Hidden,
    NotShown,
}

impl Maker<'_> {
    /// Whether the code leaves open what the value is.
    pub(super) fn is_open(&self) -> bool {
        matches!(self, Maker::Hidden | Maker::NotShown)
    }
}

/// One thing that is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    /// An object, and the call of a helper function that gives it.
    Object(At, Option<By>),
    /// Any other expression that the code shows.
    Code(At, Option<By>),
    NotShown,
}

/// One use of something that has a name.
pub(super) struct Used<'s> {
    pub(super) path: Vec<&'s str>,
    pub(super) act: Act,
    pub(super) names: Vec<Written>,
}

/// One way a function is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Run {
    Called(At),
    /// It is an argument of this call.
    Handed(At),
    NotShown,
}

/// The channels a call may be on, by the place that makes them.
#[derive(Debug, Default)]
pub(super) struct Channels {
    made: Vec<(At, Vec<Written>)>,
}

impl Channels {
    pub(super) fn add(&mut self, made: At, names: &[Written]) {
        self.made.push((made, names.to_vec()));
    }

    /// The channels of something at `call` that the call `by` gives. When several are handed to
    /// one function or class, only its callers know which message goes on which, so it is open.
    pub(super) fn of(&self, code: &Code<'_, '_>, call: At, by: Option<By>) -> Vec<Pattern> {
        let all = self.made.iter();
        let mut found: Vec<Vec<Pattern>> = all
            .map(|(made, names)| code.paired(*made, names, call, by))
            .collect();
        found.sort();
        found.dedup();
        match found.pop() {
            Some(only) if found.is_empty() => only,
            _ => vec![Pattern::open()],
        }
    }
}

/// The calls of a function, and whether those are all.
struct Callers {
    calls: Vec<By>,
    complete: bool,
    /// Whether the function goes to code that isn't followed, which may run it.
    is_handed_on: bool,
}

/// A `package.json`.
#[derive(Debug)]
pub(super) struct Package {
    /// The folder it stands in, with a `/` at the end, or nothing.
    pub(super) folder: String,
    pub(super) content: serde_json::Value,
}

impl Package {
    fn version_of(&self, package: &str) -> Option<&str> {
        let kinds = ["dependencies", "devDependencies", "peerDependencies"];
        let mut all = kinds.iter().filter_map(|kind| self.content.get(kind));
        all.find_map(|of| of.get(package)?.as_str())
    }
}

/// One repository.
pub(super) struct Code<'p, 's> {
    pub(super) program: &'p Program<'s>,
    pub(super) repo: &'p str,
    /// The names of the packages that the inspected repositories make themselves.
    own: &'p HashSet<String>,
    pub(super) elsewhere: Elsewhere<'s>,
    callers: RefCell<HashMap<At, Rc<Callers>>>,
    calls_of: CallsByFunction,
    /// The texts, keys and expressions that an end or a channel was read from.
    read: RefCell<HashSet<At>>,
    pub(super) only_logged: Climbed,
    pub(super) in_types: Climbed,
    /// The interfaces and type names by their name. Built on first use.
    types: OnceCell<HashMap<&'s str, Vec<At>>>,
    /// The tags of the React components, by their function. Built on first use.
    tags: OnceCell<HashMap<At, Vec<At>>>,
    /// The contexts of React. Built on first use.
    contexts: OnceCell<handed::Contexts<'s>>,
    packages: &'p [Package],
    /// What was put away and is looked at now. A message that isn't sent may be put there again.
    storing: RefCell<Vec<At>>,
    /// The fields of a class that something else than the class uses, by file and name.
    reached: RefCell<HashMap<(FileId, &'s str, &'s str), bool>>,
    /// Every place of a table of functions, by what makes it.
    tables: RefCell<HashMap<At, Places>>,
    /// The methods that stand on a prototype.
    methods: OnceCell<prototypes::Methods>,
    /// The methods that something sets anew.
    anew: OnceCell<anew::Anew>,
    /// Whether the app gives every list something of its own.
    lists_have_more: OnceCell<bool>,
    /// Whether the repository has a method of its own with this name.
    own_methods: RefCell<HashMap<&'static str, bool>>,
    /// The fields of the documents that a schema describes, by the schema.
    pub(super) described: RefCell<HashMap<At, super::fields::Fields>>,
}

/// Every place of a name. `None` when the code doesn't show them all.
type Places = Option<Vec<(FileId, NodeId)>>;

/// What a function that is given back does with one that its maker got.
#[derive(Clone, Copy)]
enum Runs {
    Nothing,
    /// The one at this place, with the values it gets itself.
    AsItIs(usize),
    Otherwise,
}

/// Functions around a handler, one in the other.
const MAX_WRAPPED: usize = 4;

impl<'p, 's> Code<'p, 's> {
    pub(super) fn new(
        program: &'p Program<'s>,
        repo: &'p str,
        own: &'p HashSet<String>,
        elsewhere: Elsewhere<'s>,
        packages: &'p [Package],
    ) -> Self {
        Code {
            program,
            repo,
            own,
            elsewhere,
            callers: RefCell::default(),
            calls_of: CallsByFunction::default(),
            read: RefCell::default(),
            only_logged: Climbed::default(),
            in_types: Climbed::default(),
            types: OnceCell::new(),
            tags: OnceCell::new(),
            contexts: OnceCell::new(),
            packages,
            storing: RefCell::default(),
            reached: RefCell::default(),
            tables: RefCell::default(),
            methods: OnceCell::new(),
            anew: OnceCell::new(),
            lists_have_more: OnceCell::new(),
            described: RefCell::default(),
            own_methods: RefCell::default(),
        }
    }

    // ── places ───────────────────────────────────────────────────────────────

    /// The lines of a call, from the method on: `.on(...)` of a long chain stands on its own
    /// line.
    pub(super) fn place(&self, at: At) -> Place {
        let mut place = Place::of(self.program, at);
        let method = called(self.program, at)
            .and_then(|c| self.program.module(c.file)?.tree.child(c.node, "property"));
        if let (Some(method), Some(module)) = (method, self.program.module(at.file)) {
            place.line = module.tree.line(method);
        }
        place
    }

    pub(super) fn end(
        &self,
        side: Side,
        road: Road,
        channel: &Pattern,
        name: &Written,
        at: At,
    ) -> End {
        self.mark_read(std::slice::from_ref(name));
        End {
            side,
            road,
            channel: channel.clone(),
            name: name.pattern.clone(),
            other_end: OtherEnd::InTheCode,
            handler: None,
            proven: name.by.is_none_or(|by| by.sure),
            not_shown: None,
            body: Body::NotShown,
            repo: self.repo.to_string(),
            place: self.place(name.by.map_or(at, |by| by.call)),
        }
    }

    /// These names were read as those of an end or of its channel.
    pub(super) fn mark_read(&self, names: &[Written]) {
        let places = names.iter().flat_map(|name| &name.from);
        self.read.borrow_mut().extend(places);
    }

    /// The name of a message was read out of what these calls are given: `send(message)`.
    pub(super) fn mark_message(&self, calls: impl IntoIterator<Item = At>) {
        for call in calls {
            for value in self.arguments(call) {
                let Some(module) = self.program.module(value.file) else {
                    continue;
                };
                let names = module.tree.subtree(value.node);
                let names = names.filter(|node| module.tree.is(*node, "identifier"));
                let names = names.map(|node| At { node, ..value });
                self.read.borrow_mut().extend(names);
            }
        }
    }

    /// Everything in here was read, and is known to send and receive nothing.
    pub(super) fn mark_all_read(&self, at: At) {
        if let Some(module) = self.program.module(at.file) {
            let all = module.tree.subtree(at.node);
            let all = all.map(|node| At {
                file: at.file,
                node,
            });
            self.read.borrow_mut().extend(all);
        }
    }

    pub(super) fn read_texts(&self) -> Vec<At> {
        let read = self.read.borrow();
        let is_text = |at: &&At| matches!(self.program.kind(**at), "string" | "template_string");
        read.iter().filter(is_text).copied().collect()
    }

    pub(super) fn is_read_as_an_end(&self, at: At) -> bool {
        self.read.borrow().contains(&at)
    }

    /// The first number of the version of a package that the nearest `package.json` asks for.
    pub(super) fn version(&self, file: FileId, package: &str) -> Option<u32> {
        let path = self.program.path(file);
        let above = self.packages.iter().filter(|p| path.starts_with(&p.folder));
        let mut above: Vec<&Package> = above.collect();
        above.sort_by_key(|p| std::cmp::Reverse(p.folder.len()));
        let wanted = above.into_iter().find_map(|p| p.version_of(package))?;
        let number = wanted.trim_start_matches(|c: char| !c.is_ascii_digit());
        let end = number.find(|c: char| !c.is_ascii_digit());
        number[..end.unwrap_or(number.len())].parse().ok()
    }

    /// Something that may hold any name of the road.
    pub(super) fn gap(&self, side: Option<Side>, road: Road, at: At, why: &str) -> Gap {
        Gap {
            repo: self.repo.to_string(),
            place: self.place(at),
            why: why.to_string(),
            side,
            road: Some(road.name),
            channel: Pattern::any(),
            name: Pattern::any(),
            is_channel_in_text: false,
            is_built: false,
        }
    }

    /// Whether code that isn't read names a value.
    pub(super) fn is_named_elsewhere(&self, value: At) -> bool {
        self.elsewhere.reaches(self.program, value).is_some()
    }

    /// What code that isn't read may do with a connection, a client or a channel it can name.
    pub(super) fn gap_elsewhere(&self, side: Option<Side>, road: Road, value: At) -> Option<Gap> {
        let mention = match road.name.starts_with("Web sockets") {
            true => self.elsewhere.reaches_web_socket(self.program, value)?,
            false => self.elsewhere.reaches_connection(self.program, value)?,
        };
        let why = "code that is not read may use this connection";
        Some(Gap {
            repo: mention.repo,
            place: mention.place,
            ..self.gap(side, road, value, why)
        })
    }

    // ── calls ────────────────────────────────────────────────────────────────

    /// Every call and every `new`.
    pub(super) fn calls(&self) -> impl Iterator<Item = At> + use<'_, 'p, 's> {
        self.program.files().flat_map(|(file, module)| {
            let calls = module.calls.iter();
            calls.map(move |node| At { file, node: *node })
        })
    }

    /// The object and the method of a call `object.method(...)`.
    pub(super) fn method(&self, call: At) -> Option<(At, &'s str)> {
        member_call(self.program, call)
    }

    pub(super) fn arguments(&self, call: At) -> Vec<At> {
        let Some(module) = self.program.module(call.file) else {
            return Vec::new();
        };
        let nodes = module.arguments(call.node).into_iter();
        nodes
            .map(|node| At {
                file: call.file,
                node,
            })
            .collect()
    }

    /// The argument at `index`, or `None` when it isn't given or a spread stands before it.
    pub(super) fn argument(&self, call: At, index: usize) -> Option<At> {
        let arguments = self.arguments(call);
        let is_spread = |at: &At| self.program.kind(*at) == "spread_element";
        let found = arguments.get(index).copied()?;
        (!arguments[..=index].iter().any(is_spread)).then_some(found)
    }

    /// The function an expression stands for, with `x.bind(this)` read as `x`.
    pub(super) fn function(&self, at: At) -> Option<At> {
        self.handler_of(at, MAX_WRAPPED)
            .map(|(function, _)| function)
    }

    /// How many values of its own a handler gets before those of the message:
    /// `onJoin.bind(null, socket)` has one. `None` when nobody can count them.
    pub(super) fn bound(&self, at: At) -> Option<usize> {
        self.handler_of(at, MAX_WRAPPED).map(|(_, own)| own)
    }

    fn handler_of(&self, at: At, left: usize) -> Option<(At, usize)> {
        let left = left.checked_sub(1)?;
        let Value::Code(found) = self.program.value(at) else {
            return None;
        };
        if is_function(self.program.kind(found)) {
            return Some((found, 0));
        }
        if let Some((of, "bind")) = self.method(found) {
            let given = self.arguments(found);
            let is_spread = |at: &At| self.program.kind(*at) == "spread_element";
            if given.iter().any(is_spread) {
                return None;
            }
            let (function, own) = self.handler_of(of, left)?;
            return Some((function, own + given.len().saturating_sub(1)));
        }
        if self.program.kind(found) != "call_expression" {
            return None;
        }
        // `onJoin(io, socket)` gives the handler back.
        let maker = self.program.callee(found)?;
        let given_back = self.program.returns(maker);
        let [only] = given_back.as_slice() else {
            return None;
        };
        let Value::Code(made) = self.program.value(*only) else {
            return None;
        };
        if !is_function(self.program.kind(made)) || made == maker {
            return None;
        }
        match self.runs_what_it_got(maker, made) {
            Runs::Nothing => Some((made, 0)),
            Runs::AsItIs(index) => self.handler_of(self.argument(found, index)?, left),
            Runs::Otherwise => None,
        }
    }

    /// Whether the function `made` that `maker` gives back runs one that `maker` got:
    /// `(run) => (...args) => run(...args)`.
    fn runs_what_it_got(&self, maker: At, made: At) -> Runs {
        let Some(module) = self
            .program
            .module(maker.file)
            .filter(|_| maker.file == made.file)
        else {
            return Runs::Otherwise;
        };
        let tree = &module.tree;
        let names = |function: NodeId| -> Vec<&str> {
            let all = tree.child(function, "parameters");
            let one = tree.child(function, "parameter");
            let all = all
                .into_iter()
                .flat_map(|all| tree.children(all))
                .chain(one);
            let all = all.filter(|node| !tree.is(*node, "comment"));
            all.map(|node| tree.text(tree.child(node, "pattern").unwrap_or(node)))
                .collect()
        };
        let (outer, inner) = (names(maker.node), names(made.node));
        let mut found = Runs::Nothing;
        for node in tree.subtree(made.node) {
            if !tree.is(node, "identifier") {
                continue;
            }
            let Some(index) = outer.iter().position(|name| *name == tree.text(node)) else {
                continue;
            };
            let (mut called, mut up) = (node, tree.parent(node));
            let method = tree.child(up, "property").map_or("", |p| tree.text(p));
            if tree.child(up, "object") == Some(node) && matches!(method, "apply" | "call") {
                (called, up) = (up, tree.parent(up));
            }
            if tree.child(up, "function") != Some(called) {
                continue;
            }
            let given = tree.child(up, "arguments");
            let given = given.into_iter().flat_map(|all| tree.children(all));
            let given: Vec<&str> = given.map(|node| tree.text(node)).collect();
            let given = match method {
                "apply" | "call" if called != node => given.get(1..).unwrap_or_default(),
                _ => &given[..],
            };
            let is_same = match (method, inner.as_slice(), given) {
                ("apply", [rest], [all]) => rest.strip_prefix("...") == Some(all),
                _ => inner == given,
            };
            found = match (found, is_same) {
                (Runs::Nothing, true) => Runs::AsItIs(index),
                _ => return Runs::Otherwise,
            };
            if changes_one(module, made.node, &inner, up) {
                return Runs::Otherwise;
            }
        }
        found
    }

    /// The object and the key of `object.key`.
    pub(super) fn member(&self, at: At) -> Option<(At, &'s str)> {
        let module = self.program.module(at.file)?;
        let node = module.bare(at.node);
        if !module.tree.is(node, "member_expression") {
            return None;
        }
        let object = module.tree.child(node, "object")?;
        let key = module.tree.child(node, "property")?;
        Some((
            At {
                file: at.file,
                node: object,
            },
            module.tree.text(key),
        ))
    }

    /// The last name of an expression: `socket` of `this.store.socket`, `getSocket` of
    /// `app.getSocket()`.
    pub(super) fn last_name(&self, at: At) -> Option<&'s str> {
        let module = self.program.module(at.file)?;
        let mut node = module.bare(at.node);
        while module.tree.is(node, "call_expression") {
            node = module.bare(module.tree.child(node, "function")?);
        }
        match module.tree.kind(node) {
            "identifier" => Some(module.tree.text(node)),
            "member_expression" => Some(module.tree.text(module.tree.child(node, "property")?)),
            _ => None,
        }
    }

    /// Whether nothing in the file gives the name its value: another script does.
    pub(super) fn is_global(&self, at: At) -> bool {
        matches!(self.program.value(at), Value::Global(_))
    }

    /// The functions an expression may stand for, each with the call that gives it to a helper.
    pub(super) fn functions(&self, at: At) -> Vec<(Option<By>, Option<At>)> {
        let Value::Param(file, param) = self.program.value(at) else {
            return vec![(None, self.function(at).map(|_| at))];
        };
        let param = ParamRef::new(file, &param);
        let callers = self.callers(param.function);
        let mut found = Vec::new();
        if !callers.complete {
            found.push((None, None));
        }
        for by in &callers.calls {
            let function = match given(self.program, &param, &self.arguments(by.call)) {
                // What it has of its own stands there.
                Given::Code(at) => self.function(at).map(|_| at),
                _ => None,
            };
            found.push((Some(*by), function));
        }
        found
    }

    /// Whether any file loads a package whose name `wanted` takes.
    pub(super) fn uses_package(&self, wanted: impl Fn(&str) -> bool) -> bool {
        self.program
            .files()
            .flat_map(|(_, module)| module.specifiers())
            .any(|s| wanted(&normalize_specifier(s)))
    }

    /// Whether an import leads to code of our own that this repository doesn't hold.
    pub(super) fn has_hidden_imports(&self) -> bool {
        self.program
            .files()
            .flat_map(|(_, module)| module.specifiers())
            .any(|s| self.is_hidden(s))
    }

    /// A package of another inspected repository, a file that is missing (generated, or not
    /// given), or a short name for a folder that no setting explains.
    pub(super) fn is_hidden(&self, package: &str) -> bool {
        const SHORT: &[&str] = &[".", "/", "~", "#", "$", "@/"];
        let is_own = |own: &String| {
            let rest = package.strip_prefix(own.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        SHORT.iter().any(|start| package.starts_with(start)) || self.own.iter().any(is_own)
    }

    /// The declarations of a type: in the file, or else the only one of the repository.
    pub(super) fn types_called(&self, file: FileId, name: &str) -> Vec<At> {
        let types = self.types.get_or_init(|| {
            let mut found: HashMap<&'s str, Vec<At>> = HashMap::new();
            for (file, module) in self.program.files() {
                let tree = &module.tree;
                for node in tree.subtree(tree.root()) {
                    if matches!(
                        tree.kind(node),
                        "interface_declaration" | "type_alias_declaration"
                    ) {
                        if let Some(name) = tree.child(node, "name") {
                            let all = found.entry(tree.text(name)).or_default();
                            all.push(At { file, node });
                        }
                    }
                }
            }
            found
        });
        let all = types.get(name).map_or(&[][..], Vec::as_slice);
        let here: Vec<At> = all.iter().filter(|at| at.file == file).copied().collect();
        match (here.is_empty(), all) {
            (false, _) => here,
            (true, [only]) => vec![*only],
            _ => Vec::new(),
        }
    }

    /// Where a message goes: the function, wherever it is written.
    pub(super) fn handler(&self, at: At) -> Option<String> {
        let function = self.function(at)?;
        let module = self.program.module(function.file)?;
        let (start, _) = module.tree.span(function.node);
        Some(format!("{}:{start}", self.program.path(function.file)))
    }

    /// Whether the repository has a function or a method of this name.
    pub(super) fn has_its_own(&self, method: &'static str) -> bool {
        let mut own = self.own_methods.borrow_mut();
        *own.entry(method).or_insert_with(|| {
            self.program.files().any(|(_, module)| {
                let (from, to) = module.tree.span(module.tree.root());
                let text = module.tree.between(from, to);
                text.match_indices(method).any(|(at, _)| {
                    let before = text[..at].chars().next_back();
                    let after = text[at + method.len()..].trim_start();
                    // `insertOne(note) {`, `insertOne = `, `insertOne: `
                    let is_called = before == Some('.') && after.starts_with('(');
                    let is_part = |c: char| c.is_alphanumeric() || c == '_';
                    let is_whole = !before.is_some_and(is_part)
                        && !text[at + method.len()..].starts_with(is_part);
                    is_whole && !is_called && after.starts_with(['(', '=', ':', '<'])
                })
            })
        })
    }

    /// The package a call calls, and what of it. A name that no file declares is of no package.
    pub(super) fn called_from(&self, call: At) -> Option<(String, Vec<&'s str>)> {
        let module = self.program.module(call.file)?;
        let node = called_node(module, call.node)?;
        match self.program.value(At {
            file: call.file,
            node,
        }) {
            Value::Outside(outside) => Some((normalize_specifier(outside.specifier), outside.path)),
            Value::Global(path) => Some((String::new(), path)),
            _ => None,
        }
    }
}

/// Whether a function may change one of its own `values` before it hands them on at `runs`:
/// `job.data.trace = id()`, `Object.assign(job.data, more)`, `stamp(job)`.
fn changes_one(module: &Module<'_>, function: NodeId, values: &[&str], runs: NodeId) -> bool {
    let tree = &module.tree;
    let is_log = |called: &str| {
        let words = ["log", "console", "debug", "info", "warn", "trace", "metric"];
        let called = called.to_lowercase();
        words.iter().any(|word| called.contains(word))
    };
    tree.subtree(function).any(|node| {
        if !tree.is(node, "identifier") || !values.contains(&tree.text(node)) {
            return false;
        }
        // `job.data` of `job`
        let (mut whole, mut up) = (node, tree.parent(node));
        while tree.child(up, "object") == Some(whole) {
            (whole, up) = (up, tree.parent(up));
        }
        if tree.is(tree.parent(node), "formal_parameters") || tree.span(node).0 > tree.span(runs).0
        {
            return false;
        }
        match tree.kind(up) {
            "assignment_expression" | "augmented_assignment_expression" => {
                tree.child(up, "left") == Some(whole)
            }
            // `job.log("started")` and `log.info(job)` leave it as it is.
            "arguments" => {
                let called = tree.child(tree.parent(up), "function");
                let is_whole =
                    whole == node || tree.child(tree.parent(node), "object") == Some(node);
                let is_text = tree.is(whole, "member_expression")
                    && tree.child(whole, "property").map(|p| tree.text(p)) != Some("data");
                is_whole && !is_text && !called.is_some_and(|c| is_log(tree.text(c)))
            }
            _ => false,
        }
    })
}

/// Walks follow maps, whose order differs from run to run.
fn in_order(uses: &mut Vec<(Vec<&str>, Act)>) {
    uses.sort_by_key(|(path, act)| {
        let at = match act {
            Act::Called(at) | Act::Leaves(Some(at)) | Act::Written(Some(at)) => Some(*at),
            Act::Replaced(at) => Some(*at),
            Act::Leaves(None) | Act::Written(None) | Act::Copied => None,
        };
        (at, path.clone())
    });
    uses.dedup();
}

/// A caller of the helper that `inner` calls in turn.
fn through(caller: By, inner: Option<By>) -> By {
    By {
        call: caller.call,
        sure: caller.sure && inner.is_none_or(|by| by.sure),
    }
}

/// What a call calls, or the class of a `new`.
fn called_node(module: &Module<'_>, call: NodeId) -> Option<NodeId> {
    let tree = &module.tree;
    tree.child(call, "function")
        .or_else(|| tree.child(call, "constructor"))
}

fn shown(text: &Text<'_>) -> Pattern {
    Pattern::new(text.iter().map(|piece| match piece {
        TextPiece::Text(text) => Piece::Text(text.clone()),
        _ => Piece::Open,
    }))
}

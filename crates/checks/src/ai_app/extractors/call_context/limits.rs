//! The limits each model call runs under (#382, the limits part of #786): the limit on the
//! answer's length, the time limit and the limit on an agent's steps.
//!
//! For each call the extractor answers two questions from the code and the libraries' own
//! documentation, and fills [`CallLimits`]:
//!
//! 1. **Does the code set the limit?** At the call, in its request options, on the client it is
//!    made on ([`clients`], followed into another file of the repository), in shared settings a
//!    call spreads ([`options`]), by a timer around the call ([`around`]) or in the loop that
//!    runs the agent ([`loops`]).
//! 2. **What holds when it does not?** The library's documented default, from the one reviewed
//!    table ([`docs`]).
//!
//! What the code does not settle stays not determined with its reason. Nothing is guessed: a
//! limit reads as "not set" only when every place that could set it was read.
//!
//! Each file is parsed once, each value is read once per key and each loop is judged once, so
//! the work grows with the file ([`options::Reader::steps`] counts it).

mod around;
mod clients;
pub(crate) mod docs;
mod http;
mod loops;
pub(crate) mod options;

use std::collections::{BTreeMap, HashSet};

use tree_sitter::Node;

use crate::ai_app::extractors::tools_and_stores::ecma_syntax::Ecma;
use crate::ai_app::extractors::tools_and_stores::py_syntax::Py;
use crate::ai_app::extractors::tools_and_stores::syntax::{self, Syntax};
use crate::ai_app::extractors::tools_and_stores::{model_call_names, site_node};
use crate::ai_app::inventory::{
    AiInventory, CallLimits, CallSite, Fact, Language, LineRef, Operation, Reason, RepoPath,
    Setting, WhenUnset,
};
use crate::arch_checker::RepoView;
use crate::extract::ecma_walk::descendants;
use crate::model_calls::table::SdkLang;

use clients::{time_of, Clients, Finder, Repo};
use docs::{docs_for, family, Call, Docs, Family, Limit, Place, Unset};
use loops::{Loops, Steps};
use options::{is_nothing, Number, Reader, Shown};

/// What the code says about one limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum State {
    /// Set at this line.
    Set(LineRef),
    /// Turned off at this line.
    Off(LineRef),
    /// The code does not set it.
    Absent,
    /// The code does not settle it, with the reason.
    Open(String),
}

/// Fill the limits of every call site in `map` from the files of `repo`.
pub(crate) fn fill(repo: &RepoView<'_>, map: &mut AiInventory) {
    fill_counted(repo, map);
}

/// [`fill`], with the number of steps it took.
fn fill_counted(repo: &RepoView<'_>, map: &mut AiInventory) -> usize {
    let mut by_file: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, site) in map.call_sites().iter().enumerate() {
        by_file
            .entry(site.location().file.as_str().to_string())
            .or_default()
            .push(index);
    }
    let shared = Repo::new(repo);
    let mut steps = 0;
    for (path, indexes) in by_file {
        let source = repo
            .files
            .iter()
            .find(|(p, _)| *p == path)
            .map_or("", |(_, s)| s.as_str());
        let sites: Vec<&CallSite> = indexes.iter().map(|i| &map.call_sites()[*i]).collect();
        let python = sites.first().map(|s| s.language) == Some(Language::Python);
        let (limits, taken) = if python {
            read_file::<Py>(&shared, &path, source, &sites)
        } else {
            read_file::<Ecma>(&shared, &path, source, &sites)
        };
        steps += taken;
        for (index, limits) in indexes.into_iter().zip(limits) {
            map.call_sites_mut()[index].limits = limits;
        }
    }
    steps + shared.files_read()
}

/// The limits of the call sites of one file, in the order of `sites`, and the steps taken.
fn read_file<S: Syntax>(
    repo: &Repo<'_>,
    path: &str,
    source: &str,
    sites: &[&CallSite],
) -> (Vec<CallLimits>, usize) {
    let (Some(tree), Ok(file)) = (S::parse(path, source), RepoPath::new(path)) else {
        let why = "the file could not be read again, so the limits of its calls are not known";
        return (sites.iter().map(|_| all_open(why)).collect(), 0);
    };
    let names = S::names(&tree, source);
    let reader = Reader::<S>::new(&names, source, file);
    let calls: Vec<Node<'_>> = descendants(tree.root_node())
        .into_iter()
        .filter(|n| S::is_call(*n))
        .collect();
    let listed = model_call_names(S::LANG);
    let nodes: Vec<Option<Node<'_>>> = sites
        .iter()
        .map(|site| {
            let has_client = family(S::LANG, &site.library).has_client();
            method_node::<S>(&calls, site, source, &listed)
                .filter(|_| has_client)
                .or_else(|| site_node::<S>(&calls, site, source, &listed))
        })
        .collect();
    let model_calls: HashSet<usize> = nodes.iter().flatten().map(|n| n.id()).collect();
    let without_tools: HashSet<usize> = sites
        .iter()
        .zip(&nodes)
        .filter_map(|(site, node)| {
            let node = (*node)?;
            shows_no_tools(&reader, repo, site, node).then(|| node.id())
        })
        .collect();
    let file = File {
        reader: &reader,
        repo,
        finder: Finder::new(&reader, repo, path),
        loops: Loops::new(&reader, model_calls, without_tools),
    };
    let limits = sites
        .iter()
        .zip(nodes)
        .map(|(site, node)| match node {
            Some(call) => file.limits(site, call),
            None => all_open("the request this address is used in is not shown in the file"),
        })
        .collect();
    (limits, reader.steps())
}

/// What a call of an SDK shows about its tools.
fn tools_of<'t, S: Syntax>(reader: &Reader<'_, 't, S>, call: Node<'t>) -> Shown<'t> {
    for path in [&["tools"][..], &["functions"], &["config", "tools"]] {
        match reader.option(call, 0, path) {
            Shown::Absent => {}
            other => return other,
        }
    }
    Shown::Absent
}

/// Whether a call shows that it gives the model no tools.
fn shows_no_tools<'t, S: Syntax>(
    reader: &Reader<'_, 't, S>,
    repo: &Repo<'_>,
    site: &CallSite,
    call: Node<'t>,
) -> bool {
    if http::LIBRARIES.contains(&site.library.as_str()) {
        let request = http::Request {
            reader,
            repo,
            call,
            library: &site.library,
        };
        return match request.body() {
            Shown::Value(body) => matches!(reader.key(body, "tools"), Shown::Absent),
            _ => false,
        };
    }
    matches!(tools_of(reader, call), Shown::Absent)
}

/// The call of a listed method at a call site. `new OpenAI().chat.completions.create(..)` starts
/// where the construction starts, and the method is the call.
fn method_node<'t, S: Syntax>(
    calls: &[Node<'t>],
    site: &CallSite,
    source: &'t str,
    listed: &[&str],
) -> Option<Node<'t>> {
    let at = site.location();
    calls
        .iter()
        .copied()
        .filter(|n| syntax::position(*n) == (at.line, at.column))
        .filter(|n| {
            S::callee(*n)
                .map(S::inner)
                .and_then(|c| S::member_parts(c, source))
                .is_some_and(|(_, name)| listed.contains(&name))
        })
        .max_by_key(|n| n.byte_range().len())
}

struct File<'f, 'a, 't, 'r, S> {
    reader: &'f Reader<'a, 't, S>,
    repo: &'f Repo<'r>,
    finder: Finder<'f, 'a, 't, 'r, S>,
    loops: Loops<'f, 'a, 't, S>,
}

impl<'t, S: Syntax> File<'_, '_, 't, '_, S> {
    fn limits(&self, site: &CallSite, call: Node<'t>) -> CallLimits {
        let family = family(S::LANG, &site.library);
        if family == Family::NotRead && http::LIBRARIES.contains(&site.library.as_str()) {
            return self.http(site, call);
        }
        if site.library == crate::model_calls::PLAIN_HTTP {
            return all_open("the request is sent by code that is not followed");
        }
        self.sdk(site, call, family)
    }

    /// A call of an SDK.
    fn sdk(&self, site: &CallSite, call: Node<'t>, family: Family) -> CallLimits {
        let callee = S::callee(call)
            .map(|c| self.reader.compact(c))
            .unwrap_or_default();
        if docs::writes_no_answer(&self.reader.callee_name(call)) {
            let none = || (State::Absent, Unset::NotNeeded);
            return limits_of(none(), none(), none(), None);
        }
        if family == Family::NotRead {
            let why = format!(
                "the documentation of {} was not read, so its limits were not looked at",
                crate::ai_app::extractors::tools_and_stores::names::shown_module(&site.library)
            );
            let open = || (State::Open(why.clone()), Unset::NotRead);
            // A call with no tools takes one step, whatever the library.
            let steps = match tools_of(self.reader, call) {
                Shown::Absent => (State::Absent, Unset::NotNeeded),
                _ => open(),
            };
            return limits_of(open(), open(), steps, None);
        }
        if family == Family::AiSdk && docs::makes_no_request(&self.reader.callee_name(call)) {
            let none = || (State::Absent, Unset::NotNeeded);
            return limits_of(none(), none(), none(), None);
        }
        let docs = docs_for(Call {
            lang: S::LANG,
            family,
            callee: &callee,
            operation: site.operation.value().copied(),
            provider: site.provider.value().map(String::as_str),
        });
        let receiver = family
            .has_client()
            .then(|| self.finder.receiver(call, family));
        let clients = receiver.as_ref().map(|r| &r.clients);

        let output = self.output(call, family, &docs, clients);
        let time = self.time(
            call,
            family,
            &docs,
            receiver.as_ref().map(|r| (&r.clients, &r.copy)),
        );
        let tools = tools_of(self.reader, call);
        let (steps, starts) = self.steps(site, call, &docs, &tools);
        limits_of(output, time, steps, starts)
    }

    fn output(
        &self,
        call: Node<'t>,
        family: Family,
        docs: &Docs,
        clients: Option<&Clients>,
    ) -> Answered {
        let state = self.placed(call, &docs.output, |value| {
            clients::state_of(self.reader, value, self.reader.number(value, false))
        });
        let state = no_value(state, docs.output.unset);
        if state != State::Absent || docs.output.unset == Unset::NotNeeded {
            return (state, docs.output.unset);
        }
        // Nothing at the call: whatever stands between it and the provider may still set one.
        let state = match clients {
            Some(Clients::Unknown(why)) => State::Open(why.clone()),
            Some(Clients::Known(clients)) => clients
                .iter()
                .find_map(|c| c.on_the_way.clone())
                .map_or(State::Absent, State::Open),
            None if family.is_model_object() && self.set_later() => {
                State::Open("a limit is set on the model object after it is made".to_string())
            }
            None => State::Absent,
        };
        (state, docs.output.unset)
    }

    /// Whether the code sets an output limit on a model object after it is made: bound
    /// in any file, or given to one of its calls in this one.
    fn set_later(&self) -> bool {
        if self.repo.binds_later() {
            return true;
        }
        const CALLS: &[&str] = &[
            ".invoke(",
            ".ainvoke(",
            ".stream(",
            ".astream(",
            ".batch(",
            ".abatch(",
            ".complete(",
            ".chat(",
        ];
        self.reader.source.lines().any(|line| {
            CALLS.iter().any(|c| line.contains(c))
                && clients::OUTPUT_KEYS.iter().any(|k| line.contains(k))
        })
    }

    fn time(
        &self,
        call: Node<'t>,
        family: Family,
        docs: &Docs,
        receiver: Option<(&Clients, &State)>,
    ) -> Answered {
        let mut unset = docs.time.unset;
        let mut state = self.placed(call, &docs.time, |value| {
            time_state(self.reader, value, docs.zero_is_none, docs.time_keys)
        });
        if let (State::Absent, Some((clients, copy))) = (&state, receiver) {
            let library = matches!(unset, Unset::Library(_));
            state = match (copy, clients) {
                (State::Absent, Clients::Known(clients)) => time_of(clients, library),
                (State::Absent, Clients::Unknown(why)) => State::Open(why.clone()),
                (copy, _) => copy.clone(),
            };
        }
        if family.is_model_object() && S::LANG == SdkLang::Python {
            if let Unset::Depends(_) = unset {
                if matches!(family, Family::LangChainOpenAi | Family::LangChainAnthropic)
                    && self.only_calls_that_wait()
                {
                    unset = Unset::NoLimit;
                }
            }
        }
        if let (State::Absent, Some((Clients::Known(clients), _))) = (&state, receiver) {
            // A gateway may end a request that nothing in the code ends.
            if !matches!(unset, Unset::Library(_)) {
                if let Some(why) = clients.iter().find_map(|c| c.on_the_way.clone()) {
                    state = State::Open(why);
                }
            }
        }
        // `None` turns a library's own limit off only where its page says so.
        if matches!(state, State::Off(_)) && matches!(unset, Unset::Library(_)) {
            let says_so =
                S::LANG == SdkLang::Python && matches!(family, Family::OpenAi | Family::Anthropic);
            if family == Family::Mistral {
                state = State::Absent;
            } else if !says_so {
                state = State::Open(NOT_SAID.to_string());
            }
        }
        let settled = matches!(state, State::Set(_) | State::Open(_))
            || (state == State::Absent && matches!(unset, Unset::Library(_)));
        if settled {
            return (state, unset);
        }
        // No limit of the library's: a signal or something around the call may still set one.
        for place in docs.signals {
            match self.at_place(call, place) {
                Shown::Value(value) if !is_nothing(S::inner(value), self.reader.source) => {
                    return (around::signal(self.reader, value), unset)
                }
                Shown::Hidden(why) => return (State::Open(why), unset),
                _ => {}
            }
        }
        match around::around(self.reader, call) {
            State::Absent => (state, unset),
            around => (around, unset),
        }
    }

    /// Python's LangChain: whether the file's calls of its model objects all wait for the
    /// answer. A stream read with `async` has a limit of its own.
    fn only_calls_that_wait(&self) -> bool {
        const WAITING: &[&str] = &[".invoke(", ".batch(", ".stream("];
        const ASYNC: &[&str] = &[".ainvoke(", ".astream", ".abatch(", ".agenerate("];
        let holds = |texts: &[&str]| texts.iter().any(|t| self.reader.source.contains(t));
        holds(WAITING) && !holds(ASYNC)
    }

    /// The first of a limit's places that says anything.
    fn placed(&self, call: Node<'t>, limit: &Limit, read: impl Fn(Node<'t>) -> State) -> State {
        let mut hidden = None;
        for place in limit.places {
            match self.at_place(call, place) {
                Shown::Value(value) => match read(value) {
                    State::Absent => {}
                    state => return state,
                },
                Shown::Hidden(why) => hidden = hidden.or(Some(why)),
                Shown::Absent => {}
            }
        }
        hidden.map_or(State::Absent, State::Open)
    }

    fn at_place(&self, call: Node<'t>, place: &Place) -> Shown<'t> {
        match place {
            Place::Request(path) => self.reader.option(call, 0, path),
            Place::SecondArgument(path) => self.reader.option(call, 1, path),
        }
    }

    /// The steps of a call: the loops of this file, then those of a file that calls the function
    /// the call is in.
    fn loops_around(&self, call: Node<'t>, tools: &Shown<'t>) -> Steps {
        let here = self.loops.around(call, tools);
        if here != Steps::NoLoop || matches!(tools, Shown::Absent) {
            return here;
        }
        match loops::function_name::<S>(call, self.reader.source) {
            Some(function) => self.repo.loops_elsewhere::<S>(self.finder.path, &function),
            None => Steps::NoLoop,
        }
    }

    fn steps(
        &self,
        site: &CallSite,
        call: Node<'t>,
        docs: &Docs,
        tools: &Shown<'t>,
    ) -> (Answered, Option<LineRef>) {
        let writes_an_answer = !matches!(
            site.operation.value(),
            Some(op) if !matches!(op, Operation::Generation | Operation::AgentRun)
        );
        if !writes_an_answer {
            return ((State::Absent, Unset::NotNeeded), None);
        }
        match self.loops_around(call, tools) {
            Steps::Unlimited { starts } => {
                return ((State::Absent, Unset::NoLimit), Some(starts));
            }
            // The loop is the code's own, so no library limits its steps.
            Steps::Open { why, starts } => {
                return ((State::Open(why), Unset::NoLimit), starts);
            }
            Steps::Limited { limit, starts } => {
                return ((State::Set(limit), Unset::NoLimit), Some(starts));
            }
            Steps::NoLoop => {}
        }
        if docs.steps.unset == Unset::NotNeeded {
            // A model object is called later, and a loop over it is not followed.
            if self.reader.source.contains("ToolMessage") {
                let why = "the model object is called again with the results of tools, and that \
                           loop is not followed"
                    .to_string();
                return ((State::Open(why), Unset::NotRead), None);
            }
            return ((State::Absent, Unset::NotNeeded), None);
        }
        let state = self.placed(call, &docs.steps, |value| self.stop(value));
        let runs = Some(self.reader.at(call));
        if state == State::Absent && docs.steps.unset == Unset::NoLimit {
            if let Some(why) = self.loops.run_to_the_end(call) {
                return ((State::Open(why), docs.steps.unset), runs);
            }
        }
        ((state, docs.steps.unset), runs)
    }

    /// A step limit: a number, or the AI SDK's stop conditions.
    fn stop(&self, value: Node<'t>) -> State {
        let inner = S::inner(value);
        let conditions: Vec<Node<'t>> = if S::is_list(inner) {
            crate::extract::ecma_walk::named_children(inner)
        } else {
            vec![inner]
        };
        let named: Vec<String> = conditions
            .iter()
            .map(|c| S::inner(*c))
            .filter(|c| S::is_call(*c))
            .map(|c| self.reader.callee_name(c))
            .collect();
        if named
            .iter()
            .any(|n| matches!(n.as_str(), "stepCountIs" | "isStepCount"))
        {
            return State::Set(self.reader.at(value));
        }
        if !named.is_empty() && named.iter().all(|n| n == "isLoopFinished") {
            return State::Off(self.reader.at(value));
        }
        if !named.is_empty() {
            return State::Open(
                "the condition that stops the agent is not a number of steps".to_string(),
            );
        }
        clients::state_of(self.reader, value, self.reader.number(value, true))
    }

    /// A call over plain HTTP.
    fn http(&self, site: &CallSite, call: Node<'t>) -> CallLimits {
        let request = http::Request {
            reader: self.reader,
            repo: self.repo,
            call,
            library: &site.library,
        };
        if request.makes_a_client() {
            return all_open("the requests are made on this HTTP client, which is not followed");
        }
        let url = request.url();
        if http::uses_no_model(&url) {
            let none = || (State::Absent, Unset::NotNeeded);
            return limits_of(none(), none(), none(), None);
        }
        let format = http::body_at(&url);
        let body = request.body();
        let read = |path: &[&str]| match &body {
            Shown::Value(object) => self.reader.path(*object, path),
            other => other.clone(),
        };
        let mut output = State::Absent;
        for path in format.keys {
            match read(path) {
                Shown::Value(value) => {
                    output =
                        clients::state_of(self.reader, value, self.reader.number(value, false));
                    break;
                }
                Shown::Hidden(why) => output = State::Open(why),
                Shown::Absent => {}
            }
        }
        output = no_value(output, format.unset);
        if matches!(body, Shown::Absent) && format.unset != Unset::NotNeeded {
            output = State::Open("the request has no body the code shows".to_string());
        }
        let (mut time, unset) = request.time();
        if matches!(time, State::Absent | State::Off(_)) && !matches!(unset, Unset::Library(_)) {
            match around::around(self.reader, call) {
                State::Absent => {}
                around => time = around,
            }
        }
        let tools = if format.unset == Unset::NotNeeded {
            Shown::Absent
        } else {
            read(&["tools"])
        };
        let (steps, starts) = match self.loops_around(call, &tools) {
            Steps::NoLoop => ((State::Absent, Unset::NotNeeded), None),
            Steps::Unlimited { starts } => ((State::Absent, Unset::NoLimit), Some(starts)),
            Steps::Limited { limit, starts } => ((State::Set(limit), Unset::NoLimit), Some(starts)),
            Steps::Open { why, starts } => ((State::Open(why), Unset::NoLimit), starts),
        };
        limits_of((output, format.unset), (time, unset), steps, starts)
    }
}

/// What a value that means none leaves, where the library's page does not say.
pub(crate) const NOT_SAID: &str = "the code gives a value that means none, and what the library \
                                   does then was not read in its documentation";

/// `max_tokens: undefined` is no limit where the library then has none. Where the library fills
/// one in, or the provider asks for one, the answer stays open.
fn no_value(state: State, unset: Unset) -> State {
    match (state, unset) {
        (State::Off(_), Unset::Depends(why)) => State::Open(why.to_string()),
        (State::Off(_), Unset::Library(_) | Unset::NotRead) => State::Open(NOT_SAID.to_string()),
        (state, _) => state,
    }
}

/// A time limit written as a value: a number, a timeout object, or in JavaScript an object with
/// one of `keys`. JavaScript's `undefined` and `null` leave the library's own limit in place.
pub(crate) fn time_state<'t, S: Syntax>(
    reader: &Reader<'_, 't, S>,
    value: Node<'t>,
    zero_is_none: bool,
    keys: &[&str],
) -> State {
    let inner = S::inner(value);
    if S::LANG == SdkLang::Ecma && is_nothing(inner, reader.source) {
        return State::Absent;
    }
    if S::is_object(inner) {
        let mut open = None;
        for key in keys {
            match reader.key(inner, key) {
                Shown::Value(value) => match reader.number(value, zero_is_none) {
                    Number::Limit => return State::Set(reader.at(value)),
                    Number::Off => {}
                    Number::Open(why) => open = open.or(Some(why)),
                },
                Shown::Hidden(why) => open = open.or(Some(why)),
                Shown::Absent => {}
            }
        }
        return open.map_or(State::Absent, State::Open);
    }
    clients::state_of(reader, value, reader.number(value, zero_is_none))
}

type Answered = (State, Unset);

fn limits_of(
    output: Answered,
    time: Answered,
    steps: Answered,
    agent_loop: Option<LineRef>,
) -> CallLimits {
    let mut limits = CallLimits {
        agent_loop,
        ..CallLimits::default()
    };
    (limits.output_cap, limits.unset.output_cap) = fact(output);
    (limits.timeout, limits.unset.timeout) = fact(time);
    (limits.step_limit, limits.unset.step_limit) = fact(steps);
    limits
}

/// One limit as the map holds it.
fn fact((state, unset): Answered) -> (Fact<Setting>, WhenUnset) {
    let because = |why: &str| Reason::new(why).unwrap_or_else(|_| Reason::not_extracted());
    let when = match unset {
        Unset::NotNeeded => WhenUnset::NotNeeded,
        Unset::NoLimit => WhenUnset::NoLimit,
        Unset::Library(limit) => WhenUnset::LibraryLimit {
            limit: limit.to_string(),
        },
        Unset::Depends(_) | Unset::NotRead => WhenUnset::NotRead,
    };
    match state {
        State::Set(at) => (Fact::determined(Setting::Set { at }), when),
        State::Off(at) => (
            Fact::determined(Setting::NotSet),
            WhenUnset::TurnedOff { at },
        ),
        State::Open(why) => (Fact::not_determined(because(&why)), when),
        State::Absent => match unset {
            Unset::Depends(why) => (Fact::not_determined(because(why)), when),
            Unset::NotRead => (
                Fact::not_determined(because(
                    "the code sets none, and what the library does then was not read in its \
                     documentation",
                )),
                when,
            ),
            _ => (Fact::determined(Setting::NotSet), when),
        },
    }
}

/// Every limit open for one reason.
fn all_open(why: &str) -> CallLimits {
    let open = || (State::Open(why.to_string()), Unset::NotRead);
    limits_of(open(), open(), open(), None)
}

/// The steps this extractor takes for a one-file repository. The map holds the call sites only,
/// so no other extractor runs.
#[cfg(test)]
pub(crate) fn steps_for_tests(path: &str, source: &str) -> usize {
    steps_for_files(&[(path.to_string(), source.to_string())])
}

#[cfg(test)]
pub(crate) fn steps_for_files(files: &[(String, String)]) -> usize {
    let repo = RepoView {
        spec: "acme/acme-shop",
        files,
    };
    let calls: Vec<Box<dyn crate::ai_app::registry::AiExtractor>> =
        vec![Box::new(crate::model_calls::ModelCallExtractor)];
    let mut map = crate::ai_app::registry::build_map(&repo, &calls).expect("a map");
    fill_counted(&repo, &mut map)
}

#[cfg(test)]
mod tests;

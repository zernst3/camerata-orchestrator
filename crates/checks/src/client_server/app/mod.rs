//! The app side of the map: every call the app makes, with its address, its method, the fields it
//! sends and the fields it reads from the answer.
//!
//! A call is one of the request shapes in [`library`], or a call of a wrapper: a function of the
//! repository whose parameter reaches the address or the method of a request. Then the caller is
//! the call, and what the wrapper adds (a prefix, a fixed method) is added to it. A wrapper is
//! followed through imports and at most three wrappers deep.
//!
//! What the code does not show is said and not guessed: an address with no visible start is
//! [`crate::client_server::address::Base::NotShown`], a method with no visible value is `None`
//! and a field list says whether it may hold more.

mod clients;
pub(crate) mod fields;
pub(crate) mod flow;
mod hooks;
pub(crate) mod kept;
pub(crate) mod library;
mod replaced;
pub(crate) mod request;
pub(crate) mod slot;
pub(crate) mod typed;
mod written;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use self::clients::ClientSettings;
use self::library::Answer;
use self::request::Request;
pub use self::typed::Typed;
pub use self::written::WrittenAddress;
use super::address::Address;
use super::fields::Fields;
use super::limits::{MAX_CALLS, MAX_FIELDS, MAX_WRAPPERS};
use super::syntax::{in_parallel, At, FileId, Program, Value};
use super::text::{Piece, Reader, Text};
use super::Place;

/// One call of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCall {
    /// The call as the app writes it. For a wrapper that is the code that calls the wrapper.
    pub place: Place,
    /// The request inside the wrapper.
    pub request: Option<Place>,
    /// The addresses it may go to: more than one when the code chooses between texts.
    pub addresses: Vec<Address>,
    /// The methods it may use, or `None` when the code does not show it.
    pub methods: Option<Vec<String>>,
    /// The fields in the body.
    pub sent: Fields,
    /// The names in the query.
    pub query: Fields,
    /// The fields read from the answer.
    pub read: Fields,
    /// The library the request is made with.
    pub library: &'static str,
}

/// The app side of a repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppSide {
    /// Every call, by place.
    pub calls: Vec<AppCall>,
    /// Calls the compiler checks, by kind.
    pub typed: BTreeMap<Typed, usize>,
    /// Addresses written in the app that are not part of a call the map reads.
    pub written: Vec<WrittenAddress>,
    /// Calls past the limit.
    pub over_limit: usize,
}

/// A call of a function of the repository.
#[derive(Debug, Clone)]
struct Caller {
    at: At,
    arguments: Vec<At>,
    /// The answer comes as `data` of what the caller gets (`useSWR`), not as itself.
    as_data: bool,
}

impl Caller {
    /// The fields the caller reads when the function gives it `answer`.
    fn reads(&self, program: &Program<'_>, answer: Answer) -> fields::Read {
        match (self.as_data, answer) {
            (false, answer) => fields::read(program, self.at, answer),
            (true, Answer::Parsed) => fields::read(program, self.at, Answer::Data),
            (true, _) => fields::Read::not_shown(),
        }
    }
}

/// A request on its way to the code that makes the call.
#[derive(Debug, Clone)]
struct Open<'s> {
    request: Request<'s>,
    /// The call as seen so far.
    at: At,
    /// The fields read so far.
    read: Fields,
    /// What the function around `at` gives back of the answer.
    returned: Option<(At, Answer)>,
    /// The wrappers passed.
    through: Vec<At>,
}

struct Calls<'s> {
    requests: Vec<Request<'s>>,
    callers: Vec<(At, Caller)>,
    typed: Vec<Typed>,
    seen: Vec<At>,
}

/// Read the app side. `own` says which files hold the app's own code, generated code left out.
pub(crate) fn read(program: &Program<'_>, own: impl Fn(FileId) -> bool + Sync) -> AppSide {
    let files: Vec<FileId> = program.files().map(|(id, _)| id).collect();
    let mut settings = ClientSettings::default();
    for found in in_parallel(&files, |f| ClientSettings::read(program, *f)) {
        settings.merge(found);
    }
    let mut requests = Vec::new();
    let mut callers: HashMap<At, Vec<Caller>> = HashMap::new();
    let mut side = AppSide::default();
    let mut seen: HashSet<At> = HashSet::new();
    settings.merge(ClientSettings::read_globals(program));
    for found in in_parallel(&files, |f| calls_in(program, &settings, *f, own(*f))) {
        requests.extend(found.requests);
        for (function, caller) in found.callers {
            callers.entry(function).or_default().push(caller);
        }
        for kind in found.typed {
            *side.typed.entry(kind).or_default() += 1;
        }
        seen.extend(found.seen);
    }
    let mut open: Vec<Open<'_>> = requests
        .into_iter()
        .rev()
        .map(|request| {
            let read = match request.answer {
                Some(answer) => fields::read(program, request.at, answer),
                None => fields::Read::not_shown(),
            };
            Open {
                at: request.at,
                read: read.fields,
                returned: read.returned,
                through: Vec::new(),
                request,
            }
        })
        .collect();
    while let Some(one) = open.pop() {
        match wrapped(program, &callers, &one) {
            Wrapped::No => finish(program, &callers, one, &mut side),
            Wrapped::By {
                function,
                callers: here,
                keep,
            } => {
                for caller in here.iter().rev() {
                    if side.calls.len() + open.len() >= MAX_CALLS {
                        side.over_limit += 1;
                        continue;
                    }
                    open.push(called(program, &one, function, caller, &mut seen));
                }
                if keep {
                    finish(program, &callers, one, &mut side);
                }
            }
        }
    }
    side.calls
        .sort_by(|a, b| (&a.place, a.request.as_ref()).cmp(&(&b.place, b.request.as_ref())));
    side.written = written::read(program, &files, &seen);
    side
}

/// Every request, typed call and call of an own function in one file.
fn calls_in<'s>(
    program: &Program<'s>,
    settings: &ClientSettings,
    file: FileId,
    own: bool,
) -> Calls<'s> {
    let mut found = Calls {
        requests: Vec::new(),
        callers: Vec::new(),
        typed: Vec::new(),
        seen: Vec::new(),
    };
    let Some(module) = program.module(file) else {
        return found;
    };
    for node in &module.calls {
        if !module.tree.is(*node, "call_expression") {
            continue;
        }
        let at = At { file, node: *node };
        if let Some(request) = request::request(program, settings, at, &mut found.seen) {
            if own {
                found.requests.push(request);
            } else {
                // A request inside generated code: its callers are typed by the generator.
                found.typed.push(Typed::Generated);
            }
            continue;
        }
        if let Some(kind) = typed::typed(program, at) {
            found.typed.push(kind);
            continue;
        }
        let here = |node| At { file, node };
        if let Some(function) = program.callee(at) {
            found.callers.push((
                function,
                Caller {
                    at,
                    arguments: module.arguments(*node).into_iter().map(here).collect(),
                    as_data: false,
                },
            ));
            continue;
        }
        found.callers.extend(fetched_by_key(program, at));
    }
    found
}

/// `useSWR(key, fetcher)` calls the fetcher with the key.
fn fetched_by_key(program: &Program<'_>, call: At) -> Option<(At, Caller)> {
    let module = program.module(call.file)?;
    let function = module.tree.child(call.node, "function")?;
    let Value::Outside(outside) = program.value(At {
        file: call.file,
        node: function,
    }) else {
        return None;
    };
    let is_swr = match outside.specifier {
        "swr" | "swr/immutable" => outside.is_main(),
        "swr/mutation" => outside.is_main(),
        _ => false,
    };
    let arguments = module.arguments(call.node);
    let (Some(key), Some(fetcher)) = (arguments.first(), arguments.get(1)) else {
        return None;
    };
    let here = |node| At {
        file: call.file,
        node,
    };
    match program.value(here(*fetcher)) {
        Value::Code(f) if is_swr && super::syntax::module::is_function(program.kind(f)) => Some((
            f,
            Caller {
                at: call,
                arguments: vec![here(*key)],
                as_data: true,
            },
        )),
        _ => None,
    }
}

enum Wrapped<'c> {
    No,
    By {
        function: At,
        callers: Vec<&'c Caller>,
        /// The request is a call of its own as well.
        keep: bool,
    },
}

/// Whether a request waits for the parameter of a function that the repository calls.
fn wrapped<'c, 's>(
    program: &Program<'s>,
    callers: &'c HashMap<At, Vec<Caller>>,
    one: &Open<'s>,
) -> Wrapped<'c> {
    if one.through.len() >= MAX_WRAPPERS {
        return Wrapped::No;
    }
    let of = |function: At| {
        callers
            .get(&function)
            .filter(|_| !one.through.contains(&function))
    };
    let start = one.request.address.iter().find_map(|t| path_parameter(t));
    let whole = start
        .or_else(|| one.request.method.waits_for())
        .or_else(|| one.request.base_waits_for());
    if let Some(found) = whole.and_then(|p| of(p.function).map(|c| (p.function, c))) {
        return Wrapped::By {
            function: found.0,
            callers: found.1.iter().collect(),
            keep: false,
        };
    }
    // `/orders/${id}`: a value, unless a caller writes the text of a path there.
    let value = one.request.address.iter().flatten().find_map(|p| match p {
        Piece::Param(param) => of(param.function).map(|c| (param, c)),
        _ => None,
    });
    let Some((param, all)) = value else {
        return Wrapped::No;
    };
    let writes: Vec<&Caller> = all
        .iter()
        .filter(|c| {
            Reader::new(program)
                .filled(
                    &[vec![Piece::Param(param.clone())]],
                    param.function,
                    &c.arguments,
                )
                .iter()
                .flatten()
                .any(|p| matches!(p, Piece::Text(t) if !t.is_empty()))
        })
        .collect();
    if writes.is_empty() {
        return Wrapped::No;
    }
    Wrapped::By {
        function: param.function,
        keep: writes.len() < all.len(),
        callers: writes,
    }
}

/// The parameter that stands where the path itself stands: at the start, right behind a base, or
/// glued to a word (`/api${path}`). A parameter behind a `/` or in the query is a value.
fn path_parameter<'t, 's>(text: &'t Text<'s>) -> Option<&'t super::text::ParamRef<'s>> {
    let mut before = "";
    for piece in text {
        match piece {
            Piece::Text(t) if t.contains('?') => return None,
            Piece::Text(t) => before = t,
            Piece::Query(..) => return None,
            Piece::Param(param) => {
                // `with_base` puts one slash between a base and what the caller gives.
                if !before.ends_with('/') || before == "/" {
                    return Some(param);
                }
                before = "/";
            }
            _ => before = "",
        }
    }
    None
}

/// The request as `caller` makes it through `function`.
fn called<'s>(
    program: &Program<'s>,
    one: &Open<'s>,
    function: At,
    caller: &Caller,
    seen: &mut HashSet<At>,
) -> Open<'s> {
    let reader = Reader::new(program);
    let request = one.request.clone();
    let address = reader.filled(&request.address, function, &caller.arguments);
    let method = request
        .method
        .filled(program, &reader, function, &caller.arguments);
    seen.extend(reader.into_seen());
    let fill = |slot: slot::Slot<'s>| {
        kept::kept(program, slot.filled(program, function, &caller.arguments))
    };
    let (mut read, returned) = match one.returned {
        Some((from, answer)) if from == function => {
            let found = caller.reads(program, answer);
            (found.fields, found.returned)
        }
        _ => (Fields::none(), None),
    };
    read.extend(&one.read);
    let mut through = one.through.clone();
    through.push(function);
    let on_the_way: Vec<_> = request
        .on_the_way
        .into_iter()
        .map(|(key, slot)| (key, slot.filled(program, function, &caller.arguments)))
        .collect();
    let changes = on_the_way
        .iter()
        .map(|(key, slot)| hooks::by_option(program, request.library, key, slot))
        .fold(hooks::Changes::default(), hooks::Changes::and);
    let mut request = Request {
        address,
        method,
        bases: request
            .bases
            .into_iter()
            .map(|(slot, joins)| (fill(slot), joins))
            .collect(),
        body: fill(request.body),
        query: fill(request.query),
        on_the_way,
        ..request
    };
    let answers = request.answer.is_some();
    request.change(changes);
    if answers && request.answer.is_none() {
        read = Fields::not_shown();
    }
    Open {
        request,
        at: caller.at,
        read,
        returned,
        through,
    }
}

/// The fields read from the answer, with those the callers of `getOrder(id)` read when that
/// function gives the answer back. What they hand on themselves is not followed.
fn read_by_callers(
    program: &Program<'_>,
    callers: &HashMap<At, Vec<Caller>>,
    one: &Open<'_>,
) -> Fields {
    let mut read = one.read.clone();
    let Some((function, answer)) = one.returned else {
        return read;
    };
    let all = callers.get(&function).map_or(&[][..], Vec::as_slice);
    // Without a caller in sight the answer goes somewhere the map does not see.
    read.complete &= !all.is_empty() && all.len() <= MAX_FIELDS;
    for caller in all.iter().take(MAX_FIELDS) {
        let found = caller.reads(program, answer);
        read.extend(&found.fields);
        read.complete &= found.returned.is_none();
    }
    read
}

fn finish<'s>(
    program: &Program<'s>,
    callers: &HashMap<At, Vec<Caller>>,
    one: Open<'s>,
    side: &mut AppSide,
) {
    if side.calls.len() >= MAX_CALLS {
        side.over_limit += 1;
        return;
    }
    let written = one.request.whole(&Reader::new(program));
    // A key that may be `null` makes no call then: only the texts are addresses.
    let texts: Vec<&Text<'_>> = written
        .iter()
        .filter(|t| t.as_slice() != [Piece::Nothing])
        .collect();
    if texts.is_empty() && !written.is_empty() {
        return;
    }
    let mut addresses: Vec<Address> = Vec::new();
    for text in texts {
        let address = Address::read(text);
        // `query ? `${path}?${query}` : path` is one address.
        match addresses.iter_mut().find(|a| a.same_place(&address)) {
            Some(known) => known.query.extend(&address.query),
            None => addresses.push(address),
        }
    }
    let mut query = fields::sent(program, &one.request.query);
    query.extend(&one.request.client_query);
    if let Some(first) = addresses.first() {
        query.extend(&first.query);
    }
    let place = |at: At| Place::of(program, at);
    side.calls.push(AppCall {
        place: place(one.at),
        request: (one.at != one.request.at).then(|| place(one.request.at)),
        addresses,
        methods: one
            .request
            .method
            .settled(one.request.library.default_method()),
        sent: fields::sent(program, &one.request.body),
        query,
        read: read_by_callers(program, callers, &one),
        library: one.request.library.name(),
    });
}

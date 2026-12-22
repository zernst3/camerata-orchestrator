//! What a repository writes about its request clients apart from the calls on them: the base
//! address of an instance, its defaults and what its interceptors and hooks change.
//!
//! A client is followed to every place it is used. One that goes to code that is not followed (a
//! package, a context, a list) may be changed there in everything.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};

use super::fields;
use super::flow::{self, Act, Reach, Start, Use, ANY};
use super::hooks::{self, Changes};
use super::kept::only_reads;
use super::library::{Joins, Library};
use super::replaced::{answers_for_the_page, replaces};
use super::request::{callee, client_behind, settled, slot_text, split, Client};
use super::slot::{setting, slot, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_CLIENT_USES, MAX_FOLLOW};
use crate::client_server::syntax::module::{is_function, Binding};
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::text::{Piece, Reader, Text};

/// A client.
type ClientKey = (Library, Holder);

/// Who holds the settings of a client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Holder {
    /// The library itself, set up in this file: every program the file is part of shares it.
    Shared(FileId),
    /// The instance one call made.
    Made(At),
}

const REACH: Reach = Reach {
    everywhere: true,
    copies: false,
    steps: MAX_CLIENT_USES,
};

/// The settings of every client of the repository.
#[derive(Debug, Default)]
pub(crate) struct ClientSettings {
    /// `api.defaults.baseURL = x`, and whether that runs whenever the file is loaded.
    defaults: HashMap<ClientKey, Vec<(At, bool)>>,
    /// What the other defaults written to a client change.
    defaulted: HashMap<ClientKey, Changes>,
    /// What the interceptors of a client change.
    intercepted: HashMap<ClientKey, Changes>,
    /// Calls of a method that was taken off its client: `const { get } = api; get(url)`.
    taken: HashMap<At, (Library, Option<At>, &'static str)>,
    /// What [`Self::of_client`] found, once for each client: many calls share one.
    known: Mutex<HashMap<ClientKey, (Changes, Fields)>>,
}

impl ClientSettings {
    /// Read what the code does with the clients one file makes or imports.
    pub(crate) fn read(program: &Program<'_>, file: FileId) -> Self {
        let mut found = ClientSettings::default();
        let Some(module) = program.module(file) else {
            return found;
        };
        let shared = Holder::Shared(file);
        for (name, binding) in module.bindings() {
            if !matches!(binding, Binding::Import { .. }) {
                continue;
            }
            let value = program.named(file, name);
            if matches!(&value, Value::Outside(o) if o.specifier == "fetch-intercept") {
                found.replaced_fetch(file);
            }
            if let Some((library, None)) = client_behind(program, &value) {
                found.follow(program, (library, shared), Start::Name(file, name));
            }
        }
        for node in &module.calls {
            let call = At { file, node: *node };
            if let Some(specifier) = module.required(*node) {
                if let Some((library, _)) = Library::of(specifier, &[]) {
                    found.follow(program, (library, shared), Start::Made(call));
                }
            } else if let Some((library, Some(made))) = client_behind(program, &Value::Code(call)) {
                found.follow(program, (library, Holder::Made(made)), Start::Made(made));
            }
        }
        if creates_with_own_fetch(program, file) {
            let client = (Library::SupabaseFunctions, shared);
            found.defaulted.insert(client, Changes::ALL);
        }
        let by_worker = answers_for_the_page(program, file);
        if by_worker || replaces(program, file, "fetch") {
            found.replaced_fetch(file);
        }
        if by_worker || replaces(program, file, "XMLHttpRequest") {
            let changes = found.defaulted.entry((Library::Axios, shared)).or_default();
            *changes = changes.and(Changes::ALL);
        }
        found
    }

    /// Read what the code does with the clients a page loads on its own (`axios` from a script).
    pub(crate) fn read_globals(program: &Program<'_>) -> Self {
        let mut found = ClientSettings::default();
        for (library, name) in [(Library::Axios, "axios"), (Library::Ofetch, "$fetch")] {
            let files: Vec<FileId> = program
                .files()
                .filter(|(_, module)| !module.undeclared(name).is_empty())
                .map(|(file, _)| file)
                .collect();
            if files.is_empty() {
                continue;
            }
            let uses = flow::uses(program, &[Start::Global(name)], REACH).uses;
            for file in files {
                found.used(program, (library, Holder::Shared(file)), &uses);
            }
        }
        found
    }

    /// The page's `fetch` is another one, and so is that of the libraries that send with it. An
    /// instance starts with what its library has.
    fn replaced_fetch(&mut self, file: FileId) {
        use Library::{Fetch, Ky, Ofetch, SupabaseFunctions};
        for library in [Fetch, Ky, Ofetch, SupabaseFunctions] {
            let changes = self.defaulted.entry((library, Holder::Shared(file)));
            *changes.or_default() = Changes::ALL;
        }
    }

    fn intercept(&mut self, client: ClientKey, more: Changes) {
        let changes = self.intercepted.entry(client).or_default();
        *changes = changes.and(more);
    }

    /// What every use of one client changes about its requests.
    fn follow<'s>(&mut self, program: &Program<'s>, client: ClientKey, start: Start<'s>) {
        // A `fetch` cannot be set up: it is only replaced.
        if client.0 == Library::Fetch {
            return;
        }
        let uses = flow::uses(program, &[start], REACH).uses;
        self.used(program, client, &uses);
    }

    fn used<'s>(&mut self, program: &Program<'s>, client: ClientKey, uses: &[Use<'s>]) {
        for one in uses {
            if let ([member], Act::Called(call)) = (one.path.as_slice(), one.act) {
                if let Some(member) = client.0.sends_with(member) {
                    let made = match client.1 {
                        Holder::Made(at) => Some(at),
                        Holder::Shared(_) => None,
                    };
                    self.taken.insert(call, (client.0, made, member));
                }
            }
            let (kept_by_new, more) = self.changed_by(program, client, one);
            if more == Changes::default() {
                continue;
            }
            if kept_by_new {
                let changes = self.defaulted.entry(client).or_default();
                *changes = changes.and(more);
            }
            self.intercept(client, more);
        }
    }

    /// What one use of a client changes, and whether an instance made later takes it over.
    fn changed_by<'s>(
        &mut self,
        program: &Program<'s>,
        client: ClientKey,
        one: &Use<'s>,
    ) -> (bool, Changes) {
        let library = client.0;
        let default_of = |key: &'s str, value: Option<At>| match value {
            Some(value) if hooks::option_keys(library).contains(&key) => {
                let key = hooks::option_keys(library).iter().find(|k| **k == key);
                key.map_or(Changes::ALL, |key| {
                    hooks::by_option(program, library, key, &Slot::Code(value))
                })
            }
            _ if key == ANY => Changes::ALL,
            _ => Changes::of_key(key),
        };
        match (one.path.as_slice(), one.act) {
            // The settings of got and ky are not kept where axios keeps them.
            (["defaults", inner @ ..], act)
                if library != Library::Axios
                    && !matches!((act, inner), (Act::Called(_), [.., m]) if only_reads(m)) =>
            {
                (true, Changes::ALL)
            }
            (["defaults", "baseURL"], Act::Written(Some(value))) => {
                let runs = program
                    .module(value.file)
                    .is_some_and(|m| m.always_runs(value.node));
                let known = self.defaults.entry(client).or_default();
                if !known.iter().any(|(at, _)| *at == value) {
                    known.push((value, runs));
                }
                (true, Changes::default())
            }
            (["defaults"], Act::Written(_) | Act::Leaves(_)) => (true, Changes::ALL),
            (["defaults", key], Act::Written(value)) => (true, default_of(key, value)),
            (["defaults", key, ..], Act::Written(_)) => (true, default_of(key, None)),
            // A text cannot be changed in its place.
            (["defaults", "baseURL" | "method" | "url"], Act::Leaves(_)) => {
                (true, Changes::default())
            }
            (["defaults", key], Act::Leaves(_)) => (true, default_of(key, None)),
            (["defaults", inner @ .., method], Act::Called(_)) => match inner {
                _ if only_reads(method) => (true, Changes::default()),
                [] => (true, Changes::ALL),
                [key, ..] => (true, default_of(key, None)),
            },
            (["defaults", key, ..], Act::Leaves(_)) => (true, default_of(key, None)),
            (["defaults", ..], Act::Copied | Act::Replaced(_)) => (true, Changes::default()),
            (["interceptors", kind, "use"], Act::Called(call)) => {
                (false, added(program, call, kind))
            }
            (["interceptors", _, "eject" | "clear"], Act::Called(_)) => (false, Changes::default()),
            (
                ["interceptors", "request", ..],
                Act::Written(_) | Act::Leaves(_) | Act::Called(_),
            ) => (false, Changes::REQUEST),
            (
                ["interceptors", "response", ..],
                Act::Written(_) | Act::Leaves(_) | Act::Called(_),
            ) => (false, Changes::ANSWER),
            (["interceptors", ..], _) => (false, Changes::ALL),
            ([], Act::Leaves(Some(call))) if leaves_it_alone(program, call) => {
                (false, Changes::default())
            }
            // `api({ url })`: a request.
            ([], Act::Called(_)) => (false, Changes::default()),
            ([], _) => (true, Changes::ALL),
            // `api[method](url)` is a request, `api[part].request.use(...)` may be anything.
            ([ANY], Act::Called(_)) => (false, Changes::default()),
            ([ANY, ..], _) => (true, Changes::ALL),
            // `api.get = ...` and `axios.Axios.prototype.request = ...`. A key of the app's own
            // is no part of the client until something of the client is called with it.
            ([member, ..], Act::Written(_)) => {
                let sends = library.form(Some(member)).is_some()
                    || library.makes_instance(member)
                    || matches!(*member, "Axios" | "prototype");
                (
                    sends,
                    if sends {
                        Changes::ALL
                    } else {
                        Changes::default()
                    },
                )
            }
            // A request, a new instance, a helper of the library: called, or handed on.
            ([member], Act::Called(_) | Act::Leaves(_) | Act::Copied | Act::Replaced(_))
                if library.form(Some(member)).is_some()
                    || library.makes_instance(member)
                    || library.only_helps(member) =>
            {
                (false, Changes::default())
            }
            // `CancelToken.source()`, `HttpStatusCode.Ok`.
            ([member, _, ..], _) if library.only_helps(member) => (false, Changes::default()),
            // `ky.get.bind(ky)` and `api.setup(...)`: a member that is not known may do anything.
            _ => (true, Changes::ALL),
        }
    }

    pub(crate) fn merge(&mut self, other: ClientSettings) {
        for (key, values) in other.defaults {
            let known = self.defaults.entry(key).or_default();
            // One place is found from every file that imports the client.
            let seen: HashSet<At> = known.iter().map(|(at, _)| *at).collect();
            known.extend(values.into_iter().filter(|(at, _)| !seen.contains(at)));
        }
        for (mine, others) in [
            (&mut self.defaulted, other.defaulted),
            (&mut self.intercepted, other.intercepted),
        ] {
            for (key, more) in others {
                let changes = mine.entry(key).or_default();
                *changes = changes.and(more);
            }
        }
        self.taken.extend(other.taken);
    }

    /// The client whose method `call` calls under a name of its own.
    pub(super) fn taken_at<'s>(&self, call: At) -> Option<Client<'s>> {
        self.taken.get(&call).map(|(library, made, member)| Client {
            library: *library,
            member: Some(member),
            made: *made,
        })
    }

    /// The holders whose settings a call in `file` through the library itself has.
    fn shared<'a, T>(
        program: &Program<'_>,
        from: &'a HashMap<ClientKey, T>,
        library: Library,
        file: FileId,
    ) -> Vec<&'a T> {
        let programs = program.programs();
        from.iter()
            .filter(|((l, holder), _)| {
                let meets = matches!(holder, Holder::Shared(f) if programs.meet(*f, file));
                *l == library && meets
            })
            .map(|(_, found)| found)
            .collect()
    }

    /// What a client changes about each of its requests and the names it adds to every query.
    pub(crate) fn of_client(
        &self,
        program: &Program<'_>,
        file: FileId,
        library: Library,
        made: Option<At>,
    ) -> (Changes, Fields) {
        let holder = made.map_or_else(|| Holder::Shared(file), Holder::Made);
        // A lock that a panic left behind still holds whole answers.
        let known = || self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let found = known().get(&(library, holder)).cloned();
        found.unwrap_or_else(|| {
            let found = (
                self.changes_of(program, file, library, made),
                instance_query(program, library, made),
            );
            known().insert((library, holder), found.clone());
            found
        })
    }

    /// An instance does not take over the interceptors of what it is made from, but it starts
    /// with its defaults of that moment, and the moment is not shown.
    fn changes_of(
        &self,
        program: &Program<'_>,
        file: FileId,
        library: Library,
        made: Option<At>,
    ) -> Changes {
        let makers = makers_of(program, made);
        let own = makers.first().copied();
        let mut changes = Changes::default();
        for holder in makers {
            let key = (library, Holder::Made(holder));
            changes = changes.and(self.defaulted.get(&key).copied().unwrap_or_default());
        }
        let home = own.map_or(file, |made| made.file);
        for more in Self::shared(program, &self.defaulted, library, home) {
            changes = changes.and(*more);
        }
        match own {
            Some(own) => {
                let key = (library, Holder::Made(own));
                changes = changes.and(self.intercepted.get(&key).copied().unwrap_or_default());
            }
            None => {
                for more in Self::shared(program, &self.intercepted, library, file) {
                    changes = changes.and(*more);
                }
            }
        }
        for options in options_of(program, made) {
            changes = changes.and(hooks::in_options(program, library, options));
            let fills = |key: &&'static str| {
                !matches!(slot(program, options, key), Slot::Absent | Slot::Param(..))
            };
            changes.body |= library.body_keys().iter().any(fills);
        }
        changes
    }

    /// The base address a client adds.
    pub(crate) fn base_of<'s>(
        &self,
        program: &Program<'s>,
        file: FileId,
        library: Library,
        made: Option<At>,
        reader: &Reader<'_, 's>,
    ) -> Option<(Vec<Text<'s>>, Joins)> {
        let makers = makers_of(program, made);
        let home = makers.first().map_or(file, |made| made.file);
        let shared: Vec<_> = Self::shared(program, &self.defaults, library, home)
            .into_iter()
            .flatten()
            .collect();
        let of = |maker: &At| self.defaults.get(&(library, Holder::Made(*maker)));
        let own = match makers.first() {
            Some(own) => of(own).map(|all| all.iter().collect()),
            None => (!shared.is_empty()).then(|| shared.clone()),
        };
        if let Some(values) = own {
            let base = match values.as_slice() {
                [(only, true)] => reader.read(*only),
                _ => vec![vec![Piece::Open]],
            };
            return Some((base, Joins::With));
        }
        instance_base(program, library, made?, reader).or_else(|| {
            // An instance starts with the defaults of what it is made from of that moment, and
            // the moment is not shown.
            let inherits = !shared.is_empty() || makers.iter().skip(1).any(|m| of(m).is_some());
            inherits.then(|| (vec![vec![Piece::Open]], Joins::With))
        })
    }
}

/// What a function added to the interceptors of a client changes.
fn added(program: &Program<'_>, call: At, kind: &str) -> Changes {
    let Some(module) = program.module(call.file) else {
        return Changes::ALL;
    };
    let Some(handler) = module.arguments(call.node).first().copied() else {
        return Changes::default();
    };
    let handler = program.value(At {
        file: call.file,
        node: handler,
    });
    // The request goes on with what the function gives back, and so does the answer.
    let gives_nothing = matches!(&handler, Value::Code(f)
        if is_function(program.kind(*f)) && program.returns(*f).is_empty());
    match kind {
        "request" if gives_nothing => Changes::REQUEST,
        "response" if gives_nothing => Changes::ANSWER,
        "request" => hooks::in_request(program, &handler, true),
        "response" => hooks::in_answer(program, &handler),
        _ => Changes::ALL,
    }
}

/// Whether the file makes a Supabase client whose `fetch` is not the page's, or may not be:
/// `createClient(url, key, { global: { fetch } })`. A client made has no setting of its own that
/// changes a function call but its token.
fn creates_with_own_fetch(program: &Program<'_>, file: FileId) -> bool {
    let Some(module) = program.module(file) else {
        return false;
    };
    module.calls.iter().any(|node| {
        let call = At { file, node: *node };
        let makes = callee(program, call).is_some_and(|c| {
            matches!(program.value(c), Value::Outside(o)
                if o.specifier.starts_with("@supabase/") && o.path.last()
                    .is_some_and(|name| name.starts_with("create") && name.ends_with("Client")))
        });
        if !makes {
            return false;
        }
        // The packages of a framework take the address and the key from its settings, and the
        // options may be the only argument.
        module.arguments(*node).into_iter().any(|node| {
            let options = At { file, node };
            let is_text = match program.value(options) {
                Value::Code(at) => !matches!(program.kind(at), "object" | "spread_element"),
                Value::Global(_) | Value::Outside(_) | Value::Param(..) | Value::Unknown => {
                    module.arguments(call.node).iter().position(|n| *n == node) < Some(2)
                }
                _ => false,
            };
            !is_text
                && match settled(program, setting(program, options, "global")) {
                    Slot::Absent => false,
                    Slot::Code(global) => {
                        !matches!(setting(program, global, "fetch"), Slot::Absent)
                    }
                    _ => true,
                }
        })
    })
}

/// Packages that get a client and send its requests as they are. `axios-retry` sends the same
/// request again (read 2026-12-22 on https://github.com/softonic/axios-retry); its `onRetry` gets
/// the settings and may change them.
fn leaves_it_alone(program: &Program<'_>, call: At) -> bool {
    let is_retry = callee(program, call).is_some_and(|c| {
        matches!(program.value(c), Value::Outside(o)
            if o.specifier == "axios-retry" && matches!(o.members(), [] | ["axiosRetry"]))
    });
    let options = program
        .module(call.file)
        .and_then(|m| m.arguments(call.node).get(1).copied());
    is_retry
        && options.is_none_or(|node| {
            let options = At {
                file: call.file,
                node,
            };
            matches!(
                program.member_of(program.value(options), "onRetry"),
                Value::Absent
            )
        })
}

/// The call that made an instance, and before it those that made what it is made from.
fn makers_of(program: &Program<'_>, made: Option<At>) -> Vec<At> {
    let mut out: Vec<At> = made.into_iter().collect();
    while let Some(made) = out.last().copied().filter(|_| out.len() < MAX_FOLLOW) {
        let inner = callee(program, made)
            .and_then(|c| split(program, c))
            .map(|(object, _)| program.value(object));
        match inner {
            Some(Value::Code(inner))
                if inner != made && program.kind(inner) == "call_expression" =>
            {
                out.push(inner);
            }
            _ => break,
        }
    }
    out
}

/// The options an instance is made with, its own first and then those of the client it extends.
/// `got.extend(a, b)` takes several, and the last one wins.
fn options_of(program: &Program<'_>, made: Option<At>) -> Vec<At> {
    makers_of(program, made)
        .into_iter()
        .flat_map(|made| {
            let given = program
                .module(made.file)
                .map(|m| m.arguments(made.node))
                .unwrap_or_default();
            given.into_iter().rev().map(move |node| At { node, ..made })
        })
        .collect()
}

/// The first of `keys` an instance is made with. What a caller gives to the function that makes
/// the instance is not followed.
pub(crate) fn instance_option<'s>(
    program: &Program<'s>,
    made: Option<At>,
    keys: &[&'static str],
) -> Slot<'s> {
    options_of(program, made)
        .into_iter()
        .flat_map(|options| keys.iter().map(move |key| (options, *key)))
        .map(|(options, key)| settled(program, slot(program, options, key)))
        .find(|found| !matches!(found, Slot::Absent))
        .map_or(Slot::Absent, |found| match found {
            Slot::Param(..) => Slot::Unknown,
            found => found,
        })
}

/// The names an instance puts into every query.
fn instance_query(program: &Program<'_>, library: Library, made: Option<At>) -> Fields {
    let mut query = Fields::none();
    for options in options_of(program, made) {
        for key in library.query_keys() {
            query.extend(&fields::sent(
                program,
                &settled(program, slot(program, options, key)),
            ));
        }
    }
    query
}

/// The base address in the options of the call that made a client.
fn instance_base<'s>(
    program: &Program<'s>,
    library: Library,
    made: At,
    reader: &Reader<'_, 's>,
) -> Option<(Vec<Text<'s>>, Joins)> {
    // `base.extend({ ... })` keeps the base of the client it extends.
    options_of(program, Some(made)).into_iter().find_map(|at| {
        library.bases().iter().find_map(|(key, joins)| {
            let slot = settled(program, slot(program, at, key));
            (!matches!(slot, Slot::Absent)).then(|| (slot_text(reader, &slot), *joins))
        })
    })
}

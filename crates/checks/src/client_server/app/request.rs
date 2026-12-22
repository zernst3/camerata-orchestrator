//! One request as the code writes it: a call of `fetch` or of a request library, before the
//! parameters of the function around it are filled in.

use super::clients::{instance_option, ClientSettings};
use super::hooks::{self, AnswerChange};
use super::kept::kept;
use super::library::{Answer, Form, Joins, Library};
use super::slot::{slot, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::{MAX_FOLLOW, MAX_VARIANTS};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{At, Outside, Program, Value};
use crate::client_server::text::{origin_of, ParamRef, Piece, Reader, Text};

/// A request.
#[derive(Debug, Clone)]
pub(crate) struct Request<'s> {
    pub(crate) library: Library,
    /// The call.
    pub(crate) at: At,
    /// The address without a base.
    pub(crate) address: Vec<Text<'s>>,
    /// The base addresses the call itself may give, before the client's own.
    pub(crate) bases: Vec<(Slot<'s>, Joins)>,
    /// The base address of the client.
    pub(crate) client_base: Option<(Vec<Text<'s>>, Joins)>,
    pub(crate) method: Method<'s>,
    pub(crate) body: Slot<'s>,
    pub(crate) query: Slot<'s>,
    /// The names the client adds to every query.
    pub(crate) client_query: Fields,
    /// What the call gives back, or `None` when the client changes it on the way.
    pub(crate) answer: Option<Answer>,
    /// Options a caller may give that change something on the way.
    pub(crate) on_the_way: Vec<(&'static str, Slot<'s>)>,
    /// Something on the way may change the address. It is still followed through the wrappers,
    /// so that each of their calls is counted.
    pub(crate) moved: bool,
}

/// The method of a request.
#[derive(Debug, Clone)]
pub(crate) enum Method<'s> {
    /// The option that names it is not settled yet.
    Option(Slot<'s>),
    /// The texts it may be.
    Written(Vec<Text<'s>>),
}

/// What a call calls, when it is a request.
pub(super) struct Client<'s> {
    pub(super) library: Library,
    pub(super) member: Option<&'s str>,
    /// The call that made the instance.
    pub(super) made: Option<At>,
}

/// The expression a call calls.
pub(super) fn callee(program: &Program<'_>, call: At) -> Option<At> {
    let module = program.module(call.file)?;
    let node = module.tree.child(call.node, "function")?;
    Some(At {
        file: call.file,
        node: module.bare(node),
    })
}

/// The object and the member name of `object.member`.
pub(crate) fn split<'s>(program: &Program<'s>, at: At) -> Option<(At, &'s str)> {
    let module = program.module(at.file)?;
    let tree = &module.tree;
    if !tree.is(at.node, "member_expression") {
        return None;
    }
    let object = tree.child(at.node, "object")?;
    let member = tree.child(at.node, "property")?;
    Some((
        At {
            file: at.file,
            node: module.bare(object),
        },
        tree.text(member),
    ))
}

/// The object and the member of a call `object.member(...)`.
pub(crate) fn member_call<'s>(program: &Program<'s>, call: At) -> Option<(At, &'s str)> {
    split(program, callee(program, call)?)
}

/// The library and the call that made the instance behind `value`, when it is a client.
pub(super) fn client_behind(
    program: &Program<'_>,
    value: &Value<'_>,
) -> Option<(Library, Option<At>)> {
    match value {
        Value::Outside(outside) => {
            Library::of(outside.specifier, outside.members()).map(|(l, _)| (l, None))
        }
        Value::Global(path) => match path.as_slice() {
            ["axios"] => Some((Library::Axios, None)),
            ["$fetch"] => Some((Library::Ofetch, None)),
            _ => None,
        },
        Value::Code(call) if program.kind(*call) == "call_expression" => {
            let (object, member) = split(program, callee(program, *call)?)?;
            let library = match program.value(object) {
                Value::Outside(outside) => {
                    Library::of(outside.specifier, outside.members()).map(|(l, _)| l)
                }
                Value::Code(inner) if inner != *call => {
                    // `api.extend(...)`: an instance made from an instance, one step deep.
                    let (object, inner_member) = split(program, callee(program, inner)?)?;
                    match program.value(object) {
                        Value::Outside(outside) => {
                            Library::of(outside.specifier, outside.members())
                                .map(|(l, _)| l)
                                .filter(|l| l.makes_instance(inner_member))
                        }
                        _ => None,
                    }
                }
                _ => None,
            }?;
            library
                .makes_instance(member)
                .then_some((library, Some(*call)))
        }
        _ => None,
    }
}

/// Whether a value is the `fetch` of the page or of a package that gives the same function.
pub(super) fn is_fetch(value: &Value<'_>) -> bool {
    match value {
        Value::Global(path) => matches!(
            path.as_slice(),
            ["fetch"] | ["window" | "globalThis" | "self" | "global", "fetch"]
        ),
        Value::Outside(Outside { specifier, path }) => {
            let members = match path.as_slice() {
                ["default", rest @ ..] => rest,
                all => all,
            };
            Library::of(specifier, members).is_some_and(|(l, _)| l == Library::Fetch)
        }
        _ => false,
    }
}

fn client<'s>(program: &Program<'s>, call: At) -> Option<Client<'s>> {
    let at = callee(program, call)?;
    if let Some((object, member)) = split(program, at) {
        // `supabase.functions.invoke("name")`, on whatever the client is called.
        if member == "invoke" && split(program, object).is_some_and(|(_, m)| m == "functions") {
            return Some(Client {
                library: Library::SupabaseFunctions,
                member: None,
                made: None,
            });
        }
        if let Some((library, made)) = client_behind(program, &program.value(object)) {
            if library != Library::Fetch {
                return Some(Client {
                    library,
                    member: Some(member),
                    made,
                });
            }
        }
    }
    let value = program.value(at);
    if is_fetch(&value) {
        return Some(Client {
            library: Library::Fetch,
            member: None,
            made: None,
        });
    }
    client_behind(program, &value).map(|(library, made)| Client {
        library,
        member: None,
        made,
    })
}

/// Whether a call is one of a request library or of its clients that leaves what it gets as it
/// is: a request, `axios.create`, `axios.isAxiosError`.
pub(super) fn is_known_library_call(program: &Program<'_>, call: At) -> bool {
    client(program, call).is_some_and(|c| {
        c.library.form(c.member).is_some()
            || c.member
                .is_some_and(|m| c.library.makes_instance(m) || c.library.only_helps(m))
    })
}

/// The request a call makes, or `None` when the call is no request.
pub(crate) fn request<'s>(
    program: &Program<'s>,
    settings: &ClientSettings,
    call: At,
    seen: &mut Vec<At>,
) -> Option<Request<'s>> {
    let client = client(program, call).or_else(|| settings.taken_at(call))?;
    let mut form = client.library.form(client.member)?;
    let module = program.module(call.file)?;
    let mut arguments: Vec<At> = module
        .arguments(call.node)
        .into_iter()
        .map(|node| At {
            file: call.file,
            node,
        })
        .collect();
    let first = *arguments.first()?;
    // The options of a `new Request(url, options)`, which those of the call replace.
    let mut below: Vec<At> = Vec::new();
    if client.library == Library::Fetch {
        for _ in 0..MAX_FOLLOW {
            let Some(inner) = arguments.first().and_then(|a| request_object(program, *a)) else {
                break;
            };
            below.extend(inner.get(1));
            *arguments.first_mut()? = *inner.first()?;
        }
    } else if client.member.is_none() && client.library == Library::Axios {
        // `axios({ url, method, data })`.
        let is_options = match program.value(first) {
            Value::Code(at) => program.kind(at) == "object",
            _ => false,
        };
        if is_options {
            form = Form {
                address_first: false,
                options: 0,
                ..form
            };
        }
    }
    let reader = Reader::new(program);
    let options = arguments.get(form.options).copied();
    // `api.post(url, ...rest)`: what comes behind the list is not shown.
    let is_list = |at: &At| program.kind(*at) == "spread_element";
    let listed = arguments.iter().position(is_list);
    let is_shown = |index: usize| listed.is_none_or(|from| index < from);
    let option = |key: &'static str| {
        if !is_shown(form.options) {
            return Slot::Unknown;
        }
        options
            .iter()
            .chain(&below)
            .fold(Slot::Absent, |found: Slot<'s>, at| {
                found.or(settled(program, slot(program, *at, key)))
            })
    };
    let first_of = |keys: &'static [&'static str]| {
        keys.iter()
            .map(|k| option(k))
            .find(|s| !matches!(s, Slot::Absent))
            .unwrap_or(Slot::Absent)
    };
    let mut address = if form.address_first {
        reader.read(*arguments.first()?)
    } else {
        slot_text(&reader, &option("url"))
    };
    if client.library == Library::SupabaseFunctions {
        address = address
            .into_iter()
            .map(|t| std::iter::once(Piece::Functions).chain(t).collect())
            .collect();
    }
    let mut bases = Vec::new();
    let (mut changes, client_query) =
        settings.of_client(program, call.file, client.library, client.made);
    let mut on_the_way = Vec::new();
    for key in hooks::option_keys(client.library) {
        let given = option(key);
        changes = changes.and(hooks::by_option(program, client.library, key, &given));
        if matches!(given, Slot::Param(..)) {
            on_the_way.push((*key, given));
        }
    }
    for (key, joins) in client.library.bases() {
        match option(key) {
            Slot::Absent => {}
            slot => bases.push((slot, *joins)),
        }
    }
    let client_base = settings.base_of(program, call.file, client.library, client.made, &reader);
    let method = match form.method {
        Some(fixed) => Method::Option(Slot::Fixed(fixed)),
        None => {
            let own = option("method");
            let of_client = instance_option(program, client.made, &["method"]);
            Method::Option(own.or(of_client)).read(program, &reader)
        }
    };
    let method = if changes.method {
        Method::Option(Slot::Unknown)
    } else {
        method
    };
    let body = match form.body {
        _ if changes.body => Slot::Unknown,
        Some(index) if !is_shown(index) => Slot::Unknown,
        Some(index) => arguments
            .get(index)
            .map_or(Slot::Absent, |at| kept(program, Slot::Code(*at))),
        None => kept(program, first_of(client.library.body_keys())),
    };
    let query = if changes.query {
        Slot::Unknown
    } else {
        kept(program, first_of(client.library.query_keys()))
    };
    let answer = match changes.answer {
        AnswerChange::None => Some(client.library.answer(client.member)),
        AnswerChange::Unwrapped => Some(Answer::Parsed),
        AnswerChange::Changed => None,
    };
    seen.extend(reader.into_seen());
    Some(Request {
        library: client.library,
        at: call,
        address,
        bases,
        client_base,
        method,
        body,
        query,
        client_query,
        answer,
        on_the_way,
        moved: changes.address,
    })
}

/// The arguments of `new Request(url, init)`, when `at` is one.
fn request_object(program: &Program<'_>, at: At) -> Option<Vec<At>> {
    let Value::Code(made) = program.value(at) else {
        return None;
    };
    let module = program.module(made.file)?;
    let tree = &module.tree;
    let is_request = tree.is(made.node, "new_expression")
        && tree
            .child(made.node, "constructor")
            .is_some_and(|c| tree.text(c) == "Request");
    is_request.then(|| {
        module
            .arguments(made.node)
            .into_iter()
            .map(|node: NodeId| At {
                file: made.file,
                node,
            })
            .collect()
    })
}

/// The slot with a value that is itself a parameter turned into a parameter.
pub(crate) fn settled<'s>(program: &Program<'s>, slot: Slot<'s>) -> Slot<'s> {
    let Slot::Code(at) = slot else {
        return slot;
    };
    match program.value(at) {
        Value::Param(file, param) => {
            let mut param = ParamRef::new(file, &param);
            let rest = param.default.take().map_or(Slot::Absent, Slot::Code);
            Slot::Param(param, Box::new(rest))
        }
        _ => Slot::Code(at),
    }
}

pub(crate) fn slot_text<'s>(reader: &Reader<'_, 's>, slot: &Slot<'s>) -> Vec<Text<'s>> {
    match slot {
        Slot::Code(at) => reader.read(*at),
        Slot::Fixed(text) => vec![vec![Piece::Text((*text).to_string())]],
        Slot::Param(param, _) => vec![vec![Piece::Param(param.clone())]],
        Slot::Absent => vec![vec![Piece::Nothing]],
        Slot::Unknown => vec![vec![Piece::Open]],
    }
}

impl<'s> Request<'s> {
    /// The parts that `changes` may change on the way are not shown.
    pub(crate) fn change(&mut self, changes: hooks::Changes) {
        self.moved |= changes.address;
        if changes.method {
            self.method = Method::Option(Slot::Unknown);
        }
        if changes.body {
            self.body = Slot::Unknown;
        }
        if changes.query {
            self.query = Slot::Unknown;
        }
        self.answer = match changes.answer {
            AnswerChange::None => self.answer,
            AnswerChange::Unwrapped | AnswerChange::Changed => None,
        };
    }

    /// The parameter a base address still waits for.
    pub(crate) fn base_waits_for(&self) -> Option<&ParamRef<'s>> {
        self.bases.iter().find_map(|(slot, _)| slot.waits_for())
    }

    /// The addresses with the base in front: the call's own when it gives one, else the client's.
    pub(crate) fn whole(&self, reader: &Reader<'_, 's>) -> Vec<Text<'s>> {
        if self.moved {
            return vec![vec![Piece::Changed]];
        }
        let own = self
            .bases
            .iter()
            .find(|(slot, _)| !matches!(slot, Slot::Absent));
        match (own, &self.client_base) {
            (Some((slot, joins)), _) => with_base(&slot_text(reader, slot), *joins, &self.address),
            (None, Some((base, joins))) => with_base(base, *joins, &self.address),
            (None, None) => self.address.clone(),
        }
    }
}

/// Every base with every address behind it. An address that names its own host wins; that is
/// settled when the text is read as an address.
fn with_base<'s>(bases: &[Text<'s>], joins: Joins, addresses: &[Text<'s>]) -> Vec<Text<'s>> {
    let mut out = Vec::new();
    for base in bases {
        for address in addresses {
            if address.as_slice() == [Piece::Nothing] {
                out.push(address.clone());
                continue;
            }
            let rooted = matches!(address.first(), Some(Piece::Text(t)) if t.starts_with('/'));
            let mut whole = match joins {
                Joins::Resolved if rooted => origin_of(base),
                _ => base.clone(),
            };
            if matches!(whole.as_slice(), [Piece::Nothing]) {
                whole.clear();
            } else if !whole.is_empty() {
                whole.push(Piece::Text("/".to_string()));
            }
            whole.extend(address.iter().cloned());
            out.push(whole);
        }
    }
    if out.len() > MAX_VARIANTS {
        return vec![vec![Piece::Open]];
    }
    out
}

impl<'s> Method<'s> {
    /// Read the option when it is settled.
    pub(crate) fn read(self, program: &Program<'s>, reader: &Reader<'_, 's>) -> Self {
        match self {
            Method::Option(Slot::Code(at)) => {
                // `method.toUpperCase()` is the method.
                let plain = program
                    .module(at.file)
                    .map(|m| m.bare(at.node))
                    .and_then(|node| {
                        callee(
                            program,
                            At {
                                file: at.file,
                                node,
                            },
                        )
                    })
                    .and_then(|f| split(program, f))
                    .filter(|(_, m)| matches!(*m, "toUpperCase" | "toLowerCase"))
                    .map_or(at, |(object, _)| object);
                Method::Written(reader.read(plain))
            }
            other => other,
        }
    }

    /// The parameter the method still waits for.
    pub(crate) fn waits_for(&self) -> Option<&ParamRef<'s>> {
        match self {
            Method::Option(slot) => slot.waits_for(),
            Method::Written(texts) => texts.iter().flatten().find_map(|p| match p {
                Piece::Param(param) => Some(param),
                _ => None,
            }),
        }
    }

    pub(crate) fn filled(
        self,
        program: &Program<'s>,
        reader: &Reader<'_, 's>,
        function: At,
        arguments: &[At],
    ) -> Self {
        match self {
            Method::Option(slot) => {
                Method::Option(settled(program, slot.filled(program, function, arguments)))
                    .read(program, reader)
            }
            Method::Written(texts) => Method::Written(reader.filled(&texts, function, arguments)),
        }
    }

    /// The methods it may be, or `None` when the code does not show it.
    pub(crate) fn settled(&self, default: &'static str) -> Option<Vec<String>> {
        let mut out: Vec<String> = match self {
            Method::Option(Slot::Absent) => vec![default.to_string()],
            Method::Option(Slot::Fixed(method)) => vec![(*method).to_string()],
            Method::Option(_) => return None,
            Method::Written(texts) => texts
                .iter()
                .map(|t| match t.as_slice() {
                    [Piece::Nothing] => Some(default.to_string()),
                    [Piece::Text(one)] => Some(one.to_ascii_uppercase()),
                    _ => None,
                })
                .collect::<Option<_>>()?,
        };
        out.sort();
        out.dedup();
        Some(out)
    }
}

//! What the walk does with a call that no reader knows. It is followed, it is known to reach
//! nothing, or it is said: a step is never left out without a word.
//!
//! 1. Followed: `pay.bind(null, 1)`, `actions[kind]()`, a method of an object that a function
//!    gives back, a function that is kept in a `let`, a list or a map.
//! 2. Known to reach nothing: the language itself and a package that is in no table.
//! 3. Said, with the name of the step and its place: every other call on something that the code of
//!    the app makes.

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::code::Code;
use super::scan::{Scan, What};
use super::stores;
use crate::client_server::syntax::module::{is_class, Binding};
use crate::client_server::syntax::{At, FileId, Value};
use crate::system_map::outside;

/// Names and calls looked at between a call and where its object begins.
const MAX_STEPS: usize = 24;

/// Methods of texts, numbers, lists, maps, dates, promises, requests and answers. On a value that
/// is not shown they are taken for that.
const OF_THE_LANGUAGE: &[&str] = &[
    "abort",
    "add",
    "addEventListener",
    "append",
    "apply",
    "arrayBuffer",
    "at",
    "bind",
    "blob",
    "blur",
    "call",
    "catch",
    "charAt",
    "charCodeAt",
    "clear",
    "click",
    "clone",
    "close",
    "codePointAt",
    "concat",
    "contains",
    "copyWithin",
    "delete",
    "dispatchEvent",
    "endsWith",
    "entries",
    "every",
    "fill",
    "filter",
    "finally",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "focus",
    "forEach",
    "formData",
    "format",
    "get",
    "getAll",
    "getAttribute",
    "getBoundingClientRect",
    "getDate",
    "getDay",
    "getFullYear",
    "getHours",
    "getMilliseconds",
    "getMinutes",
    "getMonth",
    "getReader",
    "getSeconds",
    "getTime",
    "getTimezoneOffset",
    "has",
    "hasOwnProperty",
    "includes",
    "indexOf",
    "isBefore",
    "join",
    "json",
    "keys",
    "lastIndexOf",
    "localeCompare",
    "map",
    "match",
    "matchAll",
    "next",
    "normalize",
    "off",
    "on",
    "once",
    "padEnd",
    "padStart",
    "pop",
    "preventDefault",
    "push",
    "querySelector",
    "reduce",
    "reduceRight",
    "removeEventListener",
    "removeItem",
    "repeat",
    "replace",
    "replaceAll",
    "reverse",
    "scrollIntoView",
    "scrollTo",
    "search",
    "set",
    "setAttribute",
    "setDate",
    "setFullYear",
    "setHours",
    "setMinutes",
    "setMonth",
    "setSeconds",
    "setTime",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "split",
    "startsWith",
    "stopPropagation",
    "sub",
    "subarray",
    "substr",
    "substring",
    "test",
    "text",
    "then",
    "toDate",
    "toDateString",
    "toFixed",
    "toISOString",
    "toJSON",
    "toLocaleDateString",
    "toLocaleLowerCase",
    "toLocaleString",
    "toLocaleTimeString",
    "toLocaleUpperCase",
    "toLowerCase",
    "toPrecision",
    "toReversed",
    "toSorted",
    "toSpliced",
    "toString",
    "toUTCString",
    "toUpperCase",
    "trim",
    "trimEnd",
    "trimStart",
    "unshift",
    "valueOf",
    "values",
    "with",
];
/// The ones that an object which reaches a store often has as well.
const OF_A_STORE: &[&str] = &["add", "delete", "find", "get", "getAll", "has", "set"];
/// The ones of these that a request and its parts have as well.
const OF_A_REQUEST: &[&str] = &["get", "getAll", "has", "set"];

/// Where the object of a call begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    /// The language, a package or something that is written in place.
    Known,
    /// A name, a function or a class of this file of the app.
    App(FileId),
    /// `this.name`
    Field,
    Parameter,
}

/// Go on from a call that no reader took, or say it.
pub(super) fn call(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let Some(function) = code.child(at, "function").map(|f| code.bare(f)) else {
        return;
    };
    if let Some((object, "bind" | "call" | "apply")) = code.member(function) {
        if follow(scan, at, object) {
            return;
        }
    }
    // The reader of #1640 lists it as a request, and says where it goes or that this is not shown.
    if scan.known.calls.contains_key(&at) {
        return;
    }
    let is_shown = !matches!(
        code.program.value(function),
        Value::Unknown | Value::Absent | Value::Param(..)
    );
    if is_shown || follow(scan, at, function) || code.origin(function).is_some() {
        return;
    }
    if let Some((object, _)) = code.member(function) {
        // `actions.get(kind)`: what a map or a list holds stands where it is made.
        for value in code.values(object) {
            if let Value::Code(made) = value {
                if matches!(code.kind(made), "array" | "object" | "new_expression") {
                    scan.goes_to(at, Value::Code(made));
                }
            }
        }
    }
    if is_said(scan, at, function) {
        scan.uses(at, LinkKind::Calls, What::Step(name_of(code, function, 0)));
    }
}

/// Go on to every function that `function` may be.
fn follow<'s>(scan: &mut Scan<'_, '_, 's>, at: At, function: At) -> bool {
    let code = scan.code;
    let mut found = false;
    for value in code.values(function) {
        if let Value::Code(to) = value {
            found |= code.is_function(to) || is_class(code.kind(to));
            scan.goes_to(at, value);
        }
    }
    found
}

fn is_said(scan: &Scan<'_, '_, '_>, at: At, function: At) -> bool {
    let code = scan.code;
    let member = code.member(function);
    let method = member.map_or_else(|| code.text(function), |(_, name)| name);
    let takes_function = code
        .arguments(at)
        .first()
        .is_some_and(|a| code.is_function(code.bare(*a)));
    let of_a_store = OF_A_STORE.contains(&method) && !takes_function;
    let of_the_language = OF_THE_LANGUAGE.contains(&method);
    // `kept.get("a")` on a map or a list that the code makes.
    let is_made_here = member.is_some_and(|(object, _)| {
        matches!(code.program.value(object), Value::Code(made)
            if matches!(code.kind(made), "array" | "new_expression" | "object"))
    });
    if of_the_language && is_made_here {
        return false;
    }
    let start = match member {
        Some((object, _)) => start_of(code, object),
        None => start_of(code, function),
    };
    // `client.auth.getUser()` on a client of Supabase that is handed in.
    let part = member.and_then(|(object, _)| code.member(object));
    let of_supabase = part.is_some_and(|(_, name)| matches!(name, "auth" | "admin"));
    match start {
        Start::Known => false,
        _ if of_supabase && scan.known.has_supabase => true,
        Start::App(file) => {
            !of_the_language || (of_a_store && scan.known.uses_a_service.contains(&file))
        }
        Start::Field => !of_the_language || of_a_store,
        // Requests, answers and events come as parameters: only a name that the app gives one of
        // its own methods is a sign.
        Start::Parameter => {
            let is_own = member.is_some() && scan.known.methods.contains(method);
            is_own && (!of_the_language || (of_a_store && !OF_A_REQUEST.contains(&method)))
        }
    }
}

fn start_of(code: Code<'_, '_>, at: At) -> Start {
    start_in(code, at, &mut { MAX_STEPS })
}

/// `left` is shared by every value of a name, so no shape of code multiplies the work.
fn start_in(code: Code<'_, '_>, at: At, left: &mut usize) -> Start {
    let mut at = at;
    while let Some(rest) = left.checked_sub(1) {
        *left = rest;
        at = code.bare(at);
        if matches!(
            code.program.value(at),
            Value::Outside(_) | Value::Global(_) | Value::Module(_)
        ) {
            return Start::Known;
        }
        let next = match code.kind(at) {
            "identifier" => {
                let Some(module) = code.program.module(at.file) else {
                    return Start::Known;
                };
                let here = |node| At {
                    file: at.file,
                    node,
                };
                match module.binding(module.tree.text(at.node), at.node) {
                    Some(Binding::Param(_)) => return Start::Parameter,
                    Some(Binding::Value(node) | Binding::Taken { from: node, .. }) => {
                        Some(here(*node))
                    }
                    Some(Binding::Import { .. }) => {
                        let file = code.program.declared_in(at);
                        return file.map_or(Start::Known, Start::App);
                    }
                    // `let query = db.from("orders"); query = query.eq("id", 1);`
                    Some(Binding::Other) => {
                        let given = code.program.given(at).into_iter();
                        let mut starts = given.map(|value| start_in(code, value, left));
                        return starts
                            .find(|start| *start != Start::Known)
                            .unwrap_or(Start::Known);
                    }
                    _ => return Start::Known,
                }
            }
            "member_expression" => match code.child(at, "object") {
                Some(object) if code.kind(code.bare(object)) == "this" => return Start::Field,
                object => object,
            },
            "subscript_expression" => code.child(at, "object"),
            "call_expression" => match code.program.callee(at) {
                Some(function) => return Start::App(function.file),
                None => code.child(at, "function"),
            },
            "new_expression" => match code.program.value(at) {
                Value::Instance(class) => return Start::App(class.file),
                // What was put in it stands nowhere near the place that takes it out.
                _ if code
                    .child(at, "constructor")
                    .is_some_and(|c| matches!(code.text(c), "Map" | "WeakMap" | "Set")) =>
                {
                    return Start::App(at.file);
                }
                _ => return Start::Known,
            },
            "object" | "array" => return Start::App(at.file),
            _ => return Start::Known,
        };
        match next {
            Some(next) if next != at => at = next,
            _ => return Start::Known,
        }
    }
    Start::Known
}

/// The names of a step, and no text or value that stands between them.
pub(super) fn name_of(code: Code<'_, '_>, at: At, depth: usize) -> String {
    let at = code.bare(at);
    if depth > 6 {
        return "...".to_string();
    }
    match code.kind(at) {
        "identifier" | "this" => code.text(at).to_string(),
        "member_expression" => match code.member(at) {
            Some((object, name)) => format!("{}.{name}", name_of(code, object, depth + 1)),
            None => "...".to_string(),
        },
        "call_expression" => match code.child(at, "function") {
            Some(function) => format!("{}()", name_of(code, function, depth + 1)),
            None => "...".to_string(),
        },
        "subscript_expression" => match code.child(at, "object") {
            Some(object) => format!("{}[...]", name_of(code, object, depth + 1)),
            None => "...".to_string(),
        },
        _ => "...".to_string(),
    }
}

/// `actions[kind]`: every value of the object, or the one that a written key names.
pub(super) fn by_key(scan: &mut Scan<'_, '_, '_>, at: At) {
    let code = scan.code;
    let (Some(object), Some(index)) = (code.child(at, "object"), code.child(at, "index")) else {
        return;
    };
    let index = code.bare(index);
    let key = matches!(code.kind(index), "string" | "number")
        .then(|| crate::client_server::syntax::plain_key(code.text(index)));
    for value in code.values(object) {
        let one = key.map(|key| code.program.member_of(value.clone(), key));
        match one {
            Some(Value::Unknown | Value::Absent) | None => scan.goes_to(at, value),
            Some(one) => scan.goes_to(at, one),
        }
    }
}

/// What the arguments of a call or a `new` hand on beside functions: an object of the app that a
/// package gets, and the client of a service that a function of the app gets.
pub(super) fn handed(scan: &mut Scan<'_, '_, '_>, at: At, callee: At) {
    let code = scan.code;
    let to_app = match code.program.value(callee) {
        Value::Code(to) => code.is_function(to) || is_class(code.kind(to)),
        Value::Outside(_) => false,
        _ => return,
    };
    for argument in code.arguments(at) {
        let argument = code.bare(argument);
        if !to_app {
            for value in code.values(argument) {
                if let Some(name) = object_with_methods(code, &value) {
                    scan.uses(at, LinkKind::Calls, What::Step(name));
                }
            }
            continue;
        }
        if !matches!(code.kind(argument), "identifier" | "member_expression") {
            continue;
        }
        let Some(client) = code.origin(argument).filter(|o| o.direct.is_none()) else {
            continue;
        };
        // The tables of Supabase are read by their own sign, and the rest is said below.
        if client.specifier.contains("supabase") {
            continue;
        }
        if let Some(company) = outside::by_js_package(client.specifier) {
            scan.out.companies.insert(company);
            scan.uses_if(at, LinkKind::Calls, What::Company(company), false);
        } else if let Some(package) = stores::not_read(client.specifier) {
            let reason = NotDeterminedReason::ActionNotShown;
            scan.not_shown(at, None, reason, PartKind::Store, Some(package.to_string()));
        }
    }
}

/// The name of the class of an object that has methods of its own. An error has none that count.
fn object_with_methods(code: Code<'_, '_>, value: &Value<'_>) -> Option<String> {
    let Value::Instance(class) = value else {
        return None;
    };
    let name = code.child(*class, "name").map(|n| code.text(n))?;
    let members = code.children(code.child(*class, "body")?);
    let has_method = members.into_iter().any(|m| {
        let own = code.child(m, "name").map(|n| code.text(n));
        code.kind(m) == "method_definition" && own != Some("constructor")
    });
    (has_method && !name.ends_with("Error")).then(|| name.to_string())
}

/// What one file shows beside its calls.
#[derive(Debug, Default)]
pub(super) struct Signs<'s> {
    /// The methods its classes and objects have.
    pub methods: Vec<&'s str>,
    /// Whether it imports a package that reaches a store or a service.
    pub uses_a_service: bool,
}

pub(super) fn signs<'s>(code: Code<'_, 's>, file: FileId) -> Signs<'s> {
    let mut out = Signs::default();
    let Some(module) = code.program.module(file) else {
        return out;
    };
    for node in module.tree.subtree(module.tree.root()) {
        let at = At { file, node };
        let name = match module.tree.kind(node) {
            "method_definition" => code.child(at, "name"),
            "pair" | "public_field_definition" | "field_definition" => code
                .child(at, "value")
                .filter(|v| code.is_function(code.bare(*v)))
                .and_then(|_| {
                    let name = code.child(at, "key").or_else(|| code.child(at, "name"));
                    name.or_else(|| code.child(at, "property"))
                }),
            "import_statement" | "call_expression" => {
                let from = match module.tree.kind(node) {
                    "import_statement" => code.child(at, "source").map(|s| code.text(s)),
                    _ => module.required(node),
                };
                let package = from.map(crate::client_server::syntax::plain_key);
                out.uses_a_service |= package.is_some_and(stores::reaches);
                None
            }
            _ => None,
        };
        out.methods.extend(name.map(|n| code.text(n)));
    }
    out.methods.retain(|name| *name != "constructor");
    out
}

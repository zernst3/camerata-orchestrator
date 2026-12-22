//! What the walk does with a call that no reader knows. It is followed, it is known to reach
//! nothing or it is said: a step is never left out without a word.
//!
//! 1. Followed: `pay.bind(null, 1)`, `actions[kind]()`, a method of an object that a function
//!    gives back, a function that is kept in a `let`, a list or a map.
//! 2. Known to reach nothing: the language itself and a package that is in no table.
//! 3. Said, with the name of the step and its place: every other call on something that the code of
//!    the app makes.

use camerata_api_types::system_map::{LinkKind, NotDeterminedReason, PartKind};

use super::code::{Code, This};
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
    // `super()` runs the constructor of the class it extends.
    if code.kind(function) == "super" {
        let base = code.program.class_of(at).and_then(|c| code.base_of(c));
        if let Some(Value::Code(class)) = base.map(|b| code.program.value(b)) {
            scan.goes_to(at, Value::Instance(class));
        }
        return;
    }
    // `import(name)`: a file that is only known while the app runs.
    if code.kind(function) == "import" {
        let name = code.arguments(at).first().map(|a| code.kind(code.bare(*a)));
        if name.is_some_and(|kind| kind != "string") {
            scan.uses(at, LinkKind::Calls, What::Step("import()".to_string()));
        }
        return;
    }
    // Who answers an event is told where the answer is registered, and not here.
    if let Some((object, "emit")) = code.member(function) {
        const EVENTS: &[&str] = &["events", "node:events", "eventemitter3", "mitt"];
        let is_this = code.kind(code.bare(object)) == "this";
        let class = code.program.class_of(at).filter(|_| is_this);
        let base = class.and_then(|c| code.base_of(c));
        let from = code.origin(base.unwrap_or(object)).map(|o| o.specifier);
        if from.is_some_and(|package| EVENTS.contains(&package)) {
            scan.uses(at, LinkKind::Calls, What::Step(name_of(code, function, 0)));
            return;
        }
    }
    if let Some((object, "bind" | "call" | "apply")) = code.member(function) {
        if follow(scan, at, object) {
            return;
        }
    }
    // The reader of #1640 lists it as a request, and says where it goes or that this is not shown.
    if scan.known.calls.contains_key(&at) {
        return;
    }
    if by_a_sign(scan, function) {
        scan.uses(at, LinkKind::Calls, What::Step(name_of(code, function, 0)));
        return;
    }
    let is_shown = !matches!(
        code.program.value(function),
        Value::Unknown | Value::Absent | Value::Param(..)
    );
    // The object may be of a class below, with a method of its own.
    if is_replaced(code, function) {
        scan.uses(at, LinkKind::Calls, What::Step(name_of(code, function, 0)));
    }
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

/// Whether a class of the app puts another method in the place of the one that is called, and the
/// code does not show of which class the object is.
fn is_replaced(code: Code<'_, '_>, function: At) -> bool {
    let Some((object, method)) = code.member(function) else {
        return false;
    };
    let is_replaced = |class: At| code.program.is_rewritten(class, method);
    match code.kind(code.bare(object)) {
        "super" => return false,
        "this" => return code.program.class_of(function).is_some_and(is_replaced),
        _ => {}
    }
    // `new Repo()` shows it.
    let is_made = matches!(code.program.value(object), Value::Instance(_));
    let mut values = code.values(object).into_iter();
    !is_made && values.any(|v| matches!(v, Value::Instance(class) if is_replaced(class)))
}

/// Calls on something that a package or the language gives and that still reach the app or the
/// outside: the package only hands on what the app put in it.
fn by_a_sign(scan: &Scan<'_, '_, '_>, function: At) -> bool {
    /// Clients of HTTP. The reader of #1640 lists the calls whose client it can follow.
    const HTTP: &[&str] = &[
        "axios",
        "cross-fetch",
        "got",
        "ky",
        "needle",
        "node-fetch",
        "ofetch",
        "superagent",
        "undici",
    ];
    const SENDS: &[&str] = &["delete", "get", "head", "patch", "post", "put", "request"];
    const GLOBALS: &[&str] = &[
        "Array",
        "Buffer",
        "Date",
        "Deno",
        "Intl",
        "JSON",
        "Math",
        "Number",
        "Object",
        "Promise",
        "Reflect",
        "caches",
        "console",
        "crypto",
        "document",
        "history",
        "localStorage",
        "location",
        "navigator",
        "performance",
        "process",
        "sessionStorage",
    ];
    let code = scan.code;
    let method = code.member(function).map(|(_, name)| name);
    // `globalThis.mail.send()`: something that other code of the app put there.
    if let Value::Global(path) = code.program.value(function) {
        return match path.as_slice() {
            ["global" | "globalThis", name, .., last] if path.len() > 2 => {
                !GLOBALS.contains(name) && !OF_THE_LANGUAGE.contains(last)
            }
            _ => false,
        };
    }
    let Some(from) = code.origin(function) else {
        return false;
    };
    if from.direct.is_none() && HTTP.contains(&from.specifier) {
        return method.is_some_and(|name| SENDS.contains(&name));
    }
    // `const api = useContext(Api); api.save()`: the object stands where the context is filled.
    let name = method.unwrap_or_else(|| code.text(function));
    from.direct.is_none() && from.specifier == "react" && scan.known.given_out.contains(name)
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
        // Requests, answers and events come as parameters: only a name that a class of the app
        // gives one of its methods is a sign. A function in an object was followed where the
        // object was handed on.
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
                    // `import { db } from "./db"`: a client of a package that a file of the app
                    // makes. What it gives is an answer like that of any package.
                    Some(Binding::Import { .. }) if code.origin(at).is_some() => {
                        return Start::Known;
                    }
                    Some(Binding::Import { .. }) => {
                        let file = code.program.declared_in(at);
                        return file.map_or(Start::Known, Start::App);
                    }
                    // `let query = db.from("orders"); query = query.eq("id", 1);`
                    Some(Binding::Other) => {
                        if let Some(list) = code.program.list_of(at) {
                            at = list;
                            continue;
                        }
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
                Some(object) if code.kind(code.bare(object)) == "this" => {
                    let field = code.member(at).map(|(_, name)| name);
                    // What a component gets is handed in like a parameter.
                    return match field {
                        Some("props") => Start::Parameter,
                        Some("state") => Start::Known,
                        _ => Start::Field,
                    };
                }
                object => object,
            },
            // `this.remove()` with no such method in the class or the object. What a class of a
            // package gives to the ones below it is an answer of that package.
            "this" => {
                let class = code.program.class_of(at);
                let base = class.and_then(|c| code.base_of(c));
                let of_package = base.is_some_and(|b| code.origin(b).is_some());
                return match code.this_at(at) {
                    This::OfClass if of_package => Start::Known,
                    _ => Start::App(at.file),
                };
            }
            "subscript_expression" => code.child(at, "object"),
            "call_expression" => match code.program.callee(at) {
                Some(function) => return Start::App(function.file),
                None => code.child(at, "function"),
            },
            "new_expression" => match code.program.value(at) {
                Value::Instance(class) => return Start::App(class.file),
                // What was put in it stands nowhere near the place that takes it out.
                _ if code.child(at, "constructor").is_some_and(|c| {
                    matches!(code.text(c), "Map" | "Proxy" | "Set" | "WeakMap")
                }) =>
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
    let objects = match code.kind(code.bare(object)) {
        "this" => match code.this_at(object) {
            This::Object(object) => vec![Value::Code(object)],
            _ => code.values(object),
        },
        _ => code.values(object),
    };
    let around = code
        .around(at)
        .filter(|up| code.kind(*up) == "call_expression");
    let is_called = around.and_then(|up| code.child(up, "function")) == Some(at);
    for value in objects {
        let one = key.map(|key| code.program.member_of(value.clone(), key));
        match one {
            // `this[kind]()` runs any method of the class.
            Some(Value::Unknown | Value::Absent) | None
                if is_called && matches!(value, Value::Instance(_)) =>
            {
                scan.uses(at, LinkKind::Calls, What::Step(name_of(code, at, 0)));
            }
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
    /// The methods its classes have.
    pub methods: Vec<&'s str>,
    /// The names of the functions that its objects hold: `{ save, drop: async () => {} }`.
    pub given_out: Vec<&'s str>,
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
            "shorthand_property_identifier" => {
                out.given_out.push(module.tree.text(node));
                None
            }
            "public_field_definition" | "field_definition" | "pair" => code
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
        let in_object = matches!(module.tree.kind(node), "pair" | "method_definition");
        let name = name.map(|n| code.text(n));
        if in_object {
            out.given_out.extend(name);
        }
        if module.tree.kind(node) != "pair" {
            out.methods.extend(name);
        }
    }
    out.methods.retain(|name| *name != "constructor");
    out
}

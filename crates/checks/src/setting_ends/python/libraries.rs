//! Packages of Python that read settings by a name the code gives them.
//!
//! - django-environ: <https://django-environ.readthedocs.io/en/latest/api.html>
//! - environs: <https://pypi.org/project/environs/>
//! - python-decouple: <https://pypi.org/project/python-decouple/>
//! - dj-database-url: <https://pypi.org/project/dj-database-url/>
//! - Starlette: <https://pypi.org/project/starlette/>

use super::need::{default_of, need_at, need_of_value};
use super::{Reader, MAX_HELPERS};
use crate::client_server::syntax::At;
use crate::extract::python_program::Value;
use crate::setting_ends::form::Need;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Library {
    DjangoEnviron,
    Environs,
    Decouple,
    Starlette,
}

/// What makes the object that reads settings.
fn made_by(name: &str) -> Option<Library> {
    match name {
        "environ.Env" | "environ.FileAwareEnv" => Some(Library::DjangoEnviron),
        "environs.Env" | "environs.FileAwareEnv" | "environs.env" => Some(Library::Environs),
        "decouple.config" | "decouple.Config" | "decouple.AutoConfig" => Some(Library::Decouple),
        "starlette.config.Config" => Some(Library::Starlette),
        _ => None,
    }
}

/// The name a method of django-environ takes when the code gives none.
fn usual_name(method: &str) -> Option<&'static str> {
    match method {
        "db" | "db_url" => Some("DATABASE_URL"),
        "cache" | "cache_url" => Some("CACHE_URL"),
        "email" | "email_url" => Some("EMAIL_URL"),
        "search_url" => Some("SEARCH_URL"),
        "channels" | "channels_url" => Some("CHANNELS_URL"),
        _ => None,
    }
}

/// The object at `at`, and the call that made it.
fn library(reader: &Reader<'_, '_>, at: At) -> Option<(Library, Option<At>)> {
    match reader.program.value(at) {
        Value::Outside(name) => {
            // The class itself reads nothing.
            let is_object = matches!(name.as_str(), "decouple.config" | "environs.env");
            is_object.then(|| Some((made_by(&name)?, None)))?
        }
        Value::Code(code) if reader.program.kind(code) == "call" => {
            Some((made_by(&reader.called(code)?)?, Some(code)))
        }
        _ => None,
    }
}

/// Read a call of one of the packages. `false` when it is none.
pub(super) fn call(reader: &mut Reader<'_, '_>, call: At) -> bool {
    let Some(function) = reader.program.child(call, "function") else {
        return false;
    };
    if reader.outside(function).as_deref() == Some("dj_database_url.config") {
        let given = reader.program.arguments(call);
        let need = default_of(reader.program, call, 1).unwrap_or(Need::Needed);
        let named = given.iter().find(|a| a.name == Some("env"));
        let named = named.or(given.first().filter(|a| a.name.is_none()));
        match named.map(|a| a.value) {
            Some(node) => reader.read_as(At { node, ..call }, call, need, MAX_HELPERS),
            None => reader.found("DATABASE_URL", call, need),
        }
        return true;
    }
    // `env(..)`, or `env.str(..)`.
    let (method, (library, made)) = match library(reader, function) {
        Some(found) => ("", found),
        None if reader.program.kind(function) == "attribute" => {
            let object = reader.program.child(function, "object");
            let Some(found) = object.and_then(|object| library(reader, object)) else {
                return false;
            };
            let method = reader.program.child(function, "attribute");
            (method.map_or("", |m| reader.program.source(m)), found)
        }
        None => return false,
    };
    let is_other = method.starts_with("read_") || matches!(method, "prefixed" | "seal" | "dump");
    if is_other || (!method.is_empty() && library == Library::Decouple) {
        return true;
    }
    let given = reader.program.arguments(call);
    let first = given
        .iter()
        .find(|a| matches!(a.name, None | Some("var" | "option" | "key" | "name")));
    let position = match (library, method) {
        // The second one is the type.
        (Library::DjangoEnviron, "") | (Library::Starlette, _) => 2,
        _ => 1,
    };
    let default = default_of(reader.program, call, position);
    let need = need_at(reader.program, call, Some(default.unwrap_or(Need::Must)));
    let Some(first) = first else {
        if let Some(name) = usual_name(method).filter(|_| library == Library::DjangoEnviron) {
            reader.found(name, call, need);
        }
        return true;
    };
    let key = At {
        node: first.value,
        ..call
    };
    let Some(name) = reader.program.text(key) else {
        reader.read_as(key, call, need, MAX_HELPERS);
        return true;
    };
    let has_default = made.is_some_and(|made| scheme_has(reader, made, &name));
    let need = match default.is_none() && has_default {
        true => Need::CanDoWithout,
        false => need,
    };
    let prefix = match library {
        Library::Environs => prefix(reader, call),
        _ => String::new(),
    };
    reader.found(&format!("{prefix}{name}"), call, need);
    true
}

/// Whether `environ.Env(NAME=(type, default))` gives `name` a default.
fn scheme_has(reader: &Reader<'_, '_>, made: At, name: &str) -> bool {
    let given = reader.program.arguments(made);
    let Some(tree) = reader.program.tree(made.file) else {
        return false;
    };
    let of_name = given.iter().find(|a| a.name == Some(name));
    of_name.is_some_and(|a| {
        let default = tree.children(a.value).nth(1);
        tree.is(a.value, "tuple")
            && default.is_some_and(|d| need_of_value(tree, d) == Need::CanDoWithout)
    })
}

/// What `with env.prefixed("MAIL_"):` around `at` puts in front of every name.
fn prefix(reader: &Reader<'_, '_>, at: At) -> String {
    let Some(tree) = reader.program.tree(at.file) else {
        return String::new();
    };
    let mut found = String::new();
    let mut node = at.node;
    let mut up = tree.parent(node);
    while up != node {
        if tree.is(up, "with_statement") && tree.child(up, "body") == Some(node) {
            let clause = tree.children(up).filter(|n| *n != node);
            let calls = clause.flat_map(|n| tree.subtree(n));
            for call in calls.filter(|n| tree.is(*n, "call")) {
                let call = At { node: call, ..at };
                let is_prefix = tree
                    .child(call.node, "function")
                    .is_some_and(|f| tree.text(f).ends_with(".prefixed"));
                let given = reader.program.arguments(call);
                if let (true, Some(first)) = (is_prefix, given.first()) {
                    let first = At {
                        node: first.value,
                        ..at
                    };
                    found.insert_str(0, &reader.program.text(first).unwrap_or_default());
                }
            }
        }
        node = up;
        up = tree.parent(node);
    }
    found
}

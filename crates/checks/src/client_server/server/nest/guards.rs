//! What runs around a method of Nest: guards, interceptors and pipes. They run once the route is
//! chosen, so they add no address. They may change what the method gets and what it gives back.

use super::settings::Checks;
use super::{arguments, callee_of};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::server::middleware::front::of_context;
use crate::client_server::server::middleware::Changes;
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};

/// The body and the answer may be others.
pub(super) const FIELDS: Changes = Changes {
    methods: false,
    needs: true,
    gives: true,
};

/// The answer may be another one.
pub(super) const ANSWER: Changes = Changes {
    methods: false,
    needs: false,
    gives: true,
};

/// Packages whose guards only let a request through or refuse it.
fn only_guards(specifier: &str) -> bool {
    matches!(
        specifier,
        "@nestjs/passport"
            | "@nestjs/throttler"
            | "nestjs-throttler"
            | "nest-keycloak-connect"
            | "nest-access-control"
    )
}

/// The class, or the package, behind `Guard`, `new Guard()` and `AuthGuard("jwt")`.
enum Behind {
    Package,
    Class(At),
    NotShown,
}

fn behind(program: &Program<'_>, given: At) -> Behind {
    let of = |value: Value<'_>| match value {
        Value::Outside(o) if only_guards(o.specifier) => Behind::Package,
        Value::Code(class) if is_class(program.kind(class)) => Behind::Class(class),
        _ => Behind::NotShown,
    };
    match program.value(given) {
        Value::Code(call) if matches!(program.kind(call), "call_expression" | "new_expression") => {
            callee_of(program, call).map_or(Behind::NotShown, |c| of(program.value(c)))
        }
        Value::Instance(class) => Behind::Class(class),
        value => of(value),
    }
}

/// What a guard changes.
pub(super) fn guard(program: &Program<'_>, given: At) -> Changes {
    match behind(program, given) {
        Behind::Package => Changes::default(),
        Behind::Class(class) => of_class(program, class).unwrap_or(FIELDS),
        Behind::NotShown => FIELDS,
    }
}

/// `None` when the class does something that is not known.
fn of_class(program: &Program<'_>, class: At) -> Option<Changes> {
    let module = program.module(class.file)?;
    let tree = &module.tree;
    let mut decides = false;
    let mut changes = Changes::default();
    for member in tree.children(tree.child(class.node, "body")?) {
        if !tree.is(member, "method_definition") {
            continue;
        }
        let method = At {
            file: class.file,
            node: member,
        };
        match plain_key(tree.text(tree.child(member, "name")?)) {
            "canActivate" => {
                decides = true;
                changes = changes.and(of_context(program, method, 0)?);
            }
            // The passport guard hands over the error, the user, a note and the context.
            "handleRequest" => changes = changes.and(of_context(program, method, 3)?),
            // They say which request is meant and what the sign-in is given.
            "getRequest" | "getAuthenticateOptions" | "getResponse" | "logIn" => return None,
            // A method of its own, which counts where it is called with the request.
            _ => {}
        }
    }
    match super::controllers::base_of(program, class) {
        Ok(None) => decides.then_some(changes),
        Ok(Some(_)) => None,
        Err(base) => matches!(behind(program, base), Behind::Package).then_some(changes),
    }
}

/// What an interceptor changes. Those of Nest itself write the answer anew at most.
pub(super) fn interceptor(program: &Program<'_>, given: At) -> Changes {
    let named = match program.value(given) {
        Value::Code(call) if matches!(program.kind(call), "call_expression" | "new_expression") => {
            callee_of(program, call).map(|c| program.value(c))
        }
        value => Some(value),
    };
    match named {
        Some(Value::Outside(o)) if o.specifier.starts_with("@nestjs/") => ANSWER,
        _ => FIELDS,
    }
}

pub(super) fn all(
    program: &Program<'_>,
    given: &[At],
    one: fn(&Program<'_>, At) -> Changes,
) -> Changes {
    given.iter().fold(Changes::default(), |changes, at| {
        changes.and(one(program, *at))
    })
}

/// `{ provide: APP_GUARD, useClass: Own }` and its likes for interceptors and pipes: they work on
/// every route.
pub(super) fn provided(
    program: &Program<'_>,
    file: FileId,
    changes: &mut Changes,
    checks: &mut Option<Checks>,
) {
    let Some(module) = program.module(file) else {
        return;
    };
    let tree = &module.tree;
    if !tree.text(tree.root()).contains("APP_") {
        return;
    }
    for node in tree.subtree(tree.root()) {
        if !matches!(
            tree.kind(node),
            "identifier" | "shorthand_property_identifier" | "member_expression"
        ) {
            continue;
        }
        let up = tree.parent(node);
        if !tree.text(node).contains("APP_") && !tree.is(up, "pair")
            || matches!(tree.kind(up), "import_specifier" | "member_expression")
        {
            continue;
        }
        let at = At { file, node };
        let name = match program.value(at) {
            Value::Outside(o) if o.specifier == "@nestjs/core" => o.path.last().copied(),
            _ => None,
        };
        let Some(name) =
            name.filter(|n| matches!(*n, "APP_GUARD" | "APP_INTERCEPTOR" | "APP_PIPE"))
        else {
            continue;
        };
        // The class, when it stands in the provider that is written here.
        let is_provided = tree.is(up, "pair")
            && tree
                .child(up, "key")
                .is_some_and(|k| plain_key(tree.text(k)) == "provide");
        let class = is_provided
            .then(|| At {
                file,
                node: tree.parent(up),
            })
            .and_then(|object| match setting(program, object, "useClass") {
                Slot::Code(at) => Some(at),
                _ => None,
            });
        match (name, class) {
            ("APP_GUARD", Some(class)) => *changes = changes.and(guard(program, class)),
            ("APP_INTERCEPTOR", Some(class)) => {
                *changes = changes.and(interceptor(program, class));
            }
            ("APP_PIPE", _) => *checks = Some(Checks::NotShown),
            _ => *changes = changes.and(FIELDS),
        }
    }
}

/// The arguments of a decorator or of `app.useGlobalGuards(...)`.
pub(super) fn of_call(
    program: &Program<'_>,
    call: At,
    one: fn(&Program<'_>, At) -> Changes,
) -> Changes {
    let given = arguments(program, call);
    if given.iter().any(|g| program.kind(*g) == "spread_element") {
        return FIELDS;
    }
    all(program, &given, one)
}

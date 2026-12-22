//! What a function that stands in front of the routes does: pass the request on, refuse it or
//! answer it itself, and what it changes on the way. What is not shown is said to be so, never
//! taken as harmless.

pub(crate) mod front;
pub(crate) mod known;

use std::collections::BTreeSet;

use self::front::{calls_of_given, front, hands_same_request};
use self::known::{changes_of, known_package, package_behind, wraps_a_function};
use super::reply::Style;
use super::{Methods, OpenReason, Route};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Outside, Program, Value};

/// What something in front of the handlers may change for the addresses behind it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    /// A request may arrive with another method.
    pub(crate) methods: bool,
    /// The body may hold other names than the app sends.
    pub(crate) needs: bool,
    /// The answer may hold other names than the handler writes.
    pub(crate) gives: bool,
}

impl Changes {
    pub(crate) const ALL: Changes = Changes {
        methods: true,
        needs: true,
        gives: true,
    };

    pub(crate) fn and(self, other: Changes) -> Changes {
        Changes {
            methods: self.methods | other.methods,
            needs: self.needs | other.needs,
            gives: self.gives | other.gives,
        }
    }

    /// Say of `route` what is no longer shown.
    pub(crate) fn apply(self, route: &mut Route) {
        if self.methods {
            route.methods = Methods::NotShown;
        }
        self.apply_to_fields(&mut route.needs, &mut route.gives);
    }

    /// A name the handler asks for is no proof that the app must send it, so none is left. A
    /// name it gives may still arrive.
    pub(crate) fn apply_to_fields(self, needs: &mut Fields, gives: &mut Fields) {
        if self.needs {
            *needs = Fields::not_shown();
        }
        if self.gives {
            gives.complete = false;
        }
    }
}

/// What a middleware does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Every request reaches what is behind it, or gets an error or the way to the sign-in.
    PassesOn(Changes),
    /// It answers every request that reaches it.
    Answers(At),
    NotShown(OpenReason),
}

const NOT_READ: Verdict = Verdict::NotShown(OpenReason::NotRead);
const HARMLESS: Verdict = Verdict::PassesOn(Changes {
    methods: false,
    needs: false,
    gives: false,
});

/// Judge one argument of `use`.
pub(crate) fn judge(program: &Program<'_>, argument: At, style: Style) -> Verdict {
    judge_in(program, argument, style, MAX_FOLLOW)
}

fn judge_in(program: &Program<'_>, argument: At, style: Style, left: usize) -> Verdict {
    let Some(left) = left.checked_sub(1) else {
        return NOT_READ;
    };
    match program.value(argument) {
        Value::Outside(outside) => of_package(program, None, &outside),
        // `const files = inWorker ? undefined : serveStatic(...)`.
        Value::Absent => HARMLESS,
        Value::Code(at) if is_function(program.kind(at)) => function(program, at, style),
        Value::Code(at) if program.kind(at) == "call_expression" => {
            let Some(module) = program.module(at.file) else {
                return NOT_READ;
            };
            let here = |node| At {
                file: at.file,
                node,
            };
            if let Some(outside) = package_behind(program, at) {
                // `every(a, b)` and `except("/open", a)`: what they hold decides.
                if outside.specifier == "hono/combine" {
                    let held = module.arguments(at.node).into_iter().filter(|a| {
                        !matches!(module.tree.kind(*a), "string" | "template_string" | "array")
                    });
                    return either(held.map(|a| judge_in(program, here(a), style, left)));
                }
                // `createMiddleware(check)` and `asyncHandler(check)`.
                if wraps_a_function(outside.specifier) {
                    let held = module.arguments(at.node).into_iter();
                    return either(held.map(|a| judge_in(program, here(a), style, left)));
                }
                return of_package(program, Some(at), &outside);
            }
            // `check.bind(auth)`.
            let called = module.tree.child(at.node, "function");
            let bound = called.filter(|f| {
                module
                    .tree
                    .child(*f, "property")
                    .is_some_and(|p| module.tree.text(p) == "bind")
            });
            if let Some(object) = bound.and_then(|f| module.tree.child(f, "object")) {
                return judge_in(program, here(object), style, left);
            }
            // `requireRole("admin")` of the repository gives the middleware back.
            let Some(maker) = program.callee(at) else {
                return NOT_READ;
            };
            let returns = program.returns(maker);
            either(returns.iter().map(|r| match program.value(*r) {
                Value::Code(inner) if is_function(program.kind(inner)) => {
                    let given = calls_of_given(program, maker, inner);
                    if given.is_empty() {
                        function(program, inner, style)
                    } else {
                        around(program, at, inner, &given, style, left)
                    }
                }
                _ => judge_in(program, *r, style, left),
            }))
        }
        // `isTest ? open : check` and `given ?? standard`.
        Value::Code(at) => {
            let Some(module) = program.module(at.file) else {
                return NOT_READ;
            };
            let parts = match program.kind(at) {
                "ternary_expression" => ["consequence", "alternative"],
                "binary_expression" => ["left", "right"],
                _ => return NOT_READ,
            };
            either(parts.iter().map(|part| {
                module.tree.child(at.node, part).map_or(NOT_READ, |node| {
                    let at = At {
                        file: at.file,
                        node,
                    };
                    judge_in(program, at, style, left)
                })
            }))
        }
        _ => NOT_READ,
    }
}

/// `catchErrors(check)`: `inner` is what the helper gives back, and what it was given at `call`
/// is called in there.
fn around(
    program: &Program<'_>,
    call: At,
    inner: At,
    given: &[(At, usize)],
    style: Style,
    left: usize,
) -> Verdict {
    let hands_on = |c: At| given.iter().any(|(call, _)| *call == c);
    let front = front(program, inner, style, &hands_on);
    if let Some(why) = front.hidden {
        return Verdict::NotShown(why);
    }
    let same_request = given
        .iter()
        .all(|(call, _)| hands_same_request(program, inner, *call));
    if front.answers || !same_request {
        return NOT_READ;
    }
    let arguments = program
        .module(call.file)
        .map(|m| m.arguments(call.node))
        .unwrap_or_default();
    let mut changes = front.changes;
    for index in given
        .iter()
        .map(|(_, index)| *index)
        .collect::<BTreeSet<_>>()
    {
        let verdict = arguments.get(index).map_or(NOT_READ, |node| {
            let at = At {
                file: call.file,
                node: *node,
            };
            judge_in(program, at, style, left)
        });
        match verdict {
            Verdict::PassesOn(more) => changes = changes.and(more),
            Verdict::NotShown(why) => return Verdict::NotShown(why),
            Verdict::Answers(_) => return NOT_READ,
        }
    }
    Verdict::PassesOn(changes)
}

/// The verdict on something that may be any of several: harmless only when all of them are.
fn either(all: impl Iterator<Item = Verdict>) -> Verdict {
    let all: Vec<Verdict> = all.collect();
    match all.as_slice() {
        [only] => *only,
        [] => NOT_READ,
        _ => all
            .iter()
            .try_fold(Changes::default(), |sum, one| match one {
                Verdict::PassesOn(changes) => Some(sum.and(*changes)),
                _ => None,
            })
            .map_or(NOT_READ, Verdict::PassesOn),
    }
}

fn of_package(program: &Program<'_>, call: Option<At>, outside: &Outside<'_>) -> Verdict {
    let specifier = outside.specifier;
    let member = outside.path.iter().rfind(|p| **p != "default");
    let helper = matches!(
        (specifier, member),
        (
            "express",
            Some(&("json" | "urlencoded" | "text" | "raw" | "static"))
        )
    );
    // Read 2026-12-22 in
    // https://github.com/clerk/javascript/blob/main/packages/express/src/authenticateRequest.ts:
    // it hands on, redirects or refuses. With `frontendApiProxy` it answers below a path.
    let is_clerk = (specifier, member) == ("@clerk/express", Some(&"clerkMiddleware"))
        && call.is_some_and(|call| hands_on_only(program, call));
    if helper || is_clerk || known_package(outside) {
        Verdict::PassesOn(changes_of(program, call, specifier, member.copied()))
    } else {
        NOT_READ
    }
}

fn hands_on_only(program: &Program<'_>, call: At) -> bool {
    let given = program
        .module(call.file)
        .map(|m| m.arguments(call.node))
        .unwrap_or_default();
    given.iter().all(|node| {
        let options = At {
            file: call.file,
            node: *node,
        };
        matches!(setting(program, options, "frontendApiProxy"), Slot::Absent)
    })
}

/// A function of the repository.
fn function(program: &Program<'_>, at: At, style: Style) -> Verdict {
    let parameters = program.module(at.file).map_or(0, |module| {
        module
            .tree
            .child(at.node, "parameters")
            .map_or(1, |list| module.tree.children(list).count())
    });
    // `(error, req, res, next)` runs for errors only.
    if style == Style::Express && parameters == 4 {
        return HARMLESS;
    }
    let front = front(program, at, style, &|_| false);
    match front.hidden {
        Some(why) => Verdict::NotShown(why),
        None if front.answers && (front.passes_on || front.by_helper) => NOT_READ,
        None if front.answers => Verdict::Answers(at),
        None => Verdict::PassesOn(front.changes),
    }
}

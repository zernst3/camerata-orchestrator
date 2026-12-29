//! What is done with a router and is not read as a registration.
//!
//! The registrations are found by their form. This is the other side: every use of a router is
//! followed, and each one that is neither a registration nor known to add nothing opens the
//! server. `app[method]("/x", handler)`, `const add = app.get.bind(app)` and a router given to
//! code that is not shown all end here, so no address can be missing without a word.

use super::effects::Effect;
use super::served::only_in_development;
use super::{created, gives_router_back, is_dev_proxy, Key, Kind, Routers, Shown, What, VERBS};
use crate::client_server::app::flow::{self, Act, Reach, Start, ANY};
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::MAX_ROUTER_USES;
use crate::client_server::server::middleware::front::{front, owner_of_request};
use crate::client_server::server::middleware::known::{known_package, package_behind};
use crate::client_server::server::middleware::Changes;
use crate::client_server::server::pattern::Pattern;
use crate::client_server::server::reply::Style;
use crate::client_server::server::OpenReason;
use crate::client_server::syntax::{At, Value};

const REACH: Reach = Reach {
    everywhere: true,
    copies: false,
    steps: MAX_ROUTER_USES,
};

/// Calls on a router that add no address and change nothing on the way.
pub(super) fn is_quiet(member: &str) -> bool {
    matches!(
        member,
        "set"
            | "enable"
            | "disable"
            | "enabled"
            | "disabled"
            | "engine"
            | "listen"
            | "close"
            | "ready"
            | "after"
            | "inject"
            | "once"
            | "emit"
            | "off"
            | "address"
            | "addListener"
            | "removeListener"
            | "removeAllListeners"
            | "setMaxListeners"
            | "path"
            | "render"
            | "decorate"
            | "decorateRequest"
            | "decorateReply"
            | "hasDecorator"
            | "hasRequestDecorator"
            | "hasReplyDecorator"
            | "hasPlugin"
            | "hasRoute"
            | "findRoute"
            | "addSchema"
            | "getSchema"
            | "getSchemas"
            | "setErrorHandler"
            | "errorHandler"
            | "setSchemaErrorFormatter"
            | "addHttpMethod"
            | "printRoutes"
            | "printPlugins"
            | "withTypeProvider"
            | "swagger"
            | "addresses"
            | "onError"
            | "fire"
            | "fetch"
            | "request"
            | "basePath"
            | "getOpenAPIDocument"
            | "getOpenAPI31Document"
            | "toString"
    )
}

/// Parts of a router that can add an address.
fn is_own_part(part: &str) -> bool {
    registers(part)
        || matches!(
            part,
            ANY | "handle" | "fetch" | "router" | "_router" | "getPath" | "routes"
        )
}

fn registers(member: &str) -> bool {
    VERBS.contains(&member)
        || matches!(
            member,
            ANY | "use"
                | "route"
                | "register"
                | "on"
                | "mount"
                | "push"
                | "unshift"
                | "bind"
                | "call"
                | "apply"
        )
}

/// Members that answer the address they get and that are not read: the other methods Express,
/// Fastify and Hono know from Node, and the document pages of Hono's OpenAPI router.
fn answers_an_address(member: &str) -> bool {
    matches!(
        member,
        "acl"
            | "bind"
            | "checkout"
            | "connect"
            | "copy"
            | "link"
            | "lock"
            | "m-search"
            | "merge"
            | "mkactivity"
            | "mkcalendar"
            | "mkcol"
            | "move"
            | "notify"
            | "propfind"
            | "proppatch"
            | "purge"
            | "query"
            | "rebind"
            | "report"
            | "search"
            | "source"
            | "subscribe"
            | "trace"
            | "unbind"
            | "unlink"
            | "unlock"
            | "unsubscribe"
            | "doc"
            | "doc31"
    )
}

/// Parts of a router that hold no address.
fn is_quiet_part(part: &str) -> bool {
    is_quiet(part)
        || matches!(
            part,
            "locals"
                | "log"
                | "server"
                | "settings"
                | "jwt"
                | "db"
                | "config"
                | "websocketServer"
                | "io"
                | "openAPIRegistry"
                | "pluginName"
                | "prefix"
                | "version"
                | "mountpath"
                | "fetch"
                | "request"
                | "handle"
                | "then"
        )
}

impl<'s> Routers<'_, 's> {
    pub(super) fn unread_uses(&self, key: &Key<'s>, kind: Kind) -> Vec<Effect<'s>> {
        if let Some(known) = self.audits.borrow().get(key) {
            return known.clone();
        }
        let effects = self.audit(key, kind);
        self.audits
            .borrow_mut()
            .insert(key.clone(), effects.clone());
        effects
    }

    fn audit(&self, key: &Key<'s>, kind: Kind) -> Vec<Effect<'s>> {
        let program = self.program;
        let mut out = Vec::new();
        let mut starts = match &key.param {
            None => {
                out.extend(self.of_options(key.at));
                vec![Start::Made(key.at)]
            }
            Some((index, path)) if path.is_empty() => vec![Start::Param(key.at, *index)],
            // A key of an object: the walk from the router itself gets there.
            Some(_) => return out,
        };
        // `const app = new Hono().get(...)`: the last call of a chain stands for the router.
        for call in self.calls.get(key).into_iter().flatten() {
            let What::Member(name) = call.what else {
                continue;
            };
            let is_used = program.module(call.call.file).is_some_and(|m| {
                let up = m.tree.parent(call.call.node);
                !matches!(
                    m.tree.kind(up),
                    "expression_statement" | "member_expression"
                )
            });
            if is_used && gives_router_back(name) && call.view.route.is_none() {
                starts.push(Start::Made(call.call));
            }
        }
        for one in &flow::uses(program, &starts, REACH).uses {
            let part = one.path.first().copied();
            let place = match one.act {
                Act::Called(at) | Act::Replaced(at) => Some(at),
                Act::Leaves(at) | Act::Written(at) => at,
                Act::Copied => None,
            };
            if place.is_some_and(|at| {
                only_in_development(program, at) || is_dev_proxy(program.path(at.file))
            }) {
                continue;
            }
            let at = match one.act {
                Act::Copied | Act::Replaced(_) => continue,
                Act::Called(call) if !one.path.is_empty() && self.read.contains(&call) => continue,
                Act::Leaves(Some(call)) if self.read.contains(&call) => {
                    continue;
                }
                // `app(req, res)`, `app.handle(req, res)` and `app.fetch(request)`.
                Act::Called(call) if matches!(one.path[..], [] | ["handle" | "fetch"]) => {
                    let style = if part == Some("fetch") {
                        Style::Web
                    } else {
                        Style::Express
                    };
                    if self.is_handed_on(call, style) {
                        continue;
                    }
                    Some(call)
                }
                Act::Called(call) => match one.path.as_slice() {
                    [name] if is_quiet(name) => continue,
                    [first, _, ..] if is_quiet_part(first) => continue,
                    // `fastify.mailer.send(...)`: a part the framework does not have was put
                    // there by the app, and it is no router unless it registers like one.
                    [first, .., last] if !is_own_part(first) && !registers(last) => continue,
                    [name] if self.is_decoration(name) => continue,
                    [ANY] => {
                        out.extend(self.at_its_path(call, kind));
                        continue;
                    }
                    [name] => {
                        out.extend(self.unread(name, call, kind));
                        continue;
                    }
                    _ => Some(call),
                },
                // `app.response.json = ...`: every request or answer of the app is made from it.
                Act::Written(_)
                    if kind == Kind::Express && matches!(part, Some("request" | "response")) =>
                {
                    out.push(Effect::Changed {
                        below: Pattern::default(),
                        changes: Changes::ALL,
                    });
                    continue;
                }
                Act::Written(value) => {
                    let registers = part.is_none_or(is_own_part);
                    if !registers {
                        continue;
                    }
                    value
                }
                Act::Leaves(call) => {
                    let known = call.and_then(|c| package_behind(program, c));
                    if part.is_some_and(|p| is_quiet_part(p) || !is_own_part(p))
                        || known.is_some_and(|o| known_package(&o))
                    {
                        continue;
                    }
                    call
                }
            };
            out.extend(Effect::lost(Pattern::default(), OpenReason::NotRead, at));
        }
        out
    }

    /// Whether `name` is a function the app put on its server with `decorate`. What it does with
    /// the server is read where it is written, unless it takes it from `this`.
    pub(super) fn is_decoration(&self, name: &str) -> bool {
        self.decorations.get(name).is_some_and(|all| {
            all.iter().all(|at| {
                let Value::Code(function) = self.program.value(*at) else {
                    return false;
                };
                self.program
                    .module(function.file)
                    .is_some_and(|m| !m.tree.subtree(function.node).any(|n| m.tree.is(n, "this")))
            })
        })
    }

    /// Whether the function around a call of the server hands it each request as it came and
    /// answers none itself.
    fn is_handed_on(&self, call: At, style: Style) -> bool {
        let program = self.program;
        let around = program.module(call.file).and_then(|m| {
            Some(At {
                file: call.file,
                node: m.function_of(call.node)?,
            })
        });
        if around.is_none() {
            return true;
        }
        let Some(function) = owner_of_request(program, call) else {
            return false;
        };
        let hands_on = |c: At| c == call || self.hands_to_server(c);
        let front = front(program, function, style, &hands_on);
        front.hidden.is_none() && !front.answers
    }

    /// What a member that is not read does: it answers the address it gets, or it is not known and
    /// may do anything.
    pub(super) fn unread(&self, member: &str, call: At, kind: Kind) -> Vec<Effect<'s>> {
        if answers_an_address(member) {
            self.at_its_path(call, kind)
        } else {
            Effect::lost(Pattern::default(), OpenReason::NotRead, Some(call))
        }
    }

    /// A registration in a form that is not read: it opens the server below its address.
    fn at_its_path(&self, call: At, kind: Kind) -> Vec<Effect<'s>> {
        let first = self.program.module(call.file).and_then(|m| {
            m.arguments(call.node).first().map(|node| At {
                file: call.file,
                node: *node,
            })
        });
        match first {
            Some(first) if self.is_path(first) => self
                .paths(first, kind.dialect())
                .into_iter()
                .map(|p| match p {
                    Shown::Whole(below) | Shown::Start(below) => Effect::Open {
                        below,
                        why: OpenReason::NotRead,
                        at: Some(call),
                    },
                })
                .collect(),
            _ => Effect::lost(Pattern::default(), OpenReason::NotRead, Some(call)),
        }
    }

    /// `fastify({ rewriteUrl })` and `new Hono({ getPath })` choose the address themselves, and
    /// `querystringParser` the names in the query. Read 2026-12-22 on
    /// https://github.com/fastify/fastify/blob/main/docs/Reference/Server.md.
    fn of_options(&self, made: At) -> Vec<Effect<'s>> {
        let program = self.program;
        let (address, names): (&[&'static str], &[&'static str]) = match created(program, made) {
            Some((Kind::Fastify, _)) => (
                &["rewriteUrl", "serverFactory", "defaultRoute"],
                &["querystringParser"],
            ),
            Some((Kind::Hono, _)) => (&["getPath"], &[]),
            _ => return Vec::new(),
        };
        let options = program.module(made.file).and_then(|m| {
            m.arguments(made.node).first().map(|node| At {
                file: made.file,
                node: *node,
            })
        });
        let Some(options) = options else {
            return Vec::new();
        };
        let is_given = |key: &&'static str| !matches!(setting(program, options, key), Slot::Absent);
        if address.iter().any(is_given) {
            return Effect::lost(Pattern::default(), OpenReason::Rewrites, Some(made));
        }
        if names.iter().any(is_given) {
            return Effect::changed(Changes {
                needs: true,
                ..Changes::default()
            });
        }
        Vec::new()
    }
}

impl<'s> Effect<'s> {
    /// Something is done that is not read: it may answer more, and change what the other routes
    /// get.
    pub(super) fn lost(below: Pattern, why: OpenReason, at: Option<At>) -> Vec<Self> {
        vec![
            Effect::Open {
                below: below.clone(),
                why,
                at,
            },
            Effect::Changed {
                below,
                changes: Changes::ALL,
            },
        ]
    }
}

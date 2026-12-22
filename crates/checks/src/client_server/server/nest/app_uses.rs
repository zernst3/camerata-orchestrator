//! What is done with the app of Nest: each use of it is one that is known, or the app may answer
//! more than the map lists.

use super::settings::{is_app, is_app_type, Settings};
use super::{arguments, callee_of};
use crate::client_server::app::flow::{self, Act, Reach, Start};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::{MAX_FOLLOW, MAX_USES};
use crate::client_server::server::middleware::known::known_package;
use crate::client_server::server::middleware::{judge, Changes, Verdict};
use crate::client_server::server::pattern::{Dialect, Part, Pattern};
use crate::client_server::server::reply::Style;
use crate::client_server::server::routers::{paths, Shown};
use crate::client_server::server::{OpenReason, Opening};
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::{At, Program, Value};
use crate::client_server::text::Reader;
use crate::client_server::Place;

const REACH: Reach = Reach {
    everywhere: true,
    copies: false,
    steps: MAX_USES,
};

/// `app.useWebSocketAdapter(new WsAdapter(app))` of Nest answers sockets and no address.
fn is_socket_adapter(program: &Program<'_>, call: At) -> bool {
    program.kind(call) == "new_expression"
        && callee_of(program, call).is_some_and(|c| {
            matches!(program.value(c), Value::Outside(o)
                if matches!(o.specifier, "@nestjs/platform-ws" | "@nestjs/platform-socket.io"))
        })
}

/// Every use of the app that is no call `read` knows may do anything to it.
pub(super) fn audit(program: &Program<'_>, starts: &[At], settings: &mut Settings) {
    for start in starts {
        let mut unknown = false;
        for one in &flow::uses(program, &[Start::Made(*start)], REACH).uses {
            let is_read = match (one.path.as_slice(), one.act) {
                ([_], Act::Called(call)) => {
                    member_call(program, call).is_some_and(|(object, _)| is_app(program, object))
                }
                ([], Act::Leaves(Some(call))) => {
                    is_socket_adapter(program, call)
                        || arguments(program, call).iter().any(|a| is_app(program, *a))
                }
                (_, Act::Replaced(_)) => true,
                _ => false,
            };
            unknown |= !is_read;
        }
        if unknown {
            settings.lost(program, *start);
        }
    }
}

impl Settings {
    pub(super) fn open(&mut self, program: &Program<'_>, below: Pattern, at: At) {
        self.opens.push(Opening::new(
            below,
            OpenReason::NotRead,
            Some(Place::of(program, at)),
        ));
    }

    /// It is not known what `at` does to the app.
    pub(super) fn lost(&mut self, program: &Program<'_>, at: At) {
        self.open(program, Pattern::default(), at);
        self.changes = Changes::ALL;
    }

    /// A function in front of the routes: what it does decides. What it changes counts for every
    /// route, whichever addresses it stands on.
    pub(super) fn in_front(
        &mut self,
        program: &Program<'_>,
        below: Vec<Shown>,
        function: At,
        at: At,
    ) {
        match judge(program, function, Style::Express) {
            Verdict::PassesOn(changes) => self.changes = self.changes.and(changes),
            Verdict::Answers(_) => self.open_all(program, below, at),
            Verdict::NotShown(_) => {
                self.open_all(program, below, at);
                self.changes = Changes::ALL;
            }
        }
    }

    pub(super) fn open_all(&mut self, program: &Program<'_>, below: Vec<Shown>, at: At) {
        for below in below {
            let (Shown::Whole(below) | Shown::Start(below)) = below;
            self.open(program, below, at);
        }
    }
}

/// `app.<member>(...)`.
pub(super) fn on_app(program: &Program<'_>, call: At, member: &str, settings: &mut Settings) {
    let given = arguments(program, call);
    match member {
        "use" => {
            let (below, rest) = match given.split_first() {
                Some((first, rest)) if !rest.is_empty() && is_text(program, *first) => {
                    (paths(program, *first, Dialect::Express), rest)
                }
                _ => (vec![Shown::Whole(Pattern::default())], given.as_slice()),
            };
            for function in rest {
                settings.in_front(program, below.clone(), *function, call);
            }
        }
        // A plugin of Fastify.
        "register" => {
            let known = given.first().is_some_and(
                |plugin| matches!(program.loaded(*plugin), Value::Outside(o) if known_package(&o)),
            );
            if !known {
                settings.lost(program, call);
            }
        }
        "getHttpAdapter" | "getHttpServer" => {
            if hands_out_the_server(program, call) {
                settings.lost(program, call);
            }
        }
        "get" | "resolve" => {
            let is_host = given.first().is_some_and(|g| {
                matches!(program.value(*g), Value::Outside(o) if o.path.last() == Some(&"HttpAdapterHost"))
            });
            if is_host && hands_out_the_server(program, call) {
                settings.lost(program, call);
            }
        }
        "useGlobalFilters"
        | "useStaticAssets"
        | "setBaseViewsDir"
        | "setViewEngine"
        | "setLocal"
        | "engine"
        | "set"
        | "enable"
        | "disable"
        | "enableCors"
        | "enableShutdownHooks"
        | "useLogger"
        | "flushLogs"
        | "useBodyParser"
        | "registerParserMiddleware"
        | "useWebSocketAdapter"
        | "connectMicroservice"
        | "startAllMicroservices"
        | "getMicroservices"
        | "getUrl"
        | "select"
        | "registerRequestByContextId"
        | "init"
        | "listen"
        | "close" => {}
        // An app hands every other name to the server below it: `app.post("/x", ...)`.
        _ => settings.lost(program, call),
    }
}

fn is_text(program: &Program<'_>, at: At) -> bool {
    !Reader::new(program).read(at).iter().all(|t| {
        t.iter()
            .all(|p| !matches!(p, crate::client_server::text::Piece::Text(_)))
    })
}

/// Whether what `app.getHttpAdapter()` and its likes give is used for more than its name, its
/// settings and the filter for errors.
fn hands_out_the_server(program: &Program<'_>, call: At) -> bool {
    let mut open = vec![call];
    for _ in 0..MAX_FOLLOW {
        let Some(at) = open.pop() else {
            return false;
        };
        for one in &flow::uses(program, &[Start::Made(at)], REACH).uses {
            let path = match one.path.as_slice() {
                ["httpAdapter", rest @ ..] => rest,
                path => path,
            };
            match (path, one.act) {
                (["getInstance" | "getHttpServer"], Act::Called(inner)) => open.push(inner),
                (
                    ["getType" | "getRequestHostname" | "set" | "enable" | "disable" | "setTimeout"
                    | "address"],
                    Act::Called(_),
                )
                | (
                    ["keepAliveTimeout" | "headersTimeout" | "requestTimeout" | "timeout"],
                    Act::Written(_),
                ) => {}
                // `app.useGlobalFilters(new AllErrors(adapter))` answers what no route does.
                ([], Act::Leaves(Some(filter))) if is_filter(program, filter) => {}
                _ => return true,
            }
        }
    }
    true
}

/// Whether `call` is `new Filter(...)` in the arguments of `useGlobalFilters`.
fn is_filter(program: &Program<'_>, call: At) -> bool {
    let Some(module) = program.module(call.file) else {
        return false;
    };
    let tree = &module.tree;
    let list = tree.parent(call.node);
    let outer = At {
        file: call.file,
        node: tree.parent(list),
    };
    tree.is(call.node, "new_expression")
        && tree.is(list, "arguments")
        && member_call(program, outer).is_some_and(|(_, member)| member == "useGlobalFilters")
}

/// `consumer.apply(LoggerMiddleware, helmet()).forRoutes("cats")`: where it stands is not read,
/// so one that may answer opens the whole server.
pub(super) fn applied(program: &Program<'_>, call: At, settings: &mut Settings) {
    let mut at = call;
    for _ in 0..MAX_FOLLOW {
        let Some((object, member)) = member_call(program, at) else {
            break;
        };
        if member != "apply" {
            at = object;
            continue;
        }
        for given in arguments(program, at) {
            let function = match program.value(given) {
                Value::Code(class) if is_class(program.kind(class)) => {
                    match program.member_of(Value::Code(class), "use") {
                        Value::Code(method) => method,
                        _ => {
                            settings.lost(program, call);
                            continue;
                        }
                    }
                }
                _ => given,
            };
            let below = vec![Shown::Whole(Pattern::default())];
            settings.in_front(program, below, function, call);
        }
        return;
    }
    settings.lost(program, call);
}

/// The app handed to a function: Swagger adds its pages, a function of the repository is read by
/// its own calls on the app, and anything else may add addresses.
pub(super) fn hands_on(program: &Program<'_>, call: At, settings: &mut Settings) {
    let given = arguments(program, call);
    let Some(index) = given.iter().position(|a| is_app(program, *a)) else {
        return;
    };
    let Some(callee) = callee_of(program, call) else {
        return;
    };
    match program.value(callee) {
        Value::Outside(o) if o.specifier == "@nestjs/swagger" => {
            if o.path.last() == Some(&"setup") {
                swagger(program, call, &given, settings);
            }
        }
        Value::Code(function) => {
            let Some(module) = program.module(function.file) else {
                settings.lost(program, call);
                return;
            };
            let parameter = module
                .tree
                .child(function.node, "parameters")
                .and_then(|list| module.tree.children(list).nth(index));
            let known = parameter.is_some_and(|p| {
                let text = module.tree.text(p);
                is_app_type(text) || text.split([':', '?', ' ', '=']).next() == Some("app")
            });
            if !known {
                settings.lost(program, call);
            }
        }
        _ if is_socket_adapter(program, call) => {}
        _ => settings.lost(program, call),
    }
}

/// `SwaggerModule.setup("docs", app, document)` serves `/docs`, `/docs-json` and `/docs-yaml`
/// (read 2026-12-22 on https://docs.nestjs.com/openapi/introduction).
fn swagger(program: &Program<'_>, call: At, given: &[At], settings: &mut Settings) {
    let Some(first) = given.first() else {
        return;
    };
    let mut pages = Vec::new();
    for page in paths(program, *first, Dialect::Express) {
        if let Shown::Whole(Pattern(parts)) = &page {
            if let Some((Part::Text(last), before)) = parts.split_last() {
                for ending in ["-json", "-yaml"] {
                    let mut own = before.to_vec();
                    own.push(Part::Text(format!("{last}{ending}")));
                    pages.push(Shown::Whole(Pattern(own)));
                }
            }
        }
        pages.push(page);
    }
    if let Some(options) = given.get(3) {
        for key in ["jsonDocumentUrl", "yamlDocumentUrl"] {
            match setting(program, *options, key) {
                Slot::Absent => {}
                Slot::Code(at) => pages.extend(paths(program, at, Dialect::Express)),
                _ => pages.push(Shown::Start(Pattern::default())),
            }
        }
        // Below the global prefix as well: where exactly is of no use to know.
        if !matches!(setting(program, *options, "useGlobalPrefix"), Slot::Absent) {
            pages.push(Shown::Start(Pattern::default()));
        }
    }
    settings.open_all(program, pages, call);
}

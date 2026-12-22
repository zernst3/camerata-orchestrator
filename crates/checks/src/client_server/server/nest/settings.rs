//! What the start of a Nest app sets: the global prefix, the versions in the address, and
//! whatever is put on the app itself.

use super::controllers::Version;
use super::{arguments, callee_of, guards, of_nest, shares};
use crate::client_server::app::flow::{self, Act, Reach, Start};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::{MAX_FOLLOW, MAX_SCOPES, MAX_USES};
use crate::client_server::server::middleware::known::known_package;
use crate::client_server::server::middleware::{judge, Changes, Verdict};
use crate::client_server::server::pattern::{Dialect, Part, Pattern};
use crate::client_server::server::reply::Style;
use crate::client_server::server::routers::{paths, Shown};
use crate::client_server::server::{Methods, OpenReason, Opening};
use crate::client_server::syntax::module::is_class;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{plain, Reader};
use crate::client_server::Place;

/// One reading of the global prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Prefix {
    pub(super) path: Shown,
    pub(super) except: Except,
}

/// The routes a global prefix leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Except {
    rules: Vec<(Pattern, Option<String>)>,
    /// A rule is not shown.
    may_hold_more: bool,
}

/// How versions stand in the address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Versioning {
    NotInAddress,
    /// `/v1`: the letters before the version, `None` when they are not shown.
    Uri {
        prefix: Option<String>,
        standard: Option<Version>,
    },
    NotShown,
}

#[derive(Debug)]
pub(super) struct Settings {
    pub(super) prefixes: Vec<Prefix>,
    pub(super) versionings: Vec<Versioning>,
    /// `ValidationPipe` checks every body, with nothing that lets a field be left out.
    pub(super) checks: Checks,
    /// What guards and interceptors for all routes may change about the fields.
    pub(super) around: Changes,
    pub(super) opens: Vec<Opening>,
    /// What stands in front of every route may change this.
    pub(super) changes: Changes,
}

/// Whether bodies are checked against their class for the whole app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Checks {
    /// By Nest's `ValidationPipe`.
    ByClass,
    /// By nothing, or by something that is not read.
    NotShown,
}

impl Settings {
    pub(super) fn known_prefixes(&self) -> Vec<Pattern> {
        self.prefixes
            .iter()
            .filter_map(|p| match &p.path {
                Shown::Whole(path) if !path.0.is_empty() => Some(path.clone()),
                _ => None,
            })
            .collect()
    }
}

impl Except {
    /// Whether a route is left out, or `None` when that is not shown. Nest compares the rule with
    /// the path as it is written, so `:id` in a route is one segment like any other.
    pub(super) fn leaves_out(&self, path: &Pattern, methods: &Methods) -> Option<bool> {
        let mut possible = self.may_hold_more;
        for (rule, method) in &self.rules {
            if !covers(&rule.0, &path.0) {
                continue;
            }
            match method {
                None => return Some(true),
                Some(named) if shares(methods, named) => return Some(true),
                // The rule names one method and the route answers more than its code shows.
                Some(_) => possible |= !matches!(methods, Methods::Of(_)),
            }
        }
        (!possible).then_some(false)
    }
}

/// Whether the rule `rule` takes in all of `path`.
fn covers(rule: &[Part], path: &[Part]) -> bool {
    // `reached[i]`: the rule up to here takes in the first `i` segments.
    let mut reached = vec![false; path.len() + 1];
    reached[0] = true;
    for part in rule {
        let mut next = vec![false; path.len() + 1];
        for i in 0..=path.len() {
            if !reached[i] {
                continue;
            }
            let one = path.get(i).is_some_and(|p| match part {
                Part::Text(_) => p == part,
                _ => true,
            });
            match part {
                Part::Text(_) | Part::One => {
                    if one {
                        next[i + 1] = true;
                    }
                }
                Part::Optional => {
                    next[i] = true;
                    if one {
                        next[i + 1] = true;
                    }
                }
                Part::Many => next[i + 1..].fill(true),
                Part::ManyOrNone => next[i..].fill(true),
            }
        }
        reached = next;
    }
    reached[path.len()]
}

/// Every `NestFactory.create(...)` in `files`.
pub(super) fn starts(program: &Program<'_>, files: &[FileId]) -> Vec<At> {
    let mut found = Vec::new();
    let mut listens: Vec<FileId> = Vec::new();
    for file in files {
        let Some(module) = program.module(*file) else {
            continue;
        };
        for node in &module.calls {
            let call = At {
                file: *file,
                node: *node,
            };
            if is_start(program, call) {
                found.push(call);
            } else if member_call(program, call).is_some_and(|(_, member)| member == "listen") {
                listens.push(*file);
            }
        }
    }
    // A script that fills the database makes an app as well and serves nothing.
    if found.iter().any(|s| listens.contains(&s.file)) {
        found.retain(|s| listens.contains(&s.file));
    }
    found
}

fn is_start(program: &Program<'_>, call: At) -> bool {
    let is_create = member_call(program, call).is_some_and(|(_, member)| member == "create");
    is_create
        && callee_of(program, call).is_some_and(|callee| {
            matches!(program.value(callee), Value::Outside(o)
                if o.specifier == "@nestjs/core" && o.path.contains(&"NestFactory"))
        })
}

/// Whether a parameter is written with the type of an app.
fn is_app_type(written: &str) -> bool {
    [
        "INestApplication",
        "NestExpressApplication",
        "NestFastifyApplication",
    ]
    .iter()
    .any(|name| written.contains(name))
}

/// Whether an expression is a Nest app: what `create` gives, or a parameter of its type or name.
fn is_app(program: &Program<'_>, at: At) -> bool {
    match program.value(at) {
        Value::Code(call) => is_start(program, call),
        Value::Param(file, param) => {
            if !param.path.is_empty() {
                return param.path.last() == Some(&"app");
            }
            let Some(module) = program.module(file) else {
                return false;
            };
            let tree = &module.tree;
            let list = tree.child(param.function, "parameters");
            let written = list
                .and_then(|l| tree.children(l).nth(param.index))
                .or_else(|| tree.child(param.function, "parameter"))
                .map_or("", |p| tree.text(p));
            let name = written.split([':', '?', ' ', '=']).next().unwrap_or("");
            name == "app" || is_app_type(written)
        }
        // `let app: INestApplication;` set later.
        Value::Unknown => program.text(at) == "app",
        _ => false,
    }
}

/// A call of `name` on the app, and whether it runs whenever the app starts.
struct Set {
    call: At,
    always: bool,
}

pub(super) fn read(program: &Program<'_>, starts: &[At], files: &[FileId]) -> Settings {
    let mut prefixes: Vec<Set> = Vec::new();
    let mut versions: Vec<Set> = Vec::new();
    let mut settings = Settings {
        prefixes: Vec::new(),
        versionings: Vec::new(),
        checks: Checks::NotShown,
        around: Changes::default(),
        opens: Vec::new(),
        changes: Changes::default(),
    };
    let mut pipes: Vec<At> = Vec::new();
    let mut provided: Option<Checks> = None;
    for file in files {
        let Some(module) = program.module(*file) else {
            continue;
        };
        guards::provided(program, *file, &mut settings.around, &mut provided);
        for node in &module.calls {
            let call = At {
                file: *file,
                node: *node,
            };
            let Some((object, member)) = member_call(program, call) else {
                hands_on(program, call, &mut settings);
                continue;
            };
            match member {
                "setGlobalPrefix" => prefixes.push(set(program, starts, call)),
                "enableVersioning" => versions.push(set(program, starts, call)),
                "useGlobalInterceptors" => {
                    let changes = guards::of_call(program, call, guards::interceptor);
                    settings.around = settings.around.and(changes);
                }
                "useGlobalGuards" => {
                    let changes = guards::of_call(program, call, guards::guard);
                    settings.around = settings.around.and(changes);
                }
                "useGlobalPipes" => pipes.extend(arguments(program, call)),
                "forRoutes" => applied(program, call, &mut settings),
                _ if is_app(program, object) => on_app(program, call, member, &mut settings),
                _ => hands_on(program, call, &mut settings),
            }
        }
    }
    settings.prefixes = readings(
        prefixes,
        starts.len(),
        |call| prefix(program, call),
        || Prefix {
            path: Shown::Whole(Pattern::default()),
            except: Except::default(),
        },
    );
    settings.versionings = readings(
        versions,
        starts.len(),
        |call| vec![versioning(program, call)],
        || Versioning::NotInAddress,
    );
    if let [only] = pipes.as_slice() {
        settings.checks = provided.unwrap_or_else(|| checks(program, *only));
    }
    audit(program, starts, &mut settings);
    settings
}

/// Every reading of a setting: each call that makes it, and none when it may not run.
fn readings<T: PartialEq>(
    calls: Vec<Set>,
    starts: usize,
    read: impl Fn(At) -> Vec<T>,
    none: impl Fn() -> T,
) -> Vec<T> {
    let mut all = Vec::new();
    if calls.iter().filter(|c| c.always).count() < starts {
        all.push(none());
    }
    for call in calls.into_iter().take(MAX_FOLLOW) {
        for one in read(call.call) {
            if !all.contains(&one) {
                all.push(one);
            }
        }
    }
    all
}

/// Whether a call runs whenever the app starts: it stands in the function that makes the app and
/// in no branch of it.
fn set(program: &Program<'_>, starts: &[At], call: At) -> Set {
    let always = program.module(call.file).is_some_and(|module| {
        let same = starts.iter().any(|s| {
            s.file == call.file && module.function_of(s.node) == module.function_of(call.node)
        });
        same && !in_a_branch(program, call)
    });
    Set { call, always }
}

fn in_a_branch(program: &Program<'_>, call: At) -> bool {
    let Some(module) = program.module(call.file) else {
        return true;
    };
    let tree = &module.tree;
    let end = module.function_of(call.node).unwrap_or(tree.root());
    let mut node: NodeId = call.node;
    for _ in 0..MAX_SCOPES {
        if node == end {
            return false;
        }
        node = tree.parent(node);
        match tree.kind(node) {
            "if_statement" | "ternary_expression" | "switch_case" | "catch_clause"
            | "for_statement" | "for_in_statement" | "while_statement" => return true,
            "binary_expression" => return true,
            _ => {}
        }
    }
    true
}

/// `app.setGlobalPrefix("api", { exclude: ["health"] })`.
fn prefix(program: &Program<'_>, call: At) -> Vec<Prefix> {
    let given = arguments(program, call);
    let Some(first) = given.first() else {
        return vec![Prefix {
            path: Shown::Start(Pattern::default()),
            except: Except::default(),
        }];
    };
    let mut except = Except::default();
    match given.get(1).map(|o| setting(program, *o, "exclude")) {
        None | Some(Slot::Absent) => {}
        Some(Slot::Code(at)) => except.read(program, at),
        Some(_) => except.may_hold_more = true,
    }
    paths(program, *first, Dialect::Express)
        .into_iter()
        .map(|path| Prefix {
            // An unknown end of the prefix still leaves out what it leaves out, so all is open.
            path: match path {
                Shown::Start(_) if except != Except::default() => Shown::Start(Pattern::default()),
                path => path,
            },
            except: except.clone(),
        })
        .collect()
}

impl Except {
    fn read(&mut self, program: &Program<'_>, at: At) {
        let Value::Code(list) = program.value(at) else {
            self.may_hold_more = true;
            return;
        };
        let Some(module) = program
            .module(list.file)
            .filter(|m| m.tree.is(list.node, "array"))
        else {
            self.may_hold_more = true;
            return;
        };
        for node in module.tree.children(list.node) {
            let item = At {
                file: list.file,
                node,
            };
            let is_object =
                matches!(program.value(item), Value::Code(o) if program.kind(o) == "object");
            let (path, method) = if is_object {
                let path = match setting(program, item, "path") {
                    Slot::Code(at) => at,
                    _ => {
                        self.may_hold_more = true;
                        continue;
                    }
                };
                match setting(program, item, "method") {
                    Slot::Absent => (path, None),
                    Slot::Code(at) => match request_method(program, at) {
                        Some("ALL") => (path, None),
                        Some(name) => (path, Some(name.to_string())),
                        None => {
                            self.may_hold_more = true;
                            continue;
                        }
                    },
                    _ => {
                        self.may_hold_more = true;
                        continue;
                    }
                }
            } else {
                (item, None)
            };
            for path in paths(program, path, Dialect::Express) {
                match path {
                    Shown::Whole(rule) => self.rules.push((rule, method.clone())),
                    Shown::Start(_) => self.may_hold_more = true,
                }
            }
        }
    }
}

/// `RequestMethod.GET`.
fn request_method<'s>(program: &Program<'s>, at: At) -> Option<&'s str> {
    match program.value(at) {
        Value::Outside(o) => match o.path.as_slice() {
            [.., "RequestMethod", name] => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// `app.enableVersioning({ type, prefix, defaultVersion })`; the version stands in the address
/// when no type is given.
fn versioning(program: &Program<'_>, call: At) -> Versioning {
    let Some(options) = arguments(program, call).first().copied() else {
        return Versioning::Uri {
            prefix: Some("v".to_string()),
            standard: None,
        };
    };
    match setting(program, options, "type") {
        Slot::Absent => {}
        Slot::Code(at) => match program.value(at) {
            Value::Outside(o) if o.path.contains(&"VersioningType") => match o.path.last() {
                Some(&"URI") => {}
                Some(&("HEADER" | "MEDIA_TYPE" | "CUSTOM")) => return Versioning::NotInAddress,
                _ => return Versioning::NotShown,
            },
            _ => return Versioning::NotShown,
        },
        _ => return Versioning::NotShown,
    }
    let prefix = match setting(program, options, "prefix") {
        Slot::Absent => Some("v".to_string()),
        Slot::Code(at) if program.kind(at) == "false" => Some(String::new()),
        Slot::Code(at) => match Reader::new(program).read(at).as_slice() {
            [only] => plain(only),
            _ => None,
        },
        _ => None,
    };
    Versioning::Uri {
        prefix,
        standard: match setting(program, options, "defaultVersion") {
            Slot::Absent => None,
            Slot::Code(at) => Some(Version::read(program, at)),
            _ => Some(Version::NotShown),
        },
    }
}

/// Whether a pipe is Nest's `ValidationPipe` with nothing set that skips a missing field.
pub(super) fn checks(program: &Program<'_>, pipe: At) -> Checks {
    let not_shown = Checks::NotShown;
    let options = match program.value(pipe) {
        Value::Outside(o) if o.specifier == "@nestjs/common" => {
            return match o.path.last() {
                Some(&"ValidationPipe") => Checks::ByClass,
                _ => not_shown,
            }
        }
        Value::Code(made) if program.kind(made) == "new_expression" => {
            let is_nest = callee_of(program, made).and_then(|c| of_nest(program, c));
            if is_nest != Some("ValidationPipe") {
                return not_shown;
            }
            arguments(program, made).first().copied()
        }
        _ => return not_shown,
    };
    let Some(options) = options else {
        return Checks::ByClass;
    };
    // The options that leave a missing field refused. `skipMissingProperties`, `groups` and one
    // that is not known may let it through.
    let refuses = |name: &str| {
        matches!(
            name,
            "transform"
                | "transformOptions"
                | "whitelist"
                | "forbidNonWhitelisted"
                | "forbidUnknownValues"
                | "disableErrorMessages"
                | "enableDebugMessages"
                | "errorHttpStatusCode"
                | "exceptionFactory"
                | "stopAtFirstError"
                | "validationError"
                | "dismissDefaultMessages"
                | "validateCustomDecorators"
        )
    };
    let all_known = program.module(options.file).is_some_and(|m| {
        let object = m.bare(options.node);
        m.tree.is(object, "object")
            && m.tree.children(object).all(|member| {
                let key = m.tree.child(member, "key");
                key.is_some_and(|k| refuses(plain_key(m.tree.text(k))))
            })
    });
    if all_known {
        Checks::ByClass
    } else {
        not_shown
    }
}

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
fn audit(program: &Program<'_>, starts: &[At], settings: &mut Settings) {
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
    fn open(&mut self, program: &Program<'_>, below: Pattern, at: At) {
        self.opens.push(Opening::new(
            below,
            OpenReason::NotRead,
            Some(Place::of(program, at)),
        ));
    }

    /// It is not known what `at` does to the app.
    fn lost(&mut self, program: &Program<'_>, at: At) {
        self.open(program, Pattern::default(), at);
        self.changes = Changes::ALL;
    }

    /// A function in front of the routes: what it does decides. What it changes counts for every
    /// route, whichever addresses it stands on.
    fn in_front(&mut self, program: &Program<'_>, below: Vec<Shown>, function: At, at: At) {
        match judge(program, function, Style::Express) {
            Verdict::PassesOn(changes) => self.changes = self.changes.and(changes),
            Verdict::Answers(_) => self.open_all(program, below, at),
            Verdict::NotShown(_) => {
                self.open_all(program, below, at);
                self.changes = Changes::ALL;
            }
        }
    }

    fn open_all(&mut self, program: &Program<'_>, below: Vec<Shown>, at: At) {
        for below in below {
            let (Shown::Whole(below) | Shown::Start(below)) = below;
            self.open(program, below, at);
        }
    }
}

/// `app.<member>(...)`.
fn on_app(program: &Program<'_>, call: At, member: &str, settings: &mut Settings) {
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
fn applied(program: &Program<'_>, call: At, settings: &mut Settings) {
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
fn hands_on(program: &Program<'_>, call: At, settings: &mut Settings) {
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

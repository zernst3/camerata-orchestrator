//! What the start of a Nest app sets: the global prefix, the versions in the address, and
//! whatever is put on the app itself.

use super::app_uses::{applied, audit, hands_on, on_app};
use super::controllers::Version;
use super::{arguments, callee_of, guards, of_nest, shares};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::{MAX_FOLLOW, MAX_SCOPES};
use crate::client_server::server::middleware::Changes;
use crate::client_server::server::pattern::{Dialect, Part, Pattern};
use crate::client_server::server::routers::{paths, Shown};
use crate::client_server::server::{Methods, Opening};
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{plain, Reader};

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
    /// By nothing.
    Nothing,
    /// By something that is not read.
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
pub(super) fn is_app_type(written: &str) -> bool {
    [
        "INestApplication",
        "NestExpressApplication",
        "NestFastifyApplication",
    ]
    .iter()
    .any(|name| written.contains(name))
}

/// Whether an expression is a Nest app: what `create` gives, or a parameter of its type or name.
pub(super) fn is_app(program: &Program<'_>, at: At) -> bool {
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
    settings.checks = match (pipes.as_slice(), provided) {
        (_, Some(provided)) => provided,
        ([], None) => Checks::Nothing,
        ([only], None) => checks(program, *only),
        _ => Checks::NotShown,
    };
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

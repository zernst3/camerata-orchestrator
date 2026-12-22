//! `@Controller` classes with their methods, and the decorators that are not read.

use std::collections::{BTreeSet, HashSet};

use super::guards::{self, FIELDS};
use super::settings::Settings;
use super::{arguments, callee_of, of_nest, shape};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::fields::Fields;
use crate::client_server::limits::MAX_FOLLOW;
use crate::client_server::server::middleware::Changes;
use crate::client_server::server::pattern::{Dialect, Pattern};
use crate::client_server::server::routers::{paths, Shown};
use crate::client_server::server::Methods;
use crate::client_server::syntax::module::{is_class, is_function};
use crate::client_server::syntax::tree::{NodeId, Syntax};
use crate::client_server::syntax::{plain_key, At, FileId, Program, Value};
use crate::client_server::text::{plain, Reader};

/// One controller.
#[derive(Debug)]
pub(super) struct Controller {
    pub(super) class: At,
    pub(super) paths: Vec<Shown>,
    pub(super) version: Option<Version>,
    pub(super) handlers: Vec<Handler>,
    /// A decorator or a base class that is not read may add addresses below its path.
    pub(super) is_open: bool,
    /// What guards, interceptors and decorators around it may change.
    pub(super) changes: Changes,
    /// `@UsePipes` on the class.
    pub(super) has_pipe: bool,
}

/// One method that answers requests.
#[derive(Debug)]
pub(super) struct Handler {
    pub(super) method: At,
    pub(super) methods: Methods,
    pub(super) paths: Vec<Shown>,
    pub(super) version: Option<Version>,
    changes: Changes,
    has_pipe: bool,
}

impl Handler {
    /// The fields it needs and gives.
    pub(super) fn fields(
        &self,
        program: &Program<'_>,
        settings: &Settings,
        controller: &Controller,
    ) -> (Fields, Fields) {
        let own_pipe = self.has_pipe || controller.has_pipe;
        let changes = self.changes.and(controller.changes).and(settings.around);
        let needs = if changes.needs {
            Fields::not_shown()
        } else {
            shape::needs(program, self.method, settings.checks, own_pipe)
        };
        let gives = if changes.gives {
            Fields::not_shown()
        } else {
            shape::gives(program, self.method)
        };
        (needs, gives)
    }
}

/// The versions something answers. `None` in the list is `VERSION_NEUTRAL`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Version {
    Known(BTreeSet<Option<String>>),
    NotShown,
}

impl Version {
    /// `"1"`, `["1", "2"]` and `VERSION_NEUTRAL`.
    pub(super) fn read(program: &Program<'_>, at: At) -> Self {
        let mut all = BTreeSet::new();
        for item in items(program, at) {
            if of_nest(program, item) == Some("VERSION_NEUTRAL") {
                all.insert(None);
                continue;
            }
            for text in Reader::new(program).read(item) {
                match plain(&text) {
                    Some(version) => all.insert(Some(version)),
                    None => return Version::NotShown,
                };
            }
        }
        Version::Known(all)
    }
}

/// The items of a list, or the expression itself.
fn items(program: &Program<'_>, at: At) -> Vec<At> {
    match program.value(at) {
        Value::Code(list) if program.kind(list) == "array" => {
            let Some(module) = program.module(list.file) else {
                return vec![at];
            };
            let file = list.file;
            let children = module.tree.children(list.node);
            children.map(|node| At { file, node }).collect()
        }
        _ => vec![at],
    }
}

/// What a decorator does.
enum Mark {
    Controller(Option<At>),
    Route(Methods, Option<At>),
    Version(Option<At>),
    /// It adds no address and changes this about the fields.
    Changes(Changes),
    Pipe,
    /// It may register addresses.
    NotRead,
}

/// The methods the decorators of Nest register, read 2026-12-22 on
/// https://github.com/nestjs/nest/blob/master/packages/common/decorators/http/request-mapping.decorator.ts
fn methods_of(decorator: &str) -> Option<Methods> {
    Some(match decorator {
        "All" => Methods::Any,
        // Server-sent events are read with a GET.
        "Sse" => Methods::of(["GET"]),
        "Get" | "Post" | "Put" | "Patch" | "Delete" | "Options" | "Head" | "Search"
        | "Propfind" | "Proppatch" | "Mkcol" | "Copy" | "Move" | "Lock" | "Unlock" => {
            Methods::of([decorator.to_ascii_uppercase().as_str()])
        }
        "RequestMapping" => Methods::NotShown,
        _ => return None,
    })
}

/// Packages whose decorators register no address.
fn adds_no_address(specifier: &str) -> bool {
    specifier.starts_with("@nestjs/")
        || matches!(
            specifier,
            "class-validator"
                | "class-transformer"
                | "typeorm"
                | "nestjs-zod"
                | "nestjs-i18n"
                | "nestjs-pino"
                | "nestjs-cls"
                | "nest-winston"
                | "nestjs-form-data"
                | "nest-keycloak-connect"
                | "nest-access-control"
                | "nestjs-throttler"
        )
}

fn mark(program: &Program<'_>, decorator: At) -> Mark {
    let Some(module) = program.module(decorator.file) else {
        return Mark::NotRead;
    };
    let here = |node| At {
        file: decorator.file,
        node,
    };
    let Some(written) = module.tree.children(decorator.node).next().map(here) else {
        return Mark::NotRead;
    };
    let called = program.kind(written) == "call_expression";
    let named = if called {
        callee_of(program, written).unwrap_or(written)
    } else {
        written
    };
    let first = if called {
        arguments(program, written).first().copied()
    } else {
        None
    };
    match program.value(named) {
        Value::Outside(o) if o.specifier == "@nestjs/common" => match o.path.last().copied() {
            Some("Controller") => Mark::Controller(first),
            Some("Version") => Mark::Version(first),
            Some("UsePipes") => Mark::Pipe,
            Some(name) => match (methods_of(name), around(program, written, name)) {
                (Some(methods), _) => Mark::Route(methods, first),
                (None, Some(changes)) => Mark::Changes(changes),
                (None, None) => Mark::NotRead,
            },
            None => Mark::NotRead,
        },
        Value::Outside(o) if adds_no_address(o.specifier) => Mark::Changes(of_package(o.specifier)),
        Value::Code(at) => own_decorator(program, at).map_or(Mark::NotRead, Mark::Changes),
        _ => Mark::NotRead,
    }
}

/// What a decorator of `@nestjs/common` that registers no address changes. `None` for one that is
/// not known, `applyDecorators` with a list among them.
fn around(program: &Program<'_>, call: At, name: &str) -> Option<Changes> {
    Some(match name {
        "UseGuards" => guards::of_call(program, call, guards::guard),
        "UseInterceptors" => guards::of_call(program, call, guards::interceptor),
        "Render" | "Redirect" => guards::ANSWER,
        "HttpCode" | "Header" | "UseFilters" | "SetMetadata" | "Injectable" | "Inject"
        | "Optional" | "Global" | "Module" | "Catch" | "SerializeOptions" => Changes::default(),
        _ => return None,
    })
}

/// What the decorators of a known package change.
fn of_package(specifier: &str) -> Changes {
    match specifier {
        // They check the body with a schema of their own, or read it from a form.
        "nestjs-zod" | "nestjs-form-data" => FIELDS,
        _ => Changes::default(),
    }
}

/// Methods of texts and lists, which register nothing.
fn is_of_a_list(member: &str) -> bool {
    matches!(
        member,
        "map"
            | "filter"
            | "concat"
            | "flat"
            | "join"
            | "includes"
            | "slice"
            | "some"
            | "every"
            | "find"
            | "push"
            | "toLowerCase"
            | "toUpperCase"
            | "replace"
            | "split"
            | "trim"
            | "startsWith"
            | "endsWith"
    )
}

/// What a decorator of the repository changes, or `None` when it may register an address: each
/// call in it is one that is known, or a function that is read the same way.
fn own_decorator(program: &Program<'_>, function: At) -> Option<Changes> {
    let mut open = vec![function];
    let mut seen = HashSet::new();
    let mut changes = Changes::default();
    while let Some(at) = open.pop() {
        if !seen.insert(at) {
            continue;
        }
        if seen.len() > MAX_FOLLOW {
            return None;
        }
        let module = program.module(at.file)?;
        let tree = &module.tree;
        for node in tree.subtree(at.node) {
            // `descriptor.value = ...`: another method takes its place.
            if matches!(
                tree.kind(node),
                "assignment_expression" | "augmented_assignment_expression"
            ) {
                changes = changes.and(FIELDS);
            }
            if !tree.is(node, "call_expression") {
                continue;
            }
            let call = At {
                file: at.file,
                node,
            };
            match program.value(callee_of(program, call)?) {
                Value::Outside(o) if o.specifier == "@nestjs/common" => match *o.path.last()? {
                    "applyDecorators" => {
                        for given in arguments(program, call) {
                            open.extend(applied(program, given)?);
                        }
                    }
                    "UsePipes" => changes = changes.and(FIELDS),
                    name => changes = changes.and(around(program, call, name)?),
                },
                Value::Outside(o) if adds_no_address(o.specifier) => {
                    changes = changes.and(of_package(o.specifier));
                }
                Value::Code(f) if is_function(program.kind(f)) => open.push(f),
                // `Reflect.defineMetadata("path", ...)` is how Nest itself registers.
                Value::Global(path) if path.first() != Some(&"Reflect") => {}
                _ if member_call(program, call).is_some_and(|(_, m)| is_of_a_list(m)) => {}
                _ => return None,
            }
        }
    }
    Some(changes)
}

/// The function `applyDecorators` is given by its name. `None` when it is not shown what it gets.
fn applied(program: &Program<'_>, given: At) -> Option<Option<At>> {
    match program.kind(given) {
        // It stands in the code that is read.
        "call_expression" => Some(None),
        "spread_element" => {
            let module = program.module(given.file)?;
            let inner = module.bare(module.tree.children(given.node).next()?);
            matches!(module.tree.kind(inner), "array" | "ternary_expression").then_some(None)
        }
        _ => match program.value(given) {
            Value::Code(f) if is_function(program.kind(f)) => Some(Some(f)),
            _ => None,
        },
    }
}

/// The decorators of a class: they stand before it or before its `export`.
pub(super) fn decorators_of(program: &Program<'_>, class: At) -> Vec<At> {
    let Some(module) = program.module(class.file) else {
        return Vec::new();
    };
    let tree = &module.tree;
    let up = tree.parent(class.node);
    let outer = tree.is(up, "export_statement").then_some(up);
    [Some(class.node), outer]
        .into_iter()
        .flatten()
        .flat_map(|node| tree.children(node).collect::<Vec<_>>())
        .filter(|n| tree.is(*n, "decorator"))
        .map(|node| At {
            file: class.file,
            node,
        })
        .collect()
}

/// Every class of `files`.
pub(super) fn classes(program: &Program<'_>, files: &[FileId]) -> Vec<At> {
    let mut found = Vec::new();
    for file in files {
        let Some(module) = program.module(*file) else {
            continue;
        };
        let tree = &module.tree;
        let nodes = tree.subtree(tree.root());
        found.extend(
            nodes
                .filter(|n| is_class(tree.kind(*n)))
                .map(|node| At { file: *file, node }),
        );
    }
    found
}

/// The controllers in `files`.
pub(super) fn read(program: &Program<'_>, files: &[FileId]) -> Vec<Controller> {
    classes(program, files)
        .into_iter()
        .filter_map(|class| controller(program, class))
        .collect()
}

fn controller(program: &Program<'_>, class: At) -> Option<Controller> {
    let mut found = Controller {
        class,
        paths: Vec::new(),
        version: None,
        handlers: Vec::new(),
        is_open: false,
        changes: Changes::default(),
        has_pipe: false,
    };
    let mut is_controller = false;
    for decorator in decorators_of(program, class) {
        match mark(program, decorator) {
            Mark::Controller(given) => {
                is_controller = true;
                (found.paths, found.version) = given
                    .map_or((vec![Shown::Whole(Pattern::default())], None), |g| {
                        options(program, g)
                    });
            }
            Mark::Changes(changes) => found.changes = found.changes.and(changes),
            Mark::Pipe => found.has_pipe = true,
            Mark::NotRead => {
                found.is_open = true;
                found.changes = found.changes.and(FIELDS);
            }
            // On a class these two do nothing without `@Controller`.
            Mark::Route(..) | Mark::Version(_) => {}
        }
    }
    let mut nearer = Nearer::default();
    let own_routes = members(program, class, &mut found, &mut nearer);
    if !is_controller {
        // A decorator that is not read may make it a controller. Without one the class is a
        // base of others or is not used.
        if !found.is_open || !own_routes {
            return None;
        }
        found.paths = vec![Shown::Start(Pattern::default())];
        found.handlers.clear();
        return Some(found);
    }
    inherit(program, class, &mut found, &mut nearer);
    Some(found)
}

/// `@Controller("cats")`, `@Controller(["a", "b"])` and `@Controller({ path, version })`.
fn options(program: &Program<'_>, given: At) -> (Vec<Shown>, Option<Version>) {
    let is_object = matches!(program.value(given), Value::Code(o) if program.kind(o) == "object");
    if !is_object {
        return (paths(program, given, Dialect::Express), None);
    }
    let read = match setting(program, given, "path") {
        Slot::Absent => vec![Shown::Whole(Pattern::default())],
        Slot::Code(at) => paths(program, at, Dialect::Express),
        _ => vec![Shown::Start(Pattern::default())],
    };
    let version = match setting(program, given, "version") {
        Slot::Absent => None,
        Slot::Code(at) => Some(Version::read(program, at)),
        _ => Some(Version::NotShown),
    };
    (read, version)
}

/// What the classes nearer to the controller write. It takes the place of what a base class has
/// under the same name, together with its decorators.
#[derive(Default)]
struct Nearer<'s> {
    methods: HashSet<&'s str>,
    /// `list = () => ...`: the address of the base stays and this answers.
    properties: HashSet<&'s str>,
    /// One is written as `[name]`, so it may be any of the base.
    may_be_any: bool,
}

/// Read the methods of `class` into `found`. Whether one of them answers an address.
fn members<'s>(
    program: &Program<'s>,
    class: At,
    found: &mut Controller,
    nearer: &mut Nearer<'s>,
) -> bool {
    let Some(module) = program.module(class.file) else {
        found.is_open = true;
        return false;
    };
    let tree = &module.tree;
    let Some(body) = tree.child(class.node, "body") else {
        return false;
    };
    let mut before: Vec<NodeId> = Vec::new();
    let mut any = false;
    let mut own = Nearer::default();
    for member in tree.children(body) {
        if tree.is(member, "decorator") {
            before.push(member);
            continue;
        }
        let mut marks = std::mem::take(&mut before);
        marks.extend(tree.children(member).filter(|n| tree.is(*n, "decorator")));
        let here = |node| At {
            file: class.file,
            node,
        };
        let mut routes = Vec::new();
        let mut version = None;
        let (mut changes, mut has_pipe) = (Changes::default(), false);
        for decorator in marks {
            match mark(program, here(decorator)) {
                Mark::Route(methods, path) => routes.push((methods, path)),
                Mark::Version(Some(at)) => version = Some(Version::read(program, at)),
                Mark::Version(None) => version = Some(Version::NotShown),
                Mark::Changes(more) => changes = changes.and(more),
                Mark::Pipe => has_pipe = true,
                // It may register one more address, or change the one beside it.
                Mark::NotRead => {
                    changes = changes.and(FIELDS);
                    found.is_open = true;
                }
                Mark::Controller(_) => {}
            }
        }
        any |= !routes.is_empty();
        let name = tree
            .child(member, "name")
            .or_else(|| tree.child(member, "property"));
        let name = name.filter(|_| !is_static(tree, member));
        if let Some(name) = name {
            let written = plain_key(tree.text(name));
            match tree.kind(member) {
                _ if tree.is(name, "computed_property_name") => own.may_be_any = true,
                "method_definition" => {
                    own.methods.insert(written);
                }
                "public_field_definition" | "field_definition" => {
                    own.properties.insert(written);
                }
                _ => {}
            }
            if nearer.methods.contains(written) {
                continue;
            }
            if nearer.properties.contains(written) {
                changes = changes.and(FIELDS);
            }
        }
        if nearer.may_be_any && !routes.is_empty() {
            found.is_open = true;
            continue;
        }
        for (methods, path) in routes {
            found.handlers.push(Handler {
                method: here(member),
                methods,
                paths: path.map_or(vec![Shown::Whole(Pattern::default())], |p| {
                    paths(program, p, Dialect::Express)
                }),
                version: version.clone(),
                changes,
                has_pipe,
            });
        }
    }
    nearer.methods.extend(own.methods);
    nearer.properties.extend(own.properties);
    nearer.may_be_any |= own.may_be_any;
    any
}

/// Whether a member belongs to the class itself: `static list() {}`.
fn is_static(tree: &Syntax<'_>, member: NodeId) -> bool {
    let (mut start, _) = tree.span(member);
    for child in tree.children(member) {
        if tree.is(child, "decorator") {
            (_, start) = tree.span(child);
        } else if matches!(tree.field(child), "name" | "property") {
            let (end, _) = tree.span(child);
            let before = tree.between(start, end);
            return before.split_whitespace().any(|word| word == "static");
        }
    }
    false
}

/// The class `class` extends: `Ok(None)` without one, an error when it is not shown.
pub(super) fn base_of(program: &Program<'_>, class: At) -> Result<Option<At>, At> {
    let Some(module) = program.module(class.file) else {
        return Err(class);
    };
    let tree = &module.tree;
    let Some(heritage) = tree.child_of_kind(class.node, "class_heritage") else {
        return Ok(None);
    };
    let extended = match tree.child_of_kind(heritage, "extends_clause") {
        Some(clause) => tree.child(clause, "value"),
        // `implements` alone; JavaScript writes the class without a clause.
        None => tree
            .children(heritage)
            .find(|n| !tree.is(*n, "implements_clause")),
    };
    let Some(node) = extended else {
        return Ok(None);
    };
    let at = At {
        file: class.file,
        node,
    };
    match program.value(at) {
        Value::Code(base) if is_class(program.kind(base)) => Ok(Some(base)),
        _ => Err(at),
    }
}

/// The methods of the classes a controller extends are registered below its own path.
fn inherit<'s>(program: &Program<'s>, class: At, found: &mut Controller, nearer: &mut Nearer<'s>) {
    let mut at = class;
    for _ in 0..MAX_FOLLOW {
        match base_of(program, at) {
            Ok(None) => return,
            Ok(Some(base)) => {
                members(program, base, found, nearer);
                at = base;
            }
            Err(_) => break,
        }
    }
    found.is_open = true;
}

//! Nest: controllers and their methods, joined with what the start of the app sets before them.
//!
//! An address is `global prefix / version / path of the module / controller / method` (read
//! 2026-12-22 on https://docs.nestjs.com/faq/global-prefix, https://docs.nestjs.com/http/versioning,
//! https://docs.nestjs.com/recipes/router-module and, for the order,
//! https://github.com/nestjs/nest/blob/master/packages/core/router/route-path-factory.ts).
//! Where one of them may be more than one thing, every reading counts as answered; where one is
//! not shown, the server is open there.

mod app_uses;
mod controllers;
mod guards;
mod modules;
mod reach;
mod settings;
mod shape;

use std::collections::{BTreeMap, BTreeSet};

use self::controllers::{Controller, Handler, Version};
use self::modules::Modules;
use self::settings::{Settings, Versioning};
use super::packages::Packages;
use super::pattern::{Part, Pattern};
use super::routers::Shown;
use super::{Methods, OpenReason, Opening, Route};
use crate::client_server::limits::{MAX_FOLLOW, MAX_ROUTES};
use crate::client_server::syntax::{At, FileId, Program, Value};
use crate::client_server::Place;

/// One Nest server.
#[derive(Debug)]
pub(crate) struct NestApp {
    /// The folder of its package.
    pub(crate) folder: String,
    pub(crate) routes: Vec<Route>,
    pub(crate) opens: Vec<Opening>,
    pub(crate) over_limit: usize,
}

/// What `name` of `@nestjs/common` or `@nestjs/core` an expression is.
fn of_nest<'s>(program: &Program<'s>, at: At) -> Option<&'s str> {
    match program.value(at) {
        Value::Outside(o) if matches!(o.specifier, "@nestjs/common" | "@nestjs/core") => {
            o.path.last().copied()
        }
        _ => None,
    }
}

/// The function a call names.
fn callee_of(program: &Program<'_>, call: At) -> Option<At> {
    let module = program.module(call.file)?;
    let node = module
        .tree
        .child(call.node, "function")
        .or_else(|| module.tree.child(call.node, "constructor"))?;
    Some(At {
        file: call.file,
        node,
    })
}

/// The arguments of a call or a `new`.
fn arguments(program: &Program<'_>, call: At) -> Vec<At> {
    let Some(module) = program.module(call.file) else {
        return Vec::new();
    };
    let file = call.file;
    module
        .arguments(call.node)
        .into_iter()
        .map(|node| At { file, node })
        .collect()
}

/// The files of a package.
#[derive(Debug, Default)]
struct Files {
    all: Vec<FileId>,
    /// Those that import a package of Nest: only they can work on the app itself.
    of_nest: Vec<FileId>,
}

/// Every Nest server of the repository.
pub(crate) fn read(program: &Program<'_>, packages: &Packages) -> Vec<NestApp> {
    let mut files: BTreeMap<&str, Files> = BTreeMap::new();
    for (file, module) in program.files() {
        let all = files
            .entry(packages.folder_of(program.path(file)))
            .or_default();
        all.all.push(file);
        if module.imports_from(|specifier| specifier.starts_with("@nestjs/")) {
            all.of_nest.push(file);
        }
    }
    files.retain(|_, files| !files.of_nest.is_empty());
    let starts: BTreeMap<&str, Vec<At>> = files
        .iter()
        .map(|(folder, files)| (*folder, settings::starts(program, &files.of_nest)))
        .filter(|(_, starts)| !starts.is_empty())
        .collect();
    if starts.is_empty() {
        return without_a_start(program, &files);
    }
    let has_start: BTreeSet<&str> = starts.keys().copied().collect();
    starts
        .iter()
        .map(|(app, starts)| {
            // A package without a start of its own is a library: its parts belong to every
            // server.
            let mut own = Files::default();
            for (folder, files) in &files {
                if folder == app || !has_start.contains(folder) {
                    own.all.extend(&files.all);
                    own.of_nest.extend(&files.of_nest);
                }
            }
            one(program, app, starts, &own)
        })
        .collect()
}

/// Controllers with no `NestFactory.create` in the repository: what stands before them is not
/// shown.
fn without_a_start(program: &Program<'_>, files: &BTreeMap<&str, Files>) -> Vec<NestApp> {
    files
        .iter()
        .filter_map(|(folder, files)| {
            let first = controllers::read(program, &files.all).into_iter().next()?;
            Some(NestApp {
                folder: (*folder).to_string(),
                routes: Vec::new(),
                opens: vec![Opening::new(
                    Pattern::default(),
                    OpenReason::NotRead,
                    Some(Place::of(program, first.class)),
                )],
                over_limit: 0,
            })
        })
        .collect()
}

fn one(program: &Program<'_>, folder: &str, starts: &[At], files: &Files) -> NestApp {
    let mut app = NestApp {
        folder: folder.to_string(),
        routes: Vec::new(),
        opens: Vec::new(),
        over_limit: 0,
    };
    let settings = settings::read(program, starts, &files.of_nest);
    let modules = modules::read(program, starts, &files.all);
    app.opens.extend(settings.opens.iter().cloned());
    for (below, place) in &modules.opens {
        app.open(below.clone(), *place, program);
        // Most of them follow the global prefix only when asked to: both count.
        if !below.0.is_empty() {
            for prefix in settings.known_prefixes() {
                app.open(prefix.join(below), *place, program);
            }
        }
    }
    for controller in controllers::read(program, &files.all) {
        for before in &settings.prefixes {
            let prefix = match &before.path {
                Shown::Whole(prefix) => prefix,
                Shown::Start(below) => {
                    app.open(below.clone(), controller.class, program);
                    continue;
                }
            };
            for versioning in &settings.versionings {
                let place = Before {
                    prefix,
                    except: &before.except,
                    versioning,
                };
                app.register(program, &settings, &modules, &controller, &place);
            }
        }
    }
    for route in &mut app.routes {
        settings.changes.apply(route);
    }
    app
}

/// What stands before the path of a controller.
struct Before<'a> {
    prefix: &'a Pattern,
    except: &'a settings::Except,
    versioning: &'a Versioning,
}

/// The address of a controller.
struct Below<'a> {
    path: &'a Pattern,
    /// No module of the app has the controller.
    is_left_out: bool,
}

impl NestApp {
    fn open(&mut self, below: Pattern, at: At, program: &Program<'_>) {
        // One opening for each place and address: a controller comes by once for each reading.
        let place = Some(Place::of(program, at));
        let known = |o: &Opening| o.below == below && o.place == place;
        if self.opens.len() < MAX_ROUTES && !self.opens.iter().rev().take(MAX_FOLLOW).any(known) {
            self.opens
                .push(Opening::new(below, OpenReason::NotRead, place));
        }
    }

    fn register(
        &mut self,
        program: &Program<'_>,
        settings: &Settings,
        modules: &Modules,
        controller: &Controller,
        before: &Before<'_>,
    ) {
        let is_left_out = modules.leaves_out(controller.class);
        for module in modules.paths_of(controller.class) {
            let module = match module {
                Shown::Whole(path) => path,
                // The version stands before this path, so all below the prefix may be meant.
                Shown::Start(_) => {
                    self.open(before.prefix.clone(), controller.class, program);
                    continue;
                }
            };
            for path in &controller.paths {
                let (own, whole) = match path {
                    Shown::Whole(path) => (path, true),
                    Shown::Start(path) => (path, false),
                };
                let below = module.join(own);
                if !whole || controller.is_open {
                    for version in before.versioning.of(controller.version.as_ref()) {
                        let start = version.map_or(before.prefix.clone(), |v| {
                            before.prefix.join(&v).join(&below)
                        });
                        self.open(start, controller.class, program);
                    }
                }
                if !whole {
                    continue;
                }
                for handler in &controller.handlers {
                    let at = Below {
                        path: &below,
                        is_left_out,
                    };
                    self.handle(program, settings, controller, handler, &at, before);
                }
            }
        }
    }

    fn handle(
        &mut self,
        program: &Program<'_>,
        settings: &Settings,
        controller: &Controller,
        handler: &Handler,
        below: &Below<'_>,
        before: &Before<'_>,
    ) {
        let version = handler.version.as_ref().or(controller.version.as_ref());
        for version in before.versioning.of(version) {
            for path in &handler.paths {
                if self.routes.len() >= MAX_ROUTES {
                    self.over_limit += 1;
                    continue;
                }
                let (path, whole) = match path {
                    Shown::Whole(path) => (path, true),
                    Shown::Start(path) => (path, false),
                };
                let inner = below.path.join(path);
                let with_version = |prefix: &Pattern| {
                    version
                        .as_ref()
                        .map(|version| prefix.join(version).join(&inner))
                };
                let mut starts = Vec::new();
                match before.except.leaves_out(&inner, &handler.methods) {
                    Some(true) => starts.push(Pattern::default()),
                    Some(false) => starts.push(before.prefix.clone()),
                    None => starts.extend([before.prefix.clone(), Pattern::default()]),
                }
                for start in starts {
                    match with_version(&start).filter(|_| whole && !below.is_left_out) {
                        Some(pattern) => {
                            let (needs, gives) = handler.fields(program, settings, controller);
                            self.routes.push(Route {
                                pattern,
                                methods: handler.methods.clone(),
                                place: Place::of(program, handler.method),
                                needs,
                                gives,
                            });
                        }
                        // Which version is not shown, or how the path goes on, or no module of
                        // the app has the controller.
                        None => self.open(
                            with_version(&start).unwrap_or(start),
                            handler.method,
                            program,
                        ),
                    }
                }
            }
        }
    }
}

impl Versioning {
    /// The part of the address each version adds. `None` stands for one that is not shown.
    fn of(&self, version: Option<&Version>) -> Vec<Option<Pattern>> {
        let (prefix, standard) = match self {
            Versioning::NotInAddress => return vec![Some(Pattern::default())],
            Versioning::NotShown => return vec![None],
            Versioning::Uri { prefix, standard } => (prefix, standard),
        };
        let Some(prefix) = prefix else {
            return vec![None];
        };
        match version.or(standard.as_ref()) {
            None => vec![Some(Pattern::default())],
            Some(Version::NotShown) => vec![None],
            Some(Version::Known(all)) => {
                let all: BTreeSet<&Option<String>> = all.iter().collect();
                all.into_iter()
                    .map(|v| {
                        let text = v.as_ref().map(|v| format!("{prefix}{v}"));
                        Some(Pattern(text.map(Part::Text).into_iter().collect()))
                    })
                    .collect()
            }
        }
    }
}

/// Whether a method of a route is among those a rule names.
fn shares(methods: &Methods, named: &str) -> bool {
    match methods {
        Methods::Of(all) => all.contains(named),
        Methods::Any | Methods::NotShown => false,
    }
}

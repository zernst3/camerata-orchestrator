//! `@Module` classes: which controllers stand below a path of `RouterModule`, and which modules
//! of packages may answer addresses of their own.

use std::collections::HashMap;

use super::controllers::{classes, decorators_of};
use super::reach::{self, Registered};
use super::{arguments, callee_of, of_nest};
use crate::client_server::app::request::member_call;
use crate::client_server::app::slot::{setting, Slot};
use crate::client_server::limits::{MAX_FOLLOW, MAX_ROUTES, MAX_VISITS};
use crate::client_server::server::pattern::{Dialect, Part, Pattern};
use crate::client_server::server::routers::{paths, Shown};
use crate::client_server::syntax::module::{is_class, is_function};
use crate::client_server::syntax::{At, FileId, Program, Value};

#[derive(Debug, Default)]
pub(super) struct Modules {
    /// The path of each module that `RouterModule` gives one.
    below: HashMap<At, Vec<Shown>>,
    /// The modules each controller is registered in.
    modules_of: HashMap<At, Vec<At>>,
    /// Those the start of the app reaches. `None` when not all of them are shown.
    registered: Option<Registered>,
    /// What a module of a package may answer, and where it is imported.
    pub(super) opens: Vec<(Pattern, At)>,
    visits: usize,
}

impl Modules {
    /// Whether it is shown that no module of the app has the controller.
    pub(super) fn leaves_out(&self, controller: At) -> bool {
        self.registered
            .as_ref()
            .is_some_and(|all| !all.contains_key(&controller))
    }

    /// The paths of the modules a controller is registered in.
    pub(super) fn paths_of(&self, controller: At) -> Vec<Shown> {
        let mut found: Vec<Shown> = Vec::new();
        let plain = Shown::Whole(Pattern::default());
        let all = self.registered.as_ref().unwrap_or(&self.modules_of);
        let modules = all.get(&controller);
        for module in modules.into_iter().flatten() {
            let paths = self.below.get(module);
            let paths = paths.map_or(std::slice::from_ref(&plain), Vec::as_slice);
            for path in paths {
                if !found.contains(path) {
                    found.push(path.clone());
                }
            }
        }
        if found.is_empty() {
            found.push(plain);
        }
        found
    }

    fn open(&mut self, at: At) {
        self.opens.push((Pattern::default(), at));
    }
}

pub(super) fn read(program: &Program<'_>, starts: &[At], files: &[FileId]) -> Modules {
    let mut found = Modules {
        registered: reach::read(program, starts),
        ..Modules::default()
    };
    // Modules with a list of controllers that is not shown.
    let mut hidden: Vec<(At, At)> = Vec::new();
    for class in classes(program, files) {
        for decorator in decorators_of(program, class) {
            let call = program.module(decorator.file).and_then(|m| {
                let node = m.tree.children(decorator.node).next()?;
                m.tree.is(node, "call_expression").then_some(At {
                    file: decorator.file,
                    node,
                })
            });
            let Some(call) = call else { continue };
            let is_module = callee_of(program, call).and_then(|c| of_nest(program, c));
            if is_module != Some("Module") {
                continue;
            }
            let Some(options) = arguments(program, call).first().copied() else {
                continue;
            };
            match setting(program, options, "imports") {
                Slot::Absent => {}
                Slot::Code(at) => found.imports(program, at),
                _ => found.open(options),
            }
            match setting(program, options, "controllers") {
                Slot::Absent => {}
                Slot::Code(at) => match list_of_classes(program, at) {
                    Some(all) => {
                        for controller in all {
                            found.modules_of.entry(controller).or_default().push(class);
                        }
                    }
                    None => hidden.push((class, at)),
                },
                _ => hidden.push((class, options)),
            }
        }
    }
    for file in files {
        found.dynamic(program, *file);
    }
    // A module with a path of its own whose controllers are not shown.
    for (module, at) in hidden {
        for path in found.below.get(&module).cloned().unwrap_or_default() {
            let (Shown::Whole(below) | Shown::Start(below)) = path;
            found.opens.push((below, at));
        }
    }
    found
}

/// The classes of a list, or `None` when one of them is not shown.
fn list_of_classes(program: &Program<'_>, at: At) -> Option<Vec<At>> {
    let Value::Code(list) = program.value(at) else {
        return None;
    };
    let module = program
        .module(list.file)
        .filter(|m| m.tree.is(list.node, "array"))?;
    let file = list.file;
    let items = module.tree.children(list.node);
    items
        .map(|node| match program.value(At { file, node }) {
            Value::Code(class) if is_class(program.kind(class)) => Some(class),
            _ => None,
        })
        .collect()
}

/// What a module of a package does to the addresses.
pub(super) enum Adds {
    Nothing,
    /// Below this path, or the one its options name.
    Below(&'static str),
    NotShown,
}

/// Read 2026-12-22 in what each package publishes on https://registry.npmjs.org: whether it has
/// a controller or registers an address on the server.
pub(super) fn of_package(specifier: &str) -> Adds {
    match specifier {
        "@nestjs/graphql" => Adds::Below("graphql"),
        "@willsoto/nestjs-prometheus" => Adds::Below("metrics"),
        "nestjs-pino"
        | "nestjs-cls"
        | "nestjs-i18n"
        | "nestjs-prisma"
        | "nestjs-zod"
        | "nestjs-form-data"
        | "nestjs-redis"
        | "nest-winston"
        | "nest-commander"
        | "nestjs-command"
        | "nest-keycloak-connect"
        | "nest-access-control"
        | "@nestjs-modules/ioredis"
        | "@liaoliaots/nestjs-redis"
        | "@songkeys/nestjs-redis"
        | "@mikro-orm/nestjs"
        | "@sentry/nestjs"
        | "@sentry/nestjs/setup"
        | "@golevelup/nestjs-rabbitmq" => Adds::Nothing,
        other if other.starts_with("@nestjs/") => Adds::Nothing,
        _ => Adds::NotShown,
    }
}

impl Modules {
    /// The list behind `imports`.
    fn imports(&mut self, program: &Program<'_>, at: At) {
        let mut open = vec![(at, 0)];
        while let Some((at, depth)) = open.pop() {
            self.visits += 1;
            if self.visits > MAX_VISITS || depth > MAX_FOLLOW {
                self.open(at);
                return;
            }
            let value = program.value(at);
            let Value::Code(found) = value else {
                match value {
                    Value::Outside(o) => self.package(program, o.specifier, at, None),
                    Value::Absent => {}
                    _ => self.open(at),
                }
                continue;
            };
            let Some(module) = program.module(found.file) else {
                self.open(at);
                continue;
            };
            let tree = &module.tree;
            let here = |node| At {
                file: found.file,
                node,
            };
            match tree.kind(found.node) {
                "array" | "spread_element" => {
                    open.extend(tree.children(found.node).map(|n| (here(n), depth + 1)));
                }
                "ternary_expression" => {
                    for part in ["consequence", "alternative"] {
                        let node = tree.child(found.node, part);
                        open.extend(node.map(|n| (here(n), depth + 1)));
                    }
                }
                // `isDev && DevtoolsModule`.
                "binary_expression" => {
                    let node = tree.child(found.node, "right");
                    open.extend(node.map(|n| (here(n), depth + 1)));
                }
                // `{ module: X, imports: [...] }` is read by `dynamic`.
                "object" | "false" | "null" | "undefined" => {}
                kind if is_class(kind) => {}
                "call_expression" => self.called(program, found, depth, &mut open),
                _ => self.open(at),
            }
        }
    }

    /// `ConfigModule.forRoot()`, `forwardRef(() => OrdersModule)` and `list.filter(Boolean)`.
    fn called(
        &mut self,
        program: &Program<'_>,
        call: At,
        depth: usize,
        open: &mut Vec<(At, usize)>,
    ) {
        let given = arguments(program, call);
        let Some(callee) = callee_of(program, call) else {
            self.open(call);
            return;
        };
        match program.value(callee) {
            Value::Outside(o)
                if matches!(o.path.as_slice(), [.., "RouterModule", "register"])
                    && o.specifier == "@nestjs/core" =>
            {
                match given.first() {
                    Some(tree) => self.routed(program, *tree, &Shown::Whole(Pattern::default()), 0),
                    None => self.open(call),
                }
            }
            Value::Outside(o) if o.path.last() == Some(&"forwardRef") => {
                let inner = given.first().map(|f| program.value(*f));
                match inner {
                    Some(Value::Code(f)) if is_function(program.kind(f)) => {
                        open.extend(program.returns(f).into_iter().map(|r| (r, depth + 1)));
                    }
                    _ => self.open(call),
                }
            }
            Value::Outside(o) => self.package(program, o.specifier, call, given.first().copied()),
            // A static method of a module of the repository.
            Value::Code(method) if is_function(program.kind(method)) => {
                open.extend(program.returns(method).into_iter().map(|r| (r, depth + 1)));
            }
            _ => match member_call(program, call) {
                Some((list, "filter")) => open.push((list, depth + 1)),
                _ => self.open(call),
            },
        }
    }

    fn package(&mut self, program: &Program<'_>, specifier: &str, at: At, options: Option<At>) {
        let standard = match of_package(specifier) {
            Adds::Nothing => return,
            Adds::NotShown => return self.open(at),
            Adds::Below(standard) => standard,
        };
        let below = match options.map(|o| {
            (
                setting(program, o, "path"),
                setting(program, o, "useFactory"),
            )
        }) {
            None | Some((Slot::Absent, Slot::Absent)) => {
                vec![Shown::Whole(Pattern(vec![Part::Text(
                    standard.to_string(),
                )]))]
            }
            Some((Slot::Code(at), _)) => paths(program, at, Dialect::Express),
            _ => vec![Shown::Start(Pattern::default())],
        };
        for below in below {
            let (Shown::Whole(below) | Shown::Start(below)) = below;
            self.opens.push((below, at));
        }
    }

    /// The tree of `RouterModule.register([{ path, module, children }])`.
    fn routed(&mut self, program: &Program<'_>, at: At, above: &Shown, depth: usize) {
        self.visits += 1;
        if self.visits > MAX_VISITS || depth > MAX_FOLLOW || self.below.len() > MAX_ROUTES {
            self.open(at);
            return;
        }
        let Value::Code(found) = program.value(at) else {
            self.open(at);
            return;
        };
        let Some(module) = program.module(found.file) else {
            self.open(at);
            return;
        };
        let here = |node| At {
            file: found.file,
            node,
        };
        match module.tree.kind(found.node) {
            "array" => {
                for item in module.tree.children(found.node) {
                    self.routed(program, here(item), above, depth + 1);
                }
            }
            // `children: [CatsModule]`.
            kind if is_class(kind) => self.place(found, above.clone()),
            "object" => {
                let own = match setting(program, found, "path") {
                    Slot::Absent => vec![Shown::Whole(Pattern::default())],
                    Slot::Code(at) => paths(program, at, Dialect::Express),
                    _ => vec![Shown::Start(Pattern::default())],
                };
                for own in own {
                    let path = match (above, own) {
                        (Shown::Whole(above), Shown::Whole(own)) => Shown::Whole(above.join(&own)),
                        (Shown::Whole(above), Shown::Start(own)) => Shown::Start(above.join(&own)),
                        (Shown::Start(above), _) => Shown::Start(above.clone()),
                    };
                    match setting(program, found, "module") {
                        Slot::Absent => {}
                        Slot::Code(at) => match program.value(at) {
                            Value::Code(class) if is_class(program.kind(class)) => {
                                self.place(class, path.clone());
                            }
                            _ => self.open(at),
                        },
                        _ => self.open(found),
                    }
                    match setting(program, found, "children") {
                        Slot::Absent => {}
                        Slot::Code(at) => self.routed(program, at, &path, depth + 1),
                        _ => self.open(found),
                    }
                }
            }
            _ => self.open(at),
        }
    }

    fn place(&mut self, module: At, path: Shown) {
        let known = self.below.entry(module).or_default();
        if !known.contains(&path) {
            known.push(path);
        }
    }

    /// `{ module: X, imports: [...] }`, which a static method of a module gives back.
    fn dynamic(&mut self, program: &Program<'_>, file: FileId) {
        let Some(module) = program.module(file) else {
            return;
        };
        let tree = &module.tree;
        for node in tree.subtree(tree.root()) {
            if !tree.is(node, "return_statement") {
                continue;
            }
            let Some(object) = tree.children(node).next().map(|n| module.bare(n)) else {
                continue;
            };
            if !tree.is(object, "object") {
                continue;
            }
            let at = At { file, node: object };
            let is_module = matches!(setting(program, at, "module"), Slot::Code(m)
                if matches!(program.value(m), Value::Code(c) if is_class(program.kind(c))));
            if !is_module {
                continue;
            }
            match setting(program, at, "imports") {
                Slot::Absent => {}
                Slot::Code(at) => self.imports(program, at),
                _ => self.open(at),
            }
        }
    }
}

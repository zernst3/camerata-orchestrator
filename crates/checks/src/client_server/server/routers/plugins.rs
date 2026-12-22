//! `fastify.register(plugin, options)`.

use super::effects::Effect;
use super::{Key, Routers, Shown};
use crate::client_server::app::slot::Slot;
use crate::client_server::server::middleware::known::known_package;
use crate::client_server::server::middleware::Changes;
use crate::client_server::server::pattern::{Dialect, Part, Pattern};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{At, Value};

impl<'s> Routers<'_, 's> {
    /// `fastify.register(plugin, { prefix })`.
    pub(super) fn registered(&self, arguments: &[At]) -> Vec<Effect<'s>> {
        let program = self.program;
        let Some(plugin) = arguments.first() else {
            return Vec::new();
        };
        let prefix = match arguments.get(1).map(|o| self.slot(*o, "prefix")) {
            None | Some(Slot::Absent) => vec![Shown::Whole(Pattern::default())],
            Some(Slot::Code(at)) => self.paths(at, Dialect::Fastify),
            Some(_) => vec![Shown::Start(Pattern::default())],
        };
        let open = |prefix: &[Shown]| {
            prefix
                .iter()
                .map(|p| match p {
                    Shown::Whole(below) | Shown::Start(below) => Effect::open(below.clone()),
                })
                .collect::<Vec<_>>()
        };
        let mount = |function: At, prefix: Vec<Shown>| {
            prefix
                .into_iter()
                .map(|p| match p {
                    Shown::Whole(below) => Effect::Mount {
                        below,
                        child: Key {
                            at: function,
                            param: Some((0, Vec::new())),
                        },
                    },
                    Shown::Start(below) => Effect::open(below),
                })
                .collect::<Vec<_>>()
        };
        match program.loaded(*plugin) {
            Value::Code(at) if is_function(program.kind(at)) => mount(at, prefix),
            // `fp(plugin)`: the plugin works on the server itself, so the prefix has no effect.
            Value::Code(at) if program.kind(at) == "call_expression" => {
                let Some(module) = program.module(at.file) else {
                    return open(&prefix);
                };
                let here = |node| At {
                    file: at.file,
                    node,
                };
                let wraps = module.tree.child(at.node, "function").is_some_and(|f| {
                    match program.value(here(f)) {
                        Value::Outside(o) => o.specifier == "fastify-plugin",
                        _ => false,
                    }
                });
                let inner = module.arguments(at.node);
                let keeps = inner
                    .get(1)
                    .is_some_and(|o| !matches!(self.slot(here(*o), "encapsulate"), Slot::Absent));
                match inner.first().map(|f| program.value(here(*f))) {
                    Some(Value::Code(f)) if wraps && !keeps && is_function(program.kind(f)) => {
                        mount(f, vec![Shown::Whole(Pattern::default())])
                    }
                    _ => open(&prefix),
                }
            }
            Value::Outside(outside) if known_package(&outside) => {
                self.of_plugin(outside.specifier, arguments.get(1), &prefix)
            }
            // Read 2026-12-22 on https://github.com/fastify/fastify-swagger-ui and
            // https://github.com/fastify/fastify-oauth2: the one address each of them adds.
            Value::Outside(outside)
                if matches!(outside.specifier, "@fastify/swagger-ui" | "@fastify/oauth2") =>
            {
                let (key, standard) = match outside.specifier {
                    "@fastify/swagger-ui" => ("routePrefix", Some("documentation")),
                    _ => ("startRedirectPath", None),
                };
                let below = match arguments.get(1).map(|o| self.slot(*o, key)) {
                    None | Some(Slot::Absent) => standard
                        .map(|s| Shown::Whole(Pattern(vec![Part::Text(s.to_string())])))
                        .into_iter()
                        .collect(),
                    Some(Slot::Code(at)) => self.paths(at, Dialect::Fastify),
                    Some(_) => vec![Shown::Start(Pattern::default())],
                };
                open(&below)
            }
            _ => open(&prefix),
        }
    }

    /// A plugin that adds no address, unless one of its options asks for one. Read 2026-12-22 on
    /// https://github.com/fastify/under-pressure; `exposeRoute` is of the versions of
    /// `@fastify/swagger` before the pages got a plugin of their own.
    pub(super) fn of_plugin(
        &self,
        specifier: &str,
        options: Option<&At>,
        prefix: &[Shown],
    ) -> Vec<Effect<'s>> {
        let (page, fields): (Option<&'static str>, Option<&'static str>) = match specifier {
            "@fastify/swagger" => (Some("exposeRoute"), None),
            "@fastify/under-pressure" => (Some("exposeStatusRoute"), None),
            "@fastify/multipart" => (None, Some("attachFieldsToBody")),
            _ => return Vec::new(),
        };
        let is_given = |key: Option<&'static str>| {
            let asked = options.zip(key);
            asked.is_some_and(|(o, key)| !matches!(self.slot(*o, key), Slot::Absent))
        };
        let mut effects = Vec::new();
        if is_given(page) {
            effects.extend(prefix.iter().map(|p| match p {
                Shown::Whole(below) | Shown::Start(below) => Effect::open(below.clone()),
            }));
        }
        if is_given(fields) {
            effects.extend(Effect::changed(Changes {
                needs: true,
                ..Changes::default()
            }));
        }
        effects
    }
}

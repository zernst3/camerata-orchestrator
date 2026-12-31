//! Functions of packages that make a tool from one object with its name, its schema and its code.
//!
//! Read in the packages the publishers ship: `openai` 7.83.0 (`helpers/zod.d.ts`),
//! `@anthropic-ai/sdk` 1.25.0 (`helpers/beta/zod.d.ts`, `json-schema.d.ts`), `@strands-agents/sdk`
//! 1.30.0 (`dist/src/tools/zod-tool.d.ts`) and `@copilotkit/react-core` 1.93.2
//! (`dist/index.d.mts`, `dist/v2/headless.d.mts`), on 2026-12-31. All of them hand the arguments to
//! the code first.

use super::described::Within;
use super::objects::{constant, members, object, Members};
use super::schema;
use crate::client_server::syntax::{At, Program, Value};
use crate::tool_ends::form::{About, DescribedFields, ValueKind};

/// A function of a package that makes a tool from its options.
pub(super) struct Helper {
    /// The path of a module, or a package that stands for all of its modules.
    package: &'static str,
    name: &'static str,
    pub(super) schema: &'static str,
    code: &'static str,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Without code in it, the app runs the tool where it gets the call.
    Sdk,
    /// The page runs it.
    Page,
    /// A part of the page answers, and gets the arguments under `args`.
    Shown,
}

const fn of(
    package: &'static str,
    name: &'static str,
    schema: &'static str,
    code: &'static str,
    kind: Kind,
) -> Helper {
    Helper {
        package,
        name,
        schema,
        code,
        kind,
    }
}

const ZOD: &str = "openai/helpers/zod";
const STANDARD: &str = "openai/helpers/standard-schema";
const PAGE: &str = "@copilotkit";

const HELPERS: &[Helper] = &[
    of(
        STANDARD,
        "standardFunction",
        "parameters",
        "function",
        Kind::Sdk,
    ),
    of(
        STANDARD,
        "standardResponsesFunction",
        "parameters",
        "function",
        Kind::Sdk,
    ),
    of(ZOD, "zodFunction", "parameters", "function", Kind::Sdk),
    of(
        ZOD,
        "zodResponsesFunction",
        "parameters",
        "function",
        Kind::Sdk,
    ),
    of(
        "@anthropic-ai/sdk/helpers/beta/zod",
        "betaZodTool",
        "inputSchema",
        "run",
        Kind::Sdk,
    ),
    of(
        "@anthropic-ai/sdk/helpers/beta/json-schema",
        "betaTool",
        "inputSchema",
        "run",
        Kind::Sdk,
    ),
    of(
        "@strands-agents/sdk",
        "tool",
        "inputSchema",
        "callback",
        Kind::Page,
    ),
    of(PAGE, "useFrontendTool", "parameters", "handler", Kind::Page),
    of(
        PAGE,
        "registerFrontendTool",
        "parameters",
        "handler",
        Kind::Page,
    ),
    of(
        PAGE,
        "useCopilotAction",
        "parameters",
        "handler",
        Kind::Page,
    ),
    of(PAGE, "defineTool", "parameters", "execute", Kind::Page),
    of(
        PAGE,
        "useHumanInTheLoop",
        "parameters",
        "render",
        Kind::Shown,
    ),
    of(PAGE, "useComponent", "parameters", "render", Kind::Page),
];

impl Helper {
    /// The code of the tool with these options: its key, where it stands, and the key of its first
    /// parameter that the arguments are under.
    pub(super) fn code(&self, parts: &Members<'_>) -> Option<(&'static str, At, Option<Within>)> {
        let within = (self.kind == Kind::Shown).then_some(Within::Always("args"));
        Some((self.code, parts.get(self.code)?, within))
    }

    /// Whether the app itself runs a tool that has no code here.
    pub(super) fn is_run_by_the_app(&self) -> bool {
        self.kind == Kind::Sdk
    }
}

/// The fields that a schema at `at` names, or a list of them.
pub(super) fn fields(program: &Program<'_>, at: At) -> DescribedFields {
    match program.value(at) {
        Value::Code(list) if program.kind(list) == "array" => listed(program, list),
        _ => schema::fields(program, at),
    }
}

/// `[{ name: "city", type: "string", required: false }]`. The model must give each one that does
/// not say otherwise.
fn listed(program: &Program<'_>, list: At) -> DescribedFields {
    let mut found = DescribedFields::none();
    let Some(module) = program.module(list.file) else {
        return DescribedFields::not_shown();
    };
    for node in module.tree.children(list.node) {
        let one = object(program, At { node, ..list }).map(|one| members(program, one));
        let name = one.as_ref().and_then(|one| one.get("name"));
        let name = name.and_then(|name| constant(program, name));
        let (Some(one), Some(name)) = (one, name) else {
            found.whole = false;
            continue;
        };
        let text = |key: &str| {
            Some(
                program
                    .module(one.get(key)?.file)?
                    .tree
                    .text(one.get(key)?.node),
            )
        };
        let is_needed = match text("required") {
            None => one.whole,
            Some(said) => said != "false",
        };
        let kind = match one
            .get("type")
            .and_then(|at| constant(program, at))
            .as_deref()
        {
            // Without a word it is a text.
            None if one.get("type").is_none() && one.whole => Some(ValueKind::Text),
            Some("string") => Some(ValueKind::Text),
            Some("number") => Some(ValueKind::Number),
            Some("boolean") => Some(ValueKind::YesOrNo),
            Some("object") => Some(ValueKind::Object(None)),
            Some(kind) if kind.ends_with("[]") => Some(ValueKind::List),
            _ => None,
        };
        let about = About {
            may_miss: text("required") == Some("false"),
            kind,
            ..About::default()
        };
        found.needed.insert(name.clone(), is_needed);
        found.about.insert(name, about);
    }
    found
}

/// The helper a call uses, with its options.
pub(super) fn helper(program: &Program<'_>, call: At) -> Option<(At, &'static Helper)> {
    let module = program.module(call.file)?;
    let callee = module.tree.child(call.node, "function")?;
    let callee = At {
        node: callee,
        ..call
    };
    let Value::Outside(outside) = program.value(callee) else {
        return None;
    };
    let from = outside.specifier.trim_end_matches(".js");
    let is_from = |package: &str| {
        let rest = from.strip_prefix(package);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let mut helpers = HELPERS.iter();
    let found = helpers.find(|h| outside.path == [h.name] && is_from(h.package))?;
    let first = module.arguments(call.node).first().copied()?;
    let first = At {
        node: first,
        ..call
    };
    Some((first, found))
}

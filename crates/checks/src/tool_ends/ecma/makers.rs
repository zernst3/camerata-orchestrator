//! Tools a library makes and runs: `tool({ inputSchema, execute })` of the package `ai`, and the
//! same idea in others. The library checks the arguments and hands them to the code first, so the
//! two ends of such a tool stand side by side and only the fields can differ.
//!
//! The forms were read on 2026-12-29 in the packages the publishers ship: `ai` 7.1.22
//! (`docs/07-reference/01-ai-sdk-core/20-tool.mdx`, `22-dynamic-tool.mdx`, `25-json-schema.mdx`;
//! the older `parameters` in `docs/08-migration-guides/26-migration-guide-5-0.mdx`),
//! `@openai/agents-core` 0.25.0 (`dist/tool.d.ts`) and `@modelcontextprotocol/sdk` 1.32.3
//! (`server/mcp.d.ts`: `registerTool`, and `tool`, which it takes the place of),
//! `@langchain/core` 1.5.7 (`dist/tools/index.d.ts`) and `@mastra/core` 1.91.0
//! (`dist/tools/tool.d.ts`, `dist/tools/types.d.ts`).

use super::described::Within;
use super::objects::{function, members, object};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::tree::NodeId;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// Functions followed into one another for the code behind a tool.
const MAX_WRAPPERS: usize = 4;

/// The keys of a tool that a library reads, for its schema and for its code.
const SCHEMA_KEYS: &[&str] = &["inputSchema", "parameters"];
const CODE_KEY: &str = "execute";

/// A tool as it is given to the library that makes it.
pub(super) struct Made<'s> {
    /// `None`: the name is the key it stands under where the model gets it.
    pub(super) name: Option<At>,
    pub(super) schema: Schema,
    pub(super) code: Code<'s>,
    /// The code may get the arguments under this key of its first parameter.
    pub(super) within: Option<Within>,
}

pub(super) enum Schema {
    At(At),
    /// It takes no fields.
    Without,
    NotShown,
}

pub(super) enum Code<'s> {
    /// The key it stands under, and where.
    At(&'s str, At),
    /// The tool has none, so whoever gets the call answers it.
    Without,
    NotShown,
}

/// The packages above whose functions are given tools for a model.
const GIVES: &[&str] = &["@langchain/", "langchain", "@mastra/"];

/// Whether the tools that a module makes are read here.
pub(super) fn reads(specifier: &str) -> bool {
    ["@langchain/core/tools", "langchain", "@mastra/core"]
        .iter()
        .any(|known| *known == specifier || specifier == format!("{known}/tools"))
        || hands_on_langchain(specifier)
}

/// Whether a package of somebody else gives out what `langchain` has: `@acme/agents/langchain/tools`.
fn hands_on_langchain(specifier: &str) -> bool {
    let is_file = specifier.starts_with(['.', '~', '#', '/']);
    let mut parts = specifier.split('/').skip(1);
    !is_file && parts.any(|part| part == "langchain")
}

/// Whether a package takes tools for a model that are made in a way read here.
pub(super) fn gives_to_a_model(package: &str) -> bool {
    GIVES.iter().any(|known| package.starts_with(known))
}

/// How the arguments of the function that makes a tool are laid out.
#[derive(Clone, Copy)]
enum Takes {
    /// `tool({ inputSchema, execute })`, with or without a `name`.
    Options,
    /// `registerTool(name, { inputSchema }, code)`.
    NameOptionsCode,
    /// `registerAppTool(server, name, { inputSchema }, code)`.
    ServerNameOptionsCode,
    /// `tool(name, description?, fields?, notes?, code)`.
    NameFieldsCode,
    /// `tool(name, description, fields, code, notes?)`, each at its own place.
    InOrder,
    /// `tool(code, { name, schema })`.
    CodeOptions,
    /// `createTool({ id, inputSchema, execute })`, whose code got `{ context }` with the arguments
    /// in it before version 1 of the package.
    InContext,
}

/// The functions of packages that make a tool. A package stands for its modules too.
const MAKERS: &[(&str, &str, Takes)] = &[
    ("ai", "tool", Takes::Options),
    ("ai", "dynamicTool", Takes::Options),
    ("@ai-sdk/provider-utils", "tool", Takes::Options),
    ("@ai-sdk/provider-utils", "dynamicTool", Takes::Options),
    ("@openai/agents", "tool", Takes::Options),
    ("@openai/agents-core", "tool", Takes::Options),
    ("@openai/agents-realtime", "tool", Takes::Options),
    // 0.3.358, `sdk.d.ts`, read on 2026-12-30.
    ("@anthropic-ai/claude-agent-sdk", "tool", Takes::InOrder),
    ("@langchain/core", "tool", Takes::CodeOptions),
    ("langchain", "tool", Takes::CodeOptions),
    ("@mastra/core", "createTool", Takes::InContext),
    // 2.2.0, `dist/src/server/index.d.ts`, read on 2026-12-31.
    (
        "@modelcontextprotocol/ext-apps",
        "registerAppTool",
        Takes::ServerNameOptionsCode,
    ),
];

const MCP: &str = "@modelcontextprotocol/";

/// The function that the tool made by `call` holds under `key`.
pub(super) fn code_under(program: &Program<'_>, call: At, key: &str) -> Option<At> {
    match made(program, call)?.code {
        Code::At(own, at) if own == key => function(program, at),
        _ => None,
    }
}

/// The tool that the call at `call` makes.
pub(super) fn made<'s>(program: &Program<'s>, call: At) -> Option<Made<'s>> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let here = |node| At { node, ..call };
    let callee = module.bare(tree.child(call.node, "function")?);
    // Most calls are something else, and their name says so.
    let last = if tree.is(callee, "member_expression") {
        tree.text(tree.child(callee, "property")?)
    } else {
        tree.text(callee)
    };
    let takes = match program_maker(program, here(callee)) {
        Some(takes) => takes,
        None => on_a_server(program, call, callee, last)?,
    };
    let mut arguments: Vec<At> = module.arguments(call.node).into_iter().map(here).collect();
    if matches!(takes, Takes::ServerNameOptionsCode) && !arguments.is_empty() {
        arguments.remove(0);
    }
    match takes {
        Takes::Options => of_options(program, *arguments.first()?),
        Takes::InContext => {
            let options = *arguments.first()?;
            let made = of_options(program, options)?;
            let id = members(program, object(program, options)?).get("id");
            Some(Made {
                name: made.name.or(id),
                within: Some(Within::Perhaps("context")),
                ..made
            })
        }
        Takes::CodeOptions => {
            let [code, options, ..] = arguments.as_slice() else {
                return None;
            };
            let parts = members(program, object(program, *options)?);
            Some(Made {
                name: Some(parts.get("name")?),
                schema: parts.get("schema").map_or(Schema::NotShown, Schema::At),
                code: Code::At(CODE_KEY, *code),
                within: None,
            })
        }
        Takes::NameOptionsCode | Takes::ServerNameOptionsCode => {
            let [name, options, code, ..] = arguments.as_slice() else {
                return None;
            };
            let schema = match object(program, *options).map(|o| members(program, o)) {
                Some(parts) => match parts.get("inputSchema") {
                    Some(at) => Schema::At(at),
                    None if parts.whole => Schema::Without,
                    None => Schema::NotShown,
                },
                None => Schema::NotShown,
            };
            Some(Made {
                name: Some(*name),
                schema,
                code: Code::At(CODE_KEY, *code),
                within: None,
            })
        }
        Takes::InOrder => {
            let [name, _, fields, code, ..] = arguments.as_slice() else {
                return None;
            };
            Some(Made {
                name: Some(*name),
                schema: Schema::At(*fields),
                code: Code::At(CODE_KEY, *code),
                within: None,
            })
        }
        Takes::NameFieldsCode => {
            let (name, rest) = arguments.split_first()?;
            let (code, between) = rest.split_last()?;
            // The description is a text. What tells a page about the tool stands after the fields.
            let fields = between.iter().find(|at| !is_text(program, **at));
            let schema = match fields {
                Some(at) if super::schema::is_notes(program, *at) => Schema::Without,
                Some(at) => Schema::At(*at),
                None => Schema::Without,
            };
            Some(Made {
                name: Some(*name),
                schema,
                code: Code::At(CODE_KEY, *code),
                within: None,
            })
        }
    }
}

fn is_text(program: &Program<'_>, at: At) -> bool {
    matches!(program.value(at), Value::Code(code)
        if matches!(program.kind(code), "string" | "template_string" | "binary_expression"))
}

fn program_maker(program: &Program<'_>, callee: At) -> Option<Takes> {
    let Value::Outside(outside) = program.value(callee) else {
        return None;
    };
    let last = outside.path.last()?;
    let is_from = |package: &str| {
        outside
            .specifier
            .strip_prefix(package)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let found = MAKERS
        .iter()
        .find(|(package, name, _)| name == last && is_from(package));
    let found = found.map(|(.., takes)| *takes);
    let is_handed_on = *last == "tool" && hands_on_langchain(outside.specifier);
    found.or(is_handed_on.then_some(Takes::CodeOptions))
}

/// `server.registerTool(...)` and `server.tool(...)`, in a file that knows the package.
fn on_a_server(program: &Program<'_>, call: At, callee: NodeId, name: &str) -> Option<Takes> {
    let takes = match name {
        "registerTool" => Takes::NameOptionsCode,
        "tool" => Takes::NameFieldsCode,
        _ => return None,
    };
    let module = program.module(call.file)?;
    let arguments = module.arguments(call.node);
    let is_method = module.tree.is(callee, "member_expression");
    let first = At {
        node: *arguments.first()?,
        ..call
    };
    let last = At {
        node: *arguments.last()?,
        ..call
    };
    let is_code = matches!(program.value(last), Value::Code(code)
        if is_function(program.kind(code)) || program.kind(code) == "call_expression");
    // `registerTool` is a name of its own. `tool` is not.
    let is_known = matches!(takes, Takes::NameOptionsCode)
        || module.specifiers().iter().any(|s| s.starts_with(MCP));
    (is_method && arguments.len() >= 2 && is_text(program, first) && is_code && is_known)
        .then_some(takes)
}

/// The code of `server.registerTool(tool.name, { .. }, code)` or `server.tool(..)`, whose name is made while the app
/// runs: a loop over a list of tools. The library hands it the arguments first all the same.
pub(super) fn code_without_a_name(program: &Program<'_>, call: At) -> Option<At> {
    let module = program.module(call.file)?;
    let tree = &module.tree;
    let callee = module.bare(tree.child(call.node, "function")?);
    let name = tree.child(callee, "property")?;
    let arguments = module.arguments(call.node);
    let [first, .., code] = arguments.as_slice() else {
        return None;
    };
    let here = |node| At { node, ..call };
    let is_known = match tree.text(name) {
        "registerTool" => arguments.len() == 3,
        // A name that is handed in alone is the one a wrapper is called with.
        "tool" => {
            let is_handed_in = matches!(program.value(here(*first)), Value::Param(_, param)
                if param.path.is_empty());
            !is_handed_in && module.specifiers().iter().any(|s| s.starts_with(MCP))
        }
        _ => false,
    };
    let is_it = is_known && !is_text(program, here(*first));
    is_it.then(|| code_behind(program, here(*code)))?
}

/// The tool behind `tool({ ... })`.
pub(super) fn of_options<'s>(program: &Program<'s>, options: At) -> Option<Made<'s>> {
    let parts = members(program, object(program, options)?);
    let shown = |key: &str| {
        parts
            .get(key)
            .filter(|at| !matches!(program.value(*at), Value::Absent))
    };
    Some(Made {
        name: shown("name"),
        schema: match SCHEMA_KEYS.iter().find_map(|key| shown(key)) {
            Some(at) => Schema::At(at),
            None => Schema::NotShown,
        },
        code: match shown(CODE_KEY) {
            Some(at) => Code::At(CODE_KEY, at),
            None if parts.whole => Code::Without,
            None => Code::NotShown,
        },
        within: None,
    })
}

/// The packages whose function that makes a tool gives back what it gets.
const GIVES_BACK: &[&str] = &["ai", "@ai-sdk/provider-utils"];

/// The options in `tool({ description, inputSchema })` of the package `ai`, which are the tool.
pub(super) fn given_back(program: &Program<'_>, at: At) -> Option<At> {
    let Value::Code(call) = program.value(at) else {
        return None;
    };
    let module = program.module(call.file)?;
    let callee = module.tree.child(call.node, "function")?;
    let Value::Outside(outside) = program.value(At {
        node: callee,
        ..call
    }) else {
        return None;
    };
    let is_it = GIVES_BACK.contains(&outside.specifier) && outside.path.last() == Some(&"tool");
    let options = module.arguments(call.node).into_iter().next();
    let options = options.filter(|_| is_it).map(|node| At { node, ..call });
    object(program, options?)
}

/// The function that gets the arguments, behind what is given as a tool's code. A wrapper that
/// only calls the function it is given is looked through.
pub(super) fn code_behind(program: &Program<'_>, at: At) -> Option<At> {
    behind(program, at, MAX_WRAPPERS)
}

fn behind(program: &Program<'_>, at: At, left: usize) -> Option<At> {
    let left = left.checked_sub(1)?;
    let Value::Code(code) = program.value(at) else {
        return None;
    };
    if is_function(program.kind(code)) {
        return Some(code);
    }
    let module = program.module(code.file)?;
    if program.kind(code) != "call_expression" {
        return None;
    }
    let arguments: Vec<At> = module
        .arguments(code.node)
        .into_iter()
        .map(|node| At { node, ..code })
        .collect();
    let is_code = |at: &At| matches!(program.value(*at), Value::Code(inner) if is_function(program.kind(inner)));
    let Some(wrapper) = program.callee(code) else {
        // A package that is given one function gives back one that calls it.
        let mut given = arguments.into_iter().filter(is_code);
        let only = given.next().filter(|_| given.next().is_none());
        return only.and_then(|at| behind(program, at, left));
    };
    let returns = program.returns(wrapper);
    let [returned] = returns.as_slice() else {
        return None;
    };
    let made = behind(program, *returned, left)?;
    // `withErrors(code)` that gives back `(args) => code(args)`, also with `made(..)` for the code.
    let mut given = arguments.into_iter().enumerate();
    let handed = given.find(|(index, _)| passes_on(program, wrapper, *index, made));
    match handed {
        Some((_, at)) if is_code(&at) => behind(program, at, left),
        // One that is not shown is met again where it is called.
        Some((_, at)) => Some(behind(program, at, left).unwrap_or(made)),
        None => Some(made),
    }
}

/// Whether `made`, which `wrapper` gives back, calls the function the wrapper got as its argument
/// `index`, with what it gets itself.
fn passes_on(program: &Program<'_>, wrapper: At, index: usize, made: At) -> bool {
    let (Some(outer), Some(module)) = (program.module(wrapper.file), program.module(made.file))
    else {
        return false;
    };
    let Some((_, name)) = super::roles::parameter_name(outer, wrapper.node, index) else {
        return false;
    };
    let name = outer.tree.text(name);
    let Some((_, first)) = super::roles::parameter_name(module, made.node, 0) else {
        return false;
    };
    let tree = &module.tree;
    let first = tree.text(first);
    let bare = first.trim_start_matches("...");
    wrapper.file == made.file
        && tree
            .subtree(made.node)
            .filter(|node| tree.is(*node, "call_expression"))
            .any(|call| {
                let callee = tree.child(call, "function").map(|c| tree.text(c));
                let given = module.arguments(call).first().copied();
                callee == Some(name)
                    && given.is_some_and(|given| {
                        tree.text(given).trim_start_matches("...") == plain_key(bare)
                    })
            })
}

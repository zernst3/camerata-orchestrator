//! Tools that are no dict: a function under a decorator of a library, a class of the repository
//! with a name and a schema, and an object made of such a class.
//!
//! Read on 2026-12-29 in the packages: `openai-agents` 0.30.0, `mcp` 2.4.1, `claude-agent-sdk`
//! 0.2.205 and `langchain-core` 1.9.8. In `mcp` before version 2 the server is called `FastMCP`,
//! and `fastmcp` has one of the same name.

use super::dicts::{outside, Members};
use super::reads::RunAs;
use super::schema::is_schema;
use super::wrappers::code_beside;

use crate::client_server::syntax::At;
use crate::extract::python_program::{Parameter, PythonProgram, Star, Value};
use crate::tool_ends::compare::words;

/// How the code of a tool gets the fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Takes {
    /// As the call says that runs what tools hold under this key.
    ByCall(String),
    /// Each as a parameter of its own.
    Each,
    /// All of them as one dict, which is the parameter with this index.
    AsOne(usize),
    /// All of them as the text the model wrote, which is the parameter with this index.
    AsText(usize),
}

/// A tool that a library makes from a function.
pub(super) struct Decorated {
    /// The key the name stands under. Without it the function gives the name.
    pub(super) name: Option<At>,
    pub(super) schema: Option<At>,
    pub(super) takes: Takes,
}

struct Library {
    /// The full names of the decorator.
    paths: &'static [&'static str],
    /// The class whose object has the decorator as a method, `mcp.tool()`.
    on: &'static [&'static str],
    name: &'static str,
    schema: Option<&'static str>,
    /// The parts that may be given by their place.
    in_order: &'static [&'static str],
    /// The function gets the fields as one dict.
    as_one: bool,
}

const LIBRARIES: &[Library] = &[
    Library {
        paths: &["agents.function_tool", "agents.tool.function_tool"],
        on: &[],
        name: "name_override",
        schema: None,
        in_order: &[],
        as_one: false,
    },
    Library {
        paths: &["tool"],
        on: &[
            "mcp.server.MCPServer",
            "mcp.server.mcpserver.MCPServer",
            "mcp.server.fastmcp.FastMCP",
            "mcp.server.FastMCP",
            "fastmcp.FastMCP",
            "fastmcp.server.FastMCP",
        ],
        name: "name",
        schema: None,
        in_order: &["name"],
        as_one: false,
    },
    Library {
        paths: &["claude_agent_sdk.tool", "claude_code_sdk.tool"],
        on: &[],
        name: "name",
        schema: Some("input_schema"),
        in_order: &["name", "description", "input_schema"],
        as_one: true,
    },
    Library {
        paths: &[
            "langchain_core.tools.tool",
            "langchain.tools.tool",
            "langchain.agents.tool",
        ],
        on: &[],
        name: "name_or_callable",
        schema: Some("args_schema"),
        in_order: &["name_or_callable"],
        as_one: false,
    },
];

/// Parameters that the library fills, by the last word of their type.
const FILLED: &[&str] = &[
    "RunContextWrapper",
    "ToolContext",
    "Context",
    "RunContext",
    "ToolRuntime",
];

/// The tool that a decorator above the function at `code` makes.
pub(super) fn decorated(program: &PythonProgram<'_>, code: At) -> Option<Decorated> {
    let found = program.decorators(code).into_iter().find_map(|decorator| {
        let is_called = program.kind(decorator) == "call";
        let callee = match is_called {
            true => program.child(decorator, "function")?,
            false => decorator,
        };
        let library = LIBRARIES.iter().find(|l| is_of(program, callee, l))?;
        Some((library, is_called.then_some(decorator)))
    });
    let (library, call) = found?;
    let options = call.map_or_else(
        || Members::of(Vec::new()),
        |call| by_name(program, call, library.in_order),
    );
    let schema = library.schema.and_then(|key| options.get(key));
    let first = filled_by_the_model(program, code).first().map(|(i, _)| *i);
    Some(Decorated {
        name: options.get(library.name),
        schema,
        takes: match library.as_one {
            true => Takes::AsOne(first?),
            false => Takes::Each,
        },
    })
}

fn is_of(program: &PythonProgram<'_>, callee: At, library: &Library) -> bool {
    if library.on.is_empty() {
        return matches!(program.value(callee), Value::Outside(full)
            if library.paths.contains(&full.as_str()));
    }
    let method = program
        .child(callee, "attribute")
        .map(|m| program.source(m));
    let on = program.child(callee, "object").map(|on| program.value(on));
    method.is_some_and(|method| library.paths.contains(&method))
        && matches!(on, Some(Value::Code(made))
            if outside(program, made).is_some_and(|full| library.on.contains(&full.as_str())))
}

/// The arguments of a call by their names. The ones without get those of `in_order`.
pub(super) fn by_name(program: &PythonProgram<'_>, call: At, in_order: &[&str]) -> Members {
    let mut whole = true;
    let mut order = in_order.iter();
    let mut list = Vec::new();
    for argument in program.arguments(call) {
        let name = match (argument.name, argument.star) {
            (Some(name), Star::None) => Some(name),
            (None, Star::None) => order.next().copied(),
            _ => None,
        };
        match name {
            Some(name) => list.push((
                name.to_string(),
                At {
                    node: argument.value,
                    ..call
                },
            )),
            None => whole = false,
        }
    }
    let mut found = Members::of(list);
    found.whole = whole;
    found
}

/// Whether a package or a part of it is read here, by the full name of what is imported.
pub(super) fn reads(path: &str) -> bool {
    READ.iter().any(|known| {
        path.strip_prefix(known)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

const READ: &[&str] = &[
    "agents",
    "mcp.server",
    "mcp.shared",
    "mcp.types",
    "mcp_types",
    "fastmcp.FastMCP",
    "fastmcp.Context",
    "fastmcp.server",
];

/// The parameters the model fills, each with its index: all but `self` and what the library gives.
pub(super) fn filled_by_the_model<'s>(
    program: &PythonProgram<'s>,
    function: At,
) -> Vec<(usize, Parameter<'s>)> {
    let is_filled = |(index, parameter): &(usize, Parameter<'_>)| {
        let kind = parameter.annotation.map(|node| {
            let kind = program.source(At { node, ..function });
            let kind = kind.trim_matches(['"', '\'']);
            let kind = kind.split('[').next().unwrap_or_default();
            kind.rsplit('.').next().unwrap_or_default()
        });
        (*index == 0 && matches!(parameter.name, "self" | "cls"))
            || kind.is_some_and(|kind| FILLED.contains(&kind))
    };
    let parameters = program.parameters(function).into_iter().enumerate();
    parameters.filter(|one| !is_filled(one)).collect()
}

/// The keys a class or a call gives the schema of a tool under.
const SCHEMAS: &[&str] = &[
    "input_schema",
    "inputSchema",
    "parameters",
    "args_schema",
    "parameters_json_schema",
    "schema",
];

/// Methods that run a tool, when no call shows which one does.
const METHODS: &[&str] = &[
    "execute", "run", "_run", "__call__", "call", "invoke", "forward", "handle", "_execute",
    "arun", "_arun",
];

/// Names of the one parameter that gets all fields.
pub(super) const WHOLE: &[&str] = &[
    "args",
    "arguments",
    "input",
    "inputs",
    "params",
    "parameters",
    "tool_input",
    "tool_args",
    "kwargs",
    "payload",
    "data",
];

/// A tool that a class of the repository is.
pub(super) struct Class {
    pub(super) name: At,
    pub(super) schema: At,
    pub(super) code: At,
    pub(super) takes: Takes,
}

/// The tool that the class at `class` is. `run_by`: the methods that some call gives the arguments
/// of a tool call. The class is one when it says a name and a schema, as its own attributes or to
/// the class it is made from, and has a method that runs it.
pub(super) fn class(
    program: &PythonProgram<'_>,
    run_by: &RunAs<'_, '_, '_>,
    class: At,
) -> Option<Class> {
    let (name, schema) = said_to_base(program, class).or_else(|| said_itself(program, class))?;
    if !is_schema(program, schema) {
        return None;
    }
    let (code, takes) = runs(program, run_by, class)?;
    Some(Class {
        name,
        schema,
        code,
        takes,
    })
}

/// Words of a method that gives back the description of the tool its class is.
const DESCRIBES: &[&str] = &[
    "schema",
    "definition",
    "declaration",
    "params",
    "param",
    "spec",
    "specification",
    "describe",
    "description",
    "dict",
    "openai",
    "anthropic",
];

/// The code of the tool whose description the dict at `code` is, when a method of a class gives
/// that dict back and the class has the method that runs it:
/// `def schema(self): return {"name": ".."}` beside `def run(self, city)`.
pub(super) fn beside(
    program: &PythonProgram<'_>,
    run_by: &RunAs<'_, '_, '_>,
    code: At,
) -> Option<(At, Takes)> {
    let tree = program.tree(code.file)?;
    if !tree.is(tree.parent(code.node), "return_statement") {
        return None;
    }
    let method = program.function_of(code)?;
    let class = program.class_of_method(method)?;
    let own = words(program.source(program.child(method, "name")?));
    if !own.iter().any(|word| DESCRIBES.contains(&word.as_str())) {
        return None;
    }
    runs(program, run_by, class).filter(|(runs, _)| *runs != method)
}

/// The class whose own description is written once more where its name is `name`: `self.name` in
/// `{"name": self.name, "parameters": self.parameters}`.
pub(super) fn describes_itself(
    program: &PythonProgram<'_>,
    name: At,
    schema: Option<At>,
) -> Option<At> {
    let is_own = |at: At| program.source(at).starts_with("self.");
    let is_it = program.source(name) == "self.name" && schema.is_none_or(is_own);
    program.class_of_method(program.function_of(name).filter(|_| is_it)?)
}

/// The method that runs the tool which a class is.
fn runs(program: &PythonProgram<'_>, run_by: &RunAs<'_, '_, '_>, class: At) -> Option<(At, Takes)> {
    let method = |name: &str| match program.attribute(class, name) {
        Value::Code(code) if program.kind(code) == "function_definition" => Some(code),
        _ => None,
    };
    let tree = program.tree(class.file)?;
    let body = program.child(class, "body")?;
    let own = tree.children(body.node).filter_map(|line| {
        let line = match tree.is(line, "decorated_definition") {
            true => tree.child(line, "definition")?,
            false => line,
        };
        let name = tree
            .child(line, "name")
            .filter(|_| tree.is(line, "function_definition"))?;
        Some(tree.text(name))
    });
    let is_run = |name: &&str| !name.starts_with("__init") && run_by.contains(name);
    if let Some((name_of, code)) = own.filter(is_run).find_map(|n| Some((n, method(n)?))) {
        return Some((code, Takes::ByCall(name_of.to_string())));
    }
    let code = METHODS.iter().find_map(|name| method(name))?;
    Some((code, as_written(program, code)))
}

/// How a function gets the fields, by its parameters alone.
fn as_written(program: &PythonProgram<'_>, code: At) -> Takes {
    // `def run(args, **context)`: the app gives the rest.
    let is_rest = |rest: &Parameter<'_>| rest.star == Star::Two;
    match filled_by_the_model(program, code).as_slice() {
        [(index, first), rest @ ..]
            if first.star == Star::None
                && WHOLE.contains(&first.name)
                && rest.iter().all(|(_, one)| is_rest(one)) =>
        {
            Takes::AsOne(*index)
        }
        _ => Takes::Each,
    }
}

/// How a function gets the fields when no call shows it. `None`: its parameters don't say.
pub(super) fn takes_alone(program: &PythonProgram<'_>, code: At, schema: At) -> Option<Takes> {
    let takes = as_written(program, code);
    let described = super::schema::fields(program, schema);
    let is_one = |name: &str| described.needed.contains_key(name);
    let parameters = filled_by_the_model(program, code);
    let is_field = |one: &(usize, Parameter<'_>)| is_one(one.1.name);
    if parameters.len() > 1 && parameters.first().is_some_and(is_field) {
        return Some(Takes::Each);
    }
    let is_sure = takes != Takes::Each || parameters.iter().any(|(_, p)| is_one(p.name));
    is_sure.then_some(takes)
}

/// `super().__init__(name="..", input_schema={..})`.
fn said_to_base(program: &PythonProgram<'_>, class: At) -> Option<(At, At)> {
    let mut calls = calls_of_base(program, class);
    calls.find_map(|call| parts(program, &by_name(program, call, &[])))
}

/// The calls `super().__init__(..)` in a class.
fn calls_of_base<'p>(
    program: &'p PythonProgram<'_>,
    class: At,
) -> impl Iterator<Item = At> + use<'p> {
    let tree = program.tree(class.file).into_iter();
    let calls = tree.flat_map(move |tree| {
        tree.subtree(class.node).filter(|node| {
            let callee = tree.child(*node, "function");
            let callee = callee.filter(|_| tree.is(*node, "call"));
            callee
                .map(|c| tree.text(c))
                .is_some_and(|callee| callee.starts_with("super(") && callee.ends_with(".__init__"))
        })
    });
    calls.map(move |node| At { node, ..class })
}

/// The text of `self.name` when the class around it hands it to the class it is made from, which
/// keeps it: `super().__init__("find_ship")` for `def __init__(self, name): self.name = name`.
pub(super) fn name_from_base(program: &PythonProgram<'_>, name: At) -> Option<String> {
    let Value::Param {
        function: init,
        index,
    } = program.value(name)
    else {
        return None;
    };
    let class = program.class_of_method(program.function_of(name)?)?;
    let base = program
        .class_of_method(init)
        .filter(|base| *base != class)?;
    let in_base = program.source(program.child(init, "name")?) == "__init__";
    let wanted = program.parameters(init).get(index)?.name;
    let mut calls = calls_of_base(program, class).filter(|_| in_base && base != class);
    let (call, more) = (calls.next()?, calls.next());
    let order = program.parameters(init).into_iter().skip(1);
    let order: Vec<&str> = order.map(|p| p.name).collect();
    let given = by_name(program, call, &order).get(wanted)?;
    program.text(given).filter(|_| more.is_none())
}

fn parts(program: &PythonProgram<'_>, given: &Members) -> Option<(At, At)> {
    let name = given
        .get("name")
        .filter(|name| program.text(*name).is_some())?;
    Some((name, given.get(schema_key(given)?)?))
}

/// The key a schema stands under.
pub(super) fn schema_key(given: &Members) -> Option<&'static str> {
    let mut keys = SCHEMAS.iter().copied();
    keys.find(|key| given.get(key).is_some())
}

/// `name = ".."` and `input_schema = {..}` in the class, one of them its own.
fn said_itself(program: &PythonProgram<'_>, class: At) -> Option<(At, At)> {
    let is_own = |key| !program.bound(class.file, (class.node, key)).is_empty();
    if !is_own("name") && !SCHEMAS.iter().any(|key| is_own(key)) {
        return None;
    }
    let value = |key| match program.attribute(class, key) {
        Value::Code(at) => Some(at),
        _ => None,
    };
    let name = value("name").filter(|name| program.text(*name).is_some())?;
    let schema = SCHEMAS.iter().find_map(|key| value(key))?;
    Some((name, schema))
}

/// What the call at `call` gives an object of a class of the repository that holds a tool:
/// `Tool(name="..", input_schema={..}, handler=run)`.
pub(super) fn object(program: &PythonProgram<'_>, call: At) -> Option<Members> {
    let callee = program.child(call, "function")?;
    let Value::Code(made) = program.value(callee) else {
        return None;
    };
    if program.kind(made) != "class_definition" {
        return None;
    }
    let in_order: Vec<&str> = match program.callee(call) {
        Some(init) => {
            let parameters = program.parameters(init).into_iter().skip(1);
            parameters.map(|p| p.name).collect()
        }
        None => {
            let fields = fields_in_order(program, made).into_iter();
            fields.map(|(name, _)| name).collect()
        }
    };
    let given = by_name(program, call, &in_order);
    let (_, schema) = parts(program, &given)?;
    is_schema(program, schema).then_some(given)
}

/// The names of the fields of a dataclass and their types, in the order it takes them.
pub(super) fn fields_in_order<'s>(
    program: &PythonProgram<'s>,
    class: At,
) -> Vec<(&'s str, &'s str)> {
    let Some((tree, body)) = program
        .tree(class.file)
        .and_then(|tree| Some((tree, tree.child(class.node, "body")?)))
    else {
        return Vec::new();
    };
    let lines = tree
        .children(body)
        .filter(|n| tree.is(*n, "expression_statement"));
    lines
        .filter_map(|line| tree.children(line).next())
        .filter(|n| tree.is(*n, "assignment"))
        .filter_map(|n| {
            let (name, kind) = (tree.child(n, "left")?, tree.child(n, "type")?);
            Some((tree.text(name), tree.text(kind)))
        })
        .collect()
}

/// The key under which an object of the repository holds its code, and the code.
pub(super) fn held(program: &PythonProgram<'_>, given: &Members) -> Option<(String, At)> {
    run_of(program, given.list.iter())
}

/// Words of a key whose function is asked about a tool and does not run it: `check_fn`,
/// `is_enabled`, `schema_overrides`.
const ASKED: &[&str] = &[
    "check",
    "is",
    "has",
    "can",
    "enabled",
    "available",
    "condition",
    "when",
    "valid",
    "validate",
    "validator",
    "override",
    "overrides",
    "schema",
    "schemas",
    "deadline",
    "timeout",
    "cost",
    "format",
    "formatter",
    "render",
    "renderer",
    "describe",
    "description",
];

/// The function among some entries that runs the tool, with its key.
pub(super) fn run_of<'a>(
    program: &PythonProgram<'_>,
    all: impl Iterator<Item = &'a (String, At)>,
) -> Option<(String, At)> {
    let functions = all.filter_map(|(key, at)| Some((key, code_beside(program, *at)?)));
    let functions: Vec<(&String, At)> = functions.collect();
    let runs = |(key, _): &&(&String, At)| {
        let words = crate::tool_ends::compare::words(key);
        !words.iter().any(|word| ASKED.contains(&word.as_str()))
    };
    let found = functions.iter().find(runs).or(match functions.as_slice() {
        [only] => Some(only),
        _ => None,
    })?;
    Some((found.0.clone(), found.1))
}

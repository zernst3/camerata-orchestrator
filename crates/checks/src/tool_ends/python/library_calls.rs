//! Tools made by calling a class of a library: `FunctionTool(name=.., on_invoke_tool=run)`.
//!
//! Read on 2026-12-30 in the packages `openai-agents` 0.30.0, `langchain-core` 1.9.8 and
//! `llama-index-core`.

use super::dicts::function;
use super::makers::{by_name, Takes};
use crate::client_server::syntax::At;
use crate::extract::python_program::{PythonProgram, Value};

/// A tool that a call makes.
pub(super) struct Called {
    /// Without it the function gives the name.
    pub(super) name: Option<At>,
    /// Without it the parameters of the function are the fields.
    pub(super) schema: Option<At>,
    pub(super) code: At,
    pub(super) takes: Takes,
}

struct Maker {
    /// The package, and what is called in it or in a part of it.
    package: &'static str,
    called: &'static str,
    in_order: &'static [&'static str],
    schema: &'static str,
    /// The keys the function stands under.
    code: &'static [&'static str],
    takes: Takes,
}

const MAKERS: &[Maker] = &[
    Maker {
        package: "agents",
        called: "FunctionTool",
        in_order: &[
            "name",
            "description",
            "params_json_schema",
            "on_invoke_tool",
        ],
        schema: "params_json_schema",
        code: &["on_invoke_tool"],
        // `async def run(ctx, args_json)`.
        takes: Takes::AsText(1),
    },
    Maker {
        package: "langchain",
        called: "StructuredTool.from_function",
        in_order: &["func", "coroutine", "name"],
        schema: "args_schema",
        code: &["func", "coroutine"],
        takes: Takes::Each,
    },
    Maker {
        package: "langchain",
        called: "StructuredTool",
        in_order: &[],
        schema: "args_schema",
        code: &["func", "coroutine"],
        takes: Takes::Each,
    },
    Maker {
        package: "llama_index",
        called: "FunctionTool.from_defaults",
        in_order: &["fn", "name"],
        schema: "fn_schema",
        code: &["fn", "async_fn"],
        takes: Takes::Each,
    },
];

/// The tool that the call at `call` makes.
pub(super) fn called(program: &PythonProgram<'_>, call: At) -> Option<Called> {
    let Value::Outside(full) = program.value(program.child(call, "function")?) else {
        return None;
    };
    let maker = MAKERS.iter().find(|maker| is_of(&full, maker))?;
    let given = by_name(program, call, maker.in_order);
    let shown = |key: &&str| {
        let at = given.get(key)?;
        (program.source(at) != "None").then_some(at)
    };
    let code = maker.code.iter().find_map(shown)?;
    let name = shown(&"name");
    // A function that is not shown names no tool.
    (name.is_some() || function(program, code).is_some()).then_some(Called {
        name,
        schema: shown(&maker.schema),
        code,
        takes: maker.takes.clone(),
    })
}

fn is_of(full: &str, maker: &Maker) -> bool {
    let first = full.split('.').next().unwrap_or_default();
    let is_package = match maker.package {
        // `langchain`, `langchain_core` and `langchain_community`.
        "langchain" => first == "langchain" || first.starts_with("langchain_"),
        package => first == package,
    };
    is_package
        && full
            .strip_suffix(maker.called)
            .is_some_and(|before| before.ends_with('.'))
}

//! The reader for JavaScript and TypeScript: the OpenAI and Anthropic SDKs, and code that writes
//! their tools by hand.
//!
//! The forms were read on 2026-12-24 in the packages the publishers ship: `openai` 7.82.1
//! (`resources/shared.d.ts` `FunctionDefinition`, `resources/responses/responses.d.ts`
//! `FunctionTool`, `NamespaceTool` and `ResponseFunctionToolCall`,
//! `resources/chat/completions/completions.d.ts` `ChatCompletionMessageFunctionToolCall`,
//! `helpers/zod.d.ts`) and `@anthropic-ai/sdk` 1.25.0 (`resources/messages/messages.d.ts` `Tool`
//! and `ToolUseBlock`, `helpers/beta/zod.d.ts`, `helpers/beta/json-schema.d.ts`). The conversion
//! of a zod schema: <https://zod.dev/json-schema> (`z.toJSONSchema`), and the package
//! `zod-to-json-schema`.
//!
//! - [`described`]: the tools a list gives a model.
//! - [`schema`]: the fields of a JSON schema or a zod object.
//! - [`parts`]: what becomes of a description after it was written.
//! - [`roles`]: which expressions are the name and the arguments of a tool call.
//! - [`flow`]: which names a piece of code can run for.
//! - [`held`]: functions that are called through a parameter, a field or an object.
//! - [`uses`]: what is done with the name and the arguments that the reader does not understand.
//! - [`dispatch`]: the code that picks what to run by the name.
//! - [`reads`]: the fields the code for one tool reads.
//! - [`needs`]: whether the code can do without a field, from what is done with the value.
//! - [`makers`]: tools a library makes and runs, with both ends side by side.
//! - [`own`]: tools in a style of the code's own: a class for each, or an object with its code.
//! - [`shapes`]: schemas made with other packages than zod.
//! - [`sets`]: the names a model gets such tools under.
//! - [`about`] and [`fits`]: what is said about the value of a field, and what the code does with
//!   it.
//! - [`asked`]: names the code asks for that no tool has, and who answers a tool without code.
//! - [`protocol`]: a server of the Model Context Protocol that answers its messages itself.
//! - [`missing`]: the fields that are read only where another one is missing.
//! - [`libraries`]: which files belong together, and which tools are not read.

mod about;
mod another_key;
mod answers;
mod aside;
mod asked;
mod beside;
mod by_names;
mod changed;
mod choices;
mod class_tool;
mod collected;
mod comes_by;
mod described;
mod dispatch;
mod fits;
mod flow;
mod gives_up;
mod halves;
mod held;
mod helpers;
mod injected;
mod inside;
mod insists;
mod keys;
mod left_out;
mod libraries;
mod listed;
mod lists_given;
mod makers;
mod mended;
mod missing;
mod named;
mod needs;
mod nested;
mod objects;
mod own;
mod own_list;
mod own_schema;
mod parts;
mod passed_on;
mod protocol;
mod reads;
mod refusals;
mod refused;
mod roles;
mod schema;
mod schema_helper;
mod second;
mod set_on_call;
mod sets;
mod shapes;
mod spec_tool;
mod too_late;
mod types;
mod uses;
mod whose;
mod wrapped;

use std::collections::{BTreeMap, HashSet};

use self::roles::Roles;
use self::sets::Sets;
use super::form::{DescribedFields, NotRead, ToolEnds};
use crate::client_server::syntax::{is_ecma, At, Program};
use crate::client_server::Place;
use crate::tool_ends::is_left_out;

/// The fields of a value of the type at `at`, each with the place of its own type. `None`: not all
/// of the type is shown.
pub(crate) fn fields_of_type(
    program: &Program<'_>,
    at: At,
) -> Option<BTreeMap<String, Option<At>>> {
    types::fields(program, at)
}

/// The fields of a zod object, or `None` when the expression is no zod object.
pub(crate) fn fields_of_schema(program: &Program<'_>, at: At) -> Option<DescribedFields> {
    schema::zod(program, at)
}

/// Whether this reader takes the file at `path`.
pub(super) fn reads(path: &str) -> bool {
    is_ecma(path)
}

pub(super) fn read(files: &[(String, String)]) -> ToolEnds {
    let (program, unread) = Program::read(files, |path| !is_left_out(path));
    let roles = Roles::new(&program);
    let sets = Sets::new(&program);
    let (mut ends, [own, maybe], pages, given) = described::read(&program, &sets, &roles);
    // What takes nothing away from the code is no gap.
    let gaps = unread.into_iter().filter(|(path, _)| {
        let module = program.file_at(path).and_then(|file| program.module(file));
        module.is_none_or(|m| m.tree.is_broken(m.tree.root()))
    });
    let unread: Vec<_> = gaps.collect();
    let damaged: HashSet<_> = unread
        .iter()
        .filter_map(|(p, _)| program.file_at(p))
        .collect();
    dispatch::read(
        &program,
        &roles,
        ([own, maybe], &given),
        &damaged,
        &mut ends,
    );
    libraries::read(&program, &sets, roles.handlers(), &mut ends);
    asked::read(&program, &sets, &pages, &mut ends);
    ends.unread
        .extend(unread.into_iter().map(|(file, reason)| NotRead {
            place: Place::top(&file),
            reason: reason.to_string(),
            hides_code: true,
        }));
    ends
}

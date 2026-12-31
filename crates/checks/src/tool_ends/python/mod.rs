//! The reader for Python: the OpenAI and Anthropic SDKs, and code that writes their tools by hand.
//!
//! The forms were read on 2026-12-24 in the packages the publishers ship: `openai` 3.76.1
//! (`types/shared_params/function_definition.py`, `types/responses/function_tool_param.py`,
//! `types/chat/chat_completion_message_function_tool_call.py`,
//! `types/responses/response_function_tool_call.py`, `lib/_tools.py` for
//! `pydantic_function_tool`, whose name is the class's when none is given) and `anthropic` 2.25.0
//! (`types/tool_param.py`, `types/tool_use_block.py`, `lib/tools/_beta_functions.py` for
//! `beta_tool`, whose name is the function's when none is given and whose schema is made from
//! its parameters).
//!
//! - [`described`]: the tools a list gives a model.
//! - [`parts`]: what becomes of a description after it was written.
//! - [`schema`]: the fields of a JSON schema or a model of pydantic.
//! - [`roles`]: which expressions are the name and the arguments of a tool call.
//! - [`flow`]: which names a piece of code can run for.
//! - [`held`]: functions that are called through a parameter, an attribute or an object.
//! - [`uses`]: what is done with the name and the arguments that the reader does not understand.
//! - [`dispatch`]: the code that picks what to run by the name.
//! - [`reads`]: the fields the code for one tool reads.
//! - [`needs`]: whether the code can do without a field, from how it is read.
//! - [`registered`]: the tools that a function of the repository takes in one by one.
//! - [`missing`]: the fields that are read only where another one is missing.
//! - [`libraries`]: which files belong together, and which tools are not read.

mod about;
mod acts;
mod answers;
mod aside;
mod asked;
mod beside;
mod by_names;
mod choices;
mod collected;
mod comes_by;
mod described;
mod dicts;
mod dispatch;
mod documented;
mod fits;
mod flow;
mod given_anew;
mod gives_up;
mod held;
mod inside;
mod insists;
mod left_out;
mod libraries;
mod library_calls;
mod listed;
mod makers;
mod mended;
mod missing;
mod named;
mod needs;
mod own;
mod own_list;
mod parts;
mod passed;
mod passed_on;
mod protocol;
mod reads;
mod refusals;
mod refused;
mod registered;
mod roles;
mod schema;
mod set_on_call;
mod uses;
mod whose;
mod wrappers;

use std::collections::HashSet;

use self::protocol::Handlers;
use self::roles::Roles;
use super::form::{NotRead, ToolEnds};
use crate::client_server::Place;
use crate::extract::python_program::PythonProgram;
use crate::tool_ends::is_left_out;

/// Whether this reader takes the file at `path`.
pub(super) fn reads(path: &str) -> bool {
    path.ends_with(".py")
}

pub(super) fn read(files: &[(String, String)]) -> ToolEnds {
    let (program, unread) = PythonProgram::read(files, |path| !is_left_out(path));
    let handlers = Handlers::new(&program);
    let roles = Roles::new(&program, &handlers);
    let (mut ends, own, given, tables) = described::read(&program, &roles, &handlers);
    let damaged: HashSet<_> = program
        .files()
        .map(|(file, _)| file)
        .filter(|file| unread.contains_key(program.path(*file)))
        .collect();
    dispatch::read(
        &program,
        &roles,
        (&own, &given, &tables),
        &damaged,
        &mut ends,
    );
    libraries::read(&program, &tables, &handlers, &mut ends);
    ends.unread
        .extend(unread.into_iter().map(|(file, reason)| NotRead {
            place: Place::top(&file),
            reason: reason.to_string(),
            hides_code: true,
        }));
    ends
}

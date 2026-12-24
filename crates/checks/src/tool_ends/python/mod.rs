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
//! - [`schema`]: the fields of a JSON schema or a model of pydantic.
//! - [`roles`]: which expressions are the name and the arguments of a tool call.
//! - [`dispatch`]: the code that picks what to run by that name.
//! - [`reads`]: the fields the picked code reads.

mod described;
mod dicts;
mod dispatch;
mod reads;
mod roles;
mod schema;

use self::roles::Roles;
use super::form::{NotRead, ToolEnds};
use crate::client_server::Place;
use crate::extract::python_program::PythonProgram;
use crate::model_calls::skipped;

/// Whether this reader takes the file at `path`.
pub(super) fn reads(path: &str) -> bool {
    path.ends_with(".py")
}

pub(super) fn read(files: &[(String, String)]) -> ToolEnds {
    let (program, unread) = PythonProgram::read(files, |path| !skipped(path));
    let roles = Roles::new(&program);
    // The calls first: they show which way the arguments go into each function.
    let dispatches = dispatch::read(&program, &roles);
    let mut ends = described::read(&program, &roles);
    ends.dispatches = dispatches;
    ends.unread
        .extend(unread.into_iter().map(|(file, reason)| NotRead {
            place: Place::top(&file),
            reason: reason.to_string(),
            hides_code: true,
        }));
    ends
}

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
//! - [`uses`]: what is done with the name and the arguments that the reader does not understand.
//! - [`dispatch`]: the code that picks what to run by the name.
//! - [`reads`]: the fields the code for one tool reads.
//! - [`needs`]: whether the code can do without a field, from what is done with the value.
//! - [`missing`]: the fields that are read only where another one is missing.
//! - [`libraries`]: which files belong together, and which tools are not read.

mod described;
mod dispatch;
mod flow;
mod libraries;
mod missing;
mod named;
mod needs;
mod objects;
mod parts;
mod reads;
mod roles;
mod schema;
mod types;
mod uses;

use std::collections::HashSet;

use self::roles::Roles;
use super::form::{NotRead, ToolEnds};
use crate::client_server::syntax::{is_ecma, Program};
use crate::client_server::Place;
use crate::model_calls::skipped;

/// Whether this reader takes the file at `path`.
pub(super) fn reads(path: &str) -> bool {
    is_ecma(path)
}

pub(super) fn read(files: &[(String, String)]) -> ToolEnds {
    let (program, unread) = Program::read(files, |path| !skipped(path));
    let roles = Roles::new(&program);
    let (mut ends, own) = described::read(&program);
    let damaged: HashSet<_> = unread.keys().filter_map(|p| program.file_at(p)).collect();
    dispatch::read(&program, &roles, &own, &damaged, &mut ends);
    libraries::read(&program, &mut ends);
    ends.unread
        .extend(unread.into_iter().map(|(file, reason)| NotRead {
            place: Place::top(&file),
            reason: reason.to_string(),
            hides_code: true,
        }));
    ends
}

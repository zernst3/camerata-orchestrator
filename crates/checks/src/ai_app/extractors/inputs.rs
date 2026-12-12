//! The inputs extractor (#461): the data each model call sends, by kind of source and by name,
//! never by value.
//!
//! The question buyers ask hardest is "what data goes to the model provider". For each call
//! site the map lists the inputs that reach its prompt positions and its data positions (a
//! file, a document, an image, audio), traced within the call's own function and one level of
//! direct helper calls in the same file ([`super::prompts::trace`]). Each input has:
//!
//! - **source**: `request field`, `user message` (a request field named like the user's own
//!   message: `message`, `prompt`, `question`), `database read`, `file read`, `fetched web
//!   content`, `uploaded file`, `environment`, `constant` or `unknown`. Fetched web content and
//!   uploaded files are kept apart from file reads (PO addition on #461): untrusted content is
//!   the first leg of a trust-boundary path (#728).
//! - **name**: the variable or field name as written where it reaches the call
//!   (`customer.email`, `req.body.title`, `question`). Fixed text with no name is one `constant`
//!   input named `<literal>`, listed only when nothing else reaches the call.
//! - **at**: the line where it joins the call.
//! - **hint**: "name suggests personal data" when a word of the name is on the reviewed list
//!   ([`PERSONAL_DATA_NAMES`]). A hint read from a name, never a claim about the data.
//!
//! # Not traced
//!
//! A value from outside the function (a parameter, an import, a call the trace does not follow,
//! a second level of helper) is listed as `unknown` under its name, and the list says once,
//! "inputs not traced beyond this function". The arguments of a call that is not followed are
//! never listed as reaching the model: the extractor lists nothing it did not see.

mod hints;

#[cfg(test)]
mod tests;

use crate::ai_app::extractors::prompts::trace::{Origin, Val};
use crate::ai_app::extractors::prompts::{because, read_calls, Readings};
use crate::ai_app::inventory::{
    AiInventory, DataHint, DataInput, InputSource, LineRef, Reason, RepoPath, Traced,
};
use crate::ai_app::registry::AiExtractor;
use crate::arch_checker::RepoView;

pub use hints::{name_suggests_personal_data, PERSONAL_DATA_NAMES};

/// The one wording for a list that is only partly traced (#461).
pub const NOT_TRACED: &str = "inputs not traced beyond this function";

/// The name fixed text with no name of its own is listed under.
pub const LITERAL: &str = "<literal>";

/// The longest name copied into the map.
const MAX_NAME_CHARS: usize = 96;

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    Some(Box::new(InputsExtractor))
}

/// The extractor in the registry's shape: it only enriches call sites another extractor found.
#[derive(Debug, Clone, Copy, Default)]
pub struct InputsExtractor;

impl AiExtractor for InputsExtractor {
    fn enrich(&self, repo: &RepoView<'_>, map: &mut AiInventory) {
        let readings = read_calls(repo, map);
        fill(map, &readings);
    }
}

/// Fill every call site's inputs from `readings`.
pub fn fill(map: &mut AiInventory, readings: &Readings) {
    for (index, site) in map.call_sites_mut().iter_mut().enumerate() {
        site.inputs = match readings.sites.get(index).and_then(Option::as_ref) {
            Some(reading) if reading.id == *site.id() => inputs_of(&reading.inputs),
            _ => Traced::partial(
                Vec::new(),
                because("the call was not read by the input reader, so its inputs are not traced"),
            ),
        };
    }
    map.normalize();
}

/// The inputs of one call.
fn inputs_of(reading: &crate::ai_app::extractors::prompts::InputReading) -> Traced<DataInput> {
    let Ok(file) = RepoPath::new(&reading.file) else {
        return Traced::partial(Vec::new(), because("the call's file path cannot be used"));
    };
    let at = |line: u32| LineRef {
        file: file.clone(),
        line,
    };
    let mut items = Vec::new();
    let mut literal_line: Option<u32> = None;
    let mut outside = false;
    for (line, vals) in &reading.pieces {
        for v in vals {
            outside |= v.is_outside();
            match input(v) {
                Some((source, name)) => items.push(DataInput {
                    hint: hint(source, &name, v),
                    source,
                    name,
                    at: at(*line),
                }),
                None => {
                    literal_line.get_or_insert(*line);
                }
            }
        }
    }
    if items.is_empty() {
        if let Some(line) = literal_line {
            items.push(DataInput {
                source: InputSource::Constant,
                name: LITERAL.to_string(),
                at: at(line),
                hint: None,
            });
        }
    }
    if outside {
        return Traced::partial(items, not_traced());
    }
    match &reading.gap {
        Some(reason) => Traced::partial(items, reason.clone()),
        None => Traced::complete(items),
    }
}

/// The source and name of one value, or `None` for fixed text with no name of its own.
fn input(v: &Val) -> Option<(InputSource, String)> {
    let source = match &v.origin {
        Origin::Fixed { constant, .. } => {
            if !constant && v.written.is_none() {
                return None;
            }
            InputSource::Constant
        }
        Origin::Request { .. } => {
            let field = v.path.last().cloned().or_else(|| v.written.clone());
            if field
                .as_deref()
                .is_some_and(crate::ai_app::extractors::prompts::trace::is_user_message)
            {
                InputSource::UserMessage
            } else {
                InputSource::RequestField
            }
        }
        Origin::Upload => InputSource::UploadedFile,
        Origin::Database => InputSource::DatabaseRead,
        Origin::File { .. } => InputSource::FileRead,
        Origin::Web => InputSource::FetchedWebContent,
        Origin::Environment => InputSource::Environment,
        Origin::Imported | Origin::Outside(_) => InputSource::Unknown,
    };
    let name = v
        .written
        .clone()
        .or_else(|| v.callee.as_ref().map(|c| format!("{c}()")))
        .unwrap_or_else(|| "<value>".to_string());
    Some((source, safe_name(&name)))
}

/// The hint for a non-constant input whose name, or a field read off its source, is on the
/// reviewed list.
fn hint(source: InputSource, name: &str, v: &Val) -> Option<DataHint> {
    if source == InputSource::Constant {
        return None;
    }
    let named = name_suggests_personal_data(name)
        || v.path
            .iter()
            .any(|field| name_suggests_personal_data(field));
    named.then_some(DataHint::NameSuggestsPersonalData)
}

/// A name as copied into the map: bounded, and with any part shaped like a key or token
/// replaced.
fn safe_name(name: &str) -> String {
    let parts: Vec<String> = name
        .split('.')
        .map(|part| {
            if crate::model_calls::looks_like_secret(part) {
                "[not copied]".to_string()
            } else {
                part.to_string()
            }
        })
        .collect();
    let joined = parts.join(".");
    if joined.chars().count() > MAX_NAME_CHARS {
        let cut: String = joined.chars().take(MAX_NAME_CHARS).collect();
        format!("{cut}...")
    } else {
        joined
    }
}

fn not_traced() -> Reason {
    because(NOT_TRACED)
}

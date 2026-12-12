//! The prompt extractor (#459): where each model call's prompts live, never their text.
//!
//! A buyer asks where the prompts live and who can change them. For each call site the map
//! lists every prompt the call passes, by position: the instruction position (a `system`,
//! `instructions` or `systemInstruction` argument, or a message with the `system` or
//! `developer` role) and the message position (the message list, `prompt`, `input`,
//! `contents`). Each prompt has:
//!
//! - **span**: where it is written. Fixed text points at the literal (at the call, in a local
//!   variable or in a constant of the same file); anything else points at the argument where it
//!   joins the call.
//! - **kind**: `inline literal` (fixed text written in the code, also when it interpolates
//!   values), `template file` with the path (a `.txt`, `.md`, `.jinja` or `.prompt` file read
//!   in the call's own function or by the file's module code), `constant in another file` (an
//!   imported name), `loaded at runtime` (the environment, a fetch, a database row) or `built
//!   from variables`. A prompt the code does not settle (a file whose path the code builds at
//!   runtime, a file of another type, a variable given text of two kinds) is listed with its
//!   kind not determined and the reason, never left out.
//! - **size**: a size class by character count of the fixed text ([`SIZE_CLASSES`], one
//!   table), or of the template file. Not determined for text known only at runtime.
//! - **includes_input**: whether a request field, a user message, an uploaded file or a
//!   database read is placed into the text. Not determined when part of the text comes from
//!   outside the function.
//! - **note**: "not traced" when the text, or a part of it, is assembled in another function (a
//!   parameter, a helper, an imported function): the prompt extractor does not trace across
//!   functions (#459 scope).
//!
//! # Fail closed
//!
//! A call whose options the reader cannot see whole (a spread, options from a parameter), or
//! that passes no prompt at all (a model object made here and given its prompt later), has its
//! list not determined with the reason, so the prompts seen are never reported as all of them.
//!
//! # Never the text
//!
//! The map never holds prompt text: a prompt can be the client's core product and can hold
//! pasted secrets. A template path is copied only when it is short and not shaped like a key
//! or token. Each value is reduced to its kind, size class and place.
//!
//! # How it runs
//!
//! [`read_calls`] parses each file with a call site once and reads every call; [`fill`] writes
//! the prompts and the inputs extractor ([`super::inputs`], #461) writes the inputs from the
//! same reading. [`crate::model_calls::model_call_inventory`] runs both after the call context
//! extractor, so the wire-up (#835) gets them with the call sites. The registry slot runs the
//! same functions as an enriching extractor.

mod form;
mod keys;
mod kind;
mod lower;
mod lower_ecma;
mod lower_python;
mod paths;
mod reading;
mod sources;
pub(crate) mod trace;

#[cfg(test)]
pub(crate) mod tests;

use crate::ai_app::inventory::{AiInventory, Traced};
use crate::ai_app::registry::AiExtractor;
use crate::arch_checker::RepoView;

pub use keys::{size_class, SIZE_CLASSES};
pub(crate) use reading::{because, InputReading, SiteReading};

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiExtractor>> {
    Some(Box::new(PromptExtractor))
}

/// The extractor in the registry's shape: it only enriches call sites another extractor found.
#[derive(Debug, Clone, Copy, Default)]
pub struct PromptExtractor;

impl AiExtractor for PromptExtractor {
    fn enrich(&self, repo: &RepoView<'_>, map: &mut AiInventory) {
        let readings = read_calls(repo, map);
        fill(map, &readings);
    }
}

/// What the reader found for every call site of a map, in the map's order.
#[derive(Debug, Clone, Default)]
pub struct Readings {
    pub(crate) sites: Vec<Option<SiteReading>>,
}

/// Read every call site of `map` from the files of `repo`.
pub fn read_calls(repo: &RepoView<'_>, map: &AiInventory) -> Readings {
    let readings = reading::read(repo, map);
    Readings {
        sites: reading::in_map_order(map, readings),
    }
}

/// Fill every call site's prompts from `readings`. A site with no reading (a map that changed
/// since it was read) is not determined, never left as it was.
pub fn fill(map: &mut AiInventory, readings: &Readings) {
    for (index, site) in map.call_sites_mut().iter_mut().enumerate() {
        site.prompts = match readings.sites.get(index).and_then(Option::as_ref) {
            Some(reading) if reading.id == *site.id() => reading.prompts.clone(),
            _ => Traced::partial(
                Vec::new(),
                because(
                    "the call was not read by the prompt reader, so its prompts are not traced",
                ),
            ),
        };
    }
    map.normalize();
}

//! The files a coverage note names.
//!
//! A report keeps some files only in the sentence of a note: the manifests no lockfile covers, the
//! files that could not be copied for the tools, the requirements files with an include that was
//! not followed, and the files on which a check did not finish. A client's file may have a name
//! that reads like a word of ours, so whoever looks for our words has to know these names too
//! ([`crate::client_text::ClientPaths`]). Each sentence is built from the same words it is read
//! back with.

use crate::dep_audit::{MANIFESTS_LIST_END, MANIFESTS_LIST_LEAD, OUTSIDE_LIST_LEAD};
use crate::scan_mirror::NOT_COPIED_LIST_LEAD;
use crate::scan_tools::{UNFINISHED_FILE_LISTS, UNFINISHED_FILE_LIST_ENDS};

/// Every file the sentences in `text` name, in their order for each kind of sentence. `text` may
/// hold several notes. A path with a comma in it comes back in pieces, and the files a note only
/// counts ("and 3 more") are not in it.
pub(crate) fn files_named_in(text: &str) -> Vec<&str> {
    let of_unfinished = UNFINISHED_FILE_LISTS
        .into_iter()
        .flat_map(|lead| after_each(text, lead))
        .filter_map(|rest| {
            let ends = UNFINISHED_FILE_LIST_ENDS.iter();
            let end = ends.filter_map(|end| rest.find(end)).min()?;
            rest[..end].strip_suffix('.')
        });
    let of_manifests = after_each(text, MANIFESTS_LIST_LEAD)
        .filter_map(|rest| Some(rest.split_once(MANIFESTS_LIST_END)?.0));
    let of_the_others = [NOT_COPIED_LIST_LEAD, OUTSIDE_LIST_LEAD]
        .into_iter()
        .flat_map(|lead| after_each(text, lead))
        .map(up_to_its_full_stop);
    of_unfinished
        .chain(of_manifests)
        .chain(of_the_others)
        .flat_map(|list| without_the_count(list).split(", "))
        .collect()
}

/// What follows each `lead` in `text`.
fn after_each<'t>(text: &'t str, lead: &'static str) -> impl Iterator<Item = &'t str> {
    text.match_indices(lead)
        .map(|(at, lead)| &text[at + lead.len()..])
}

/// `rest` up to the full stop of its first sentence: the last one, or one after which a sentence
/// starts. A full stop inside a path (`week 3. a/x.ts`) has a small letter after it.
fn up_to_its_full_stop(rest: &str) -> &str {
    let ends = rest.match_indices(". ").map(|(at, _)| at).find(|at| {
        let next = rest[at + 2..].trim_start().chars().next();
        next.is_none_or(|c| c.is_uppercase() || c.is_ascii_digit())
    });
    match ends {
        Some(at) => &rest[..at],
        None => rest.trim_end().trim_end_matches('.'),
    }
}

/// `list` without the "and 3 more" at its end.
fn without_the_count(list: &str) -> &str {
    list.strip_suffix(" more")
        .and_then(|l| l.rsplit_once(" and "))
        .filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        .map_or(list, |(named, _)| named)
}

#[cfg(test)]
#[path = "files_in_notes_tests.rs"]
mod tests;

//! List 1 of the framework wording contract (#487) on the text a model writes for a client
//! (#1111): the models are told not to use the words, and a hit is caught while the run is still
//! in the operator's hands instead of by the release gate at export.
//!
//! * [`client_wording_rule`] is the instruction every stage that writes client prose carries.
//! * The detail and fix stages ask once more when a reply uses a word.
//! * [`RowWording`] reads a finding's model-written text the way the release gate will, and its
//!   [`claim_word`](crate::review_flags::CLAIM_WORD) flags are written at seal and read again
//!   after a reviewer's edit, so the row says what to reword until it is reworded.

use std::collections::BTreeSet;

use crate::ai_audit::agent_finder::reply::{
    FINDER_BUSINESS_CAPTURE, FINDER_FIX_CAPTURE, FINDER_UNSURE_WHY_CAPTURE, FINDER_WHY_CAPTURE,
};
use crate::onboard::Finding;
use crate::release_gate::framework_claims::ClaimContext;

/// The instruction every stage that writes client prose carries. The one place a prompt may
/// hold a list 1 word, so it can forbid it.
macro_rules! client_wording_rule {
    () => {
        "WORDING A CLIENT READS. Never write compliant, compliance, noncompliant, certified, \
         certification, certify, conformity, conforms, conformant, accredited or any other \
         form of them. Say what the code does or does not do instead. Code you quote keeps its \
         own spelling: put it in backticks."
    };
}
pub(crate) use client_wording_rule;

/// [`client_wording_rule`] as a paragraph of its own, for a system prompt.
pub(crate) const WORDING_PARAGRAPH: &str = concat!("\n\n", client_wording_rule!());

/// The captures that hold text a model wrote and a client reads.
const PROSE_CAPTURES: &[&str] = &[
    FINDER_BUSINESS_CAPTURE,
    FINDER_WHY_CAPTURE,
    FINDER_UNSURE_WHY_CAPTURE,
    FINDER_FIX_CAPTURE,
];

/// The client's own names a set of rows holds (repositories, files and their folders), which a
/// finding's text may repeat without making a claim.
pub(crate) struct RowWording(ClaimContext);

impl RowWording {
    /// The reading for `rows`.
    pub(crate) fn of<'a>(rows: impl IntoIterator<Item = &'a Finding>) -> Self {
        let mut names = BTreeSet::new();
        for f in rows {
            names.insert(f.repo.clone());
            names.insert(f.path.clone());
            names.extend(
                f.path
                    .match_indices('/')
                    .map(|(at, _)| f.path[..at].to_string()),
            );
        }
        let names: Vec<String> = names.into_iter().filter(|n| !n.is_empty()).collect();
        Self(ClaimContext::new(&names))
    }

    /// The list 1 words `text` holds that nothing excuses, lower case, without repeats.
    pub(crate) fn words_in(&self, text: &str) -> BTreeSet<String> {
        self.0.list_one_words(text)
    }

    /// The `claim_word:<word>` flags of `f`'s model-written text, sorted.
    pub(crate) fn flags_of(&self, f: &Finding) -> Vec<String> {
        let texts = [Some(f.detail.as_str()), f.fix_specific.as_deref()]
            .into_iter()
            .flatten()
            .chain(
                PROSE_CAPTURES
                    .iter()
                    .filter_map(|key| f.captures.get(*key).map(String::as_str)),
            );
        texts
            .flat_map(|text| self.words_in(text))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|word| format!("{}:{word}", crate::review_flags::CLAIM_WORD))
            .collect()
    }
}

/// The review flags of `f` as its text stands now: the recorded ones, with the claim word flags
/// read again, so a reviewer's edit clears them (or raises one).
pub(crate) fn current_flags(f: &Finding) -> Vec<String> {
    let mut flags = crate::review_flags::flags_of(f);
    flags.retain(|flag| crate::review_flags::kind_of(flag) != crate::review_flags::CLAIM_WORD);
    flags.extend(RowWording::of([f]).flags_of(f));
    flags.sort();
    flags
}

#[cfg(test)]
mod tests;

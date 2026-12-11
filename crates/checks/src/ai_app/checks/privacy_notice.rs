//! #727: personal data sent to a model provider is named in the privacy notice.
//!
//! A deterministic check over the AI map and the repository's notice pages (owner clarification
//! on #369, 2026-12-02, and the PO change on #727). It fires when the map shows inputs hinted as
//! personal data reaching a model call (`DataInput::hint`, filled by #461), a privacy notice or
//! terms page is found in the repository, and that page names no model provider and uses no AI
//! term from a reviewed list ([`notice`]). It checks for a mention; it does not read the notice
//! for meaning, and it is never legal advice. Every finding says so.
//!
//! # Outcomes, per call site
//!
//! - **Finding (medium):** personal data reaches the call and the notice that holds for it says
//!   nothing of AI. One finding per notice, at its first line, citing every such call it covers
//!   with the hinted field names (names only, never a value).
//! - **Nothing:** a notice that holds for the call mentions AI or a provider (the provider the
//!   map shows for any call counts too), or the call's inputs are fully traced and none is
//!   hinted as personal data.
//! - **Coverage note:** no notice is found (it may live on a website or in a document outside
//!   the code), the notice page found holds no notice text (it loads it from elsewhere), or the
//!   call's inputs are not fully traced so whether personal data reaches it is not determined.
//!   Never a guessed finding, never silence.
//!
//! # Which notice holds for a call
//!
//! A notice is found by its path ([`notice::candidates`]). A call is held to the notices under
//! the nearest folder above it that holds any, so in a repository of several apps each call is
//! held to its own app's notice. Privacy pages come first; a terms page is read only where that
//! folder holds no privacy page, because recipients belong in the privacy notice.

mod notice;

use std::collections::BTreeMap;

use crate::ai_app::inventory::{AiInventory, CallSite, Completeness, Reason};
use crate::ai_app::registry::{AiCheckReport, AiMapCheck, CoverageNote};
use crate::arch_checker::{ArchViolation, RepoView, ViolationGrade, SEVERITY_MEDIUM};
use notice::{Candidate, NoticeKind};

/// The corpus rule this check answers.
pub const RULE_PRIVACY_NOTICE: &str = "AI-APP-PRIVACY-NOTICE-NAMES-AI-1";

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    Some(Box::new(PrivacyNoticeCheck))
}

/// The check. See the module doc.
#[derive(Debug, Clone, Copy, Default)]
pub struct PrivacyNoticeCheck;

impl AiMapCheck for PrivacyNoticeCheck {
    fn rule_ids(&self) -> &'static [&'static str] {
        &[RULE_PRIVACY_NOTICE]
    }

    fn check(&self, map: &AiInventory, repo: &RepoView<'_>) -> AiCheckReport {
        let mut report = AiCheckReport::default();
        if map.call_sites().is_empty() {
            return report;
        }
        let all = notice::candidates(repo.files);
        let providers: Vec<String> = map
            .call_sites()
            .iter()
            .filter_map(|s| s.provider.value())
            .map(|p| p.to_lowercase())
            .collect();
        // Notice path to its kind and the calls it covers, in path order.
        let mut silent: BTreeMap<&str, (NoticeKind, Vec<&CallSite>)> = BTreeMap::new();
        for site in map.call_sites() {
            let personal = personal_names(site);
            if personal.is_empty() && site.inputs.is_complete() {
                continue;
            }
            let near = notice::nearest(&all, site.location().file.as_str());
            let readable: Vec<&Candidate<'_>> =
                near.iter().copied().filter(|c| c.text.is_some()).collect();
            if readable.iter().any(|c| {
                c.text
                    .is_some_and(|t| notice::mention(t, &providers).is_some())
            }) {
                continue;
            }
            if !personal.is_empty() && !readable.is_empty() {
                for c in readable {
                    silent
                        .entry(c.path)
                        .or_insert((c.kind, Vec::new()))
                        .1
                        .push(site);
                }
                continue;
            }
            report.coverage_notes.push(CoverageNote {
                rule_id: RULE_PRIVACY_NOTICE.to_string(),
                entry: Some(site.id().clone()),
                reason: reason(note_text(site, &personal, &near, &readable)),
            });
        }
        for (path, (kind, sites)) in silent {
            report.violations.push(finding(path, kind, &sites));
        }
        report
    }
}

/// The names of the inputs the map hints as personal data, sorted and once each.
fn personal_names(site: &CallSite) -> Vec<&str> {
    let mut names: Vec<&str> = site
        .inputs
        .items
        .iter()
        .filter(|i| i.hint.is_some())
        .map(|i| i.name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn finding(path: &str, kind: NoticeKind, sites: &[&CallSite]) -> ArchViolation {
    let page = match kind {
        NoticeKind::Privacy => format!("The privacy notice {path}"),
        NoticeKind::Terms => {
            format!("The terms page {path} (no privacy notice was found near the calls below)")
        }
    };
    let calls: Vec<String> = sites
        .iter()
        .map(|site| {
            let mut item = format!(
                "{} sent to the model call at {}:{}",
                join_and(&personal_names(site)),
                site.location().file,
                site.location().line
            );
            if let Some(provider) = site.provider.value() {
                item.push_str(&format!(" (provider: {provider})"));
            }
            item
        })
        .collect();
    let message = format!(
        "{page} names no model provider and uses no AI terms, while inputs whose names suggest \
         personal data reach a model: {}. A model provider that receives personal data is a \
         recipient of it. Privacy laws such as the GDPR (articles 13 and 14) and the CCPA \
         expect a notice to say who receives personal data. This check looks for a mention \
         only: it does not read the notice for meaning and it is not legal advice. Have counsel \
         review the notice.",
        calls.join("; ")
    );
    ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_PRIVACY_NOTICE.to_string(),
        file: path.to_string(),
        line: 1,
        object: None,
        message,
        severity: SEVERITY_MEDIUM,
    }
}

/// The plain reason a call's question is not determined.
fn note_text(
    site: &CallSite,
    personal: &[&str],
    near: &[&Candidate<'_>],
    readable: &[&Candidate<'_>],
) -> String {
    let call_at = format!("{}:{}", site.location().file, site.location().line);
    let pages = join_and(&near.iter().map(|c| c.path).collect::<Vec<_>>());
    let notice_part = if near.is_empty() {
        "no privacy notice or terms page was found in this repository (it may live outside the \
         inspected code, on a website or in a document)"
            .to_string()
    } else if readable.is_empty() {
        format!(
            "the notice page {pages} holds no notice text (it may load the notice from \
             elsewhere), so it cannot be read for a mention"
        )
    } else {
        format!("the notice {pages} names no model provider and uses no AI terms")
    };
    if !personal.is_empty() {
        return format!(
            "Inputs whose names suggest personal data ({}) reach the model call at {call_at}, \
             but {notice_part}, so whether the privacy notice names model providers is not \
             determined.",
            join_and(personal)
        );
    }
    let untraced = match &site.inputs.completeness {
        Completeness::NotDetermined { reason } => reason.as_str(),
        Completeness::Complete => "",
    };
    format!(
        "The data sent to the model call at {call_at} is not fully traced ({untraced}), so \
         whether personal data reaches it is not determined; {notice_part}."
    )
}

fn reason(text: String) -> Reason {
    // The text is built from non-empty parts, so it is never blank.
    Reason::new(text).unwrap_or_else(|_| Reason::not_extracted())
}

/// "a", "a and b", "a, b and c": no serial comma.
fn join_and(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests;

//! #726: an endpoint or edge function that calls a model checks who the caller is.
//!
//! A deterministic check over the AI map (owner clarification on #369, 2026-12-02). It reads
//! one fact per endpoint the map lists for a call site, `Entrypoint::caller_check`: whether the
//! endpoint checks who the caller is (a verified session or token, not only a client-supplied
//! id) before the call. The extractor of #786 fills it; this check never reads the code itself.
//!
//! # Outcomes, per call site
//!
//! - **Finding (high):** an endpoint the map shows reaching the call with no caller check. One
//!   finding per endpoint and call, at the endpoint's line (where the fix goes), keyed on the
//!   call site's id and citing the call's line. A shared helper reached by a checked route and
//!   an unchecked one is reported at the unchecked one only.
//! - **Coverage note:** an endpoint whose caller check the map does not settle, or a call whose
//!   endpoints the map has not fully traced. The note carries the map's reason. Never a guessed
//!   finding, and never silence: until #786 fills the endpoints, every call is such a note.
//! - **Nothing:** a call in browser code (an endpoint does not reach it; #371 owns it), a call
//!   the map shows no endpoint reaches (a batch job), or endpoints that all check the caller.
//!
//! # With the bounded-use rule (#382)
//!
//! The two rules split one question (#726's severity line): an endpoint with no caller check is
//! this rule's, at high; an endpoint that checks the caller but has no per-caller limit is
//! #382's, at medium, and this rule stays quiet on it. A per-caller limit means nothing where
//! the caller is unknown, so #382 reports an endpoint's missing per-caller limit only where
//! [`leaves_caller_unchecked`] is false. That keeps one report per endpoint and call.
//!
//! # With the Supabase JWT rule
//!
//! `SUPABASE-AUTH-EDGE-JWT-1` reports `verify_jwt = false` in `supabase/config.toml`. When the
//! config turns the check off for the edge function this rule reports, the finding names that
//! rule: the setting is one report, the model account it opens is this one, and the text says
//! they are one cause (the #371 precedent).

use crate::ai_app::inventory::{
    AiInventory, CallSite, Completeness, Entrypoint, EntrypointKind, Fact, Reason, Runtime,
};
use crate::ai_app::registry::{AiCheckReport, AiMapCheck, CoverageNote};
use crate::arch_checker::{ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH};

/// The corpus rule this check answers.
pub const RULE_ENDPOINT_CALLER_CHECK: &str = "AI-APP-ENDPOINT-CALLER-CHECK-1";

/// The Supabase rule that reports a switched-off JWT check in the config.
const SUPABASE_JWT_RULE: &str = "SUPABASE-AUTH-EDGE-JWT-1";

/// This file's registration slot.
pub fn register() -> Option<Box<dyn AiMapCheck>> {
    Some(Box::new(EndpointCallerCheck))
}

/// The check. See the module doc.
#[derive(Debug, Clone, Copy, Default)]
pub struct EndpointCallerCheck;

impl AiMapCheck for EndpointCallerCheck {
    fn rule_ids(&self) -> &'static [&'static str] {
        &[RULE_ENDPOINT_CALLER_CHECK]
    }

    fn check(&self, map: &AiInventory, repo: &RepoView<'_>) -> AiCheckReport {
        let mut report = AiCheckReport::default();
        for site in map.call_sites() {
            if site.context.runtime.value() == Some(&Runtime::Browser) {
                continue;
            }
            check_site(site, repo, &mut report);
        }
        report
    }
}

/// Whether this rule reports `entry`: the map shows it checks no caller. A caller check the map
/// does not settle is a coverage note, not a report, so it reads false here. The bounded-use
/// rule (#382) reads this to leave such an endpoint's per-caller limit to this rule.
pub fn leaves_caller_unchecked(entry: &Entrypoint) -> bool {
    entry.caller_check.value() == Some(&false)
}

fn check_site(site: &CallSite, repo: &RepoView<'_>, report: &mut AiCheckReport) {
    let call_at = format!("{}:{}", site.location().file, site.location().line);
    for entry in &site.context.entrypoint.items {
        match &entry.caller_check {
            Fact::Determined { value: true } => {}
            Fact::Determined { value: false } => {
                report.violations.push(finding(site, entry, &call_at, repo));
            }
            Fact::NotDetermined { reason } => report.coverage_notes.push(note(
                site,
                format!(
                    "Whether the {} at {}:{} checks who the caller is before the model call at \
                     {call_at} is not determined: {reason}",
                    kind_words(entry.kind),
                    entry.at.file,
                    entry.at.line
                ),
            )),
        }
    }
    if let Completeness::NotDetermined { reason } = &site.context.entrypoint.completeness {
        report.coverage_notes.push(note(
            site,
            format!(
                "The endpoints that reach the model call at {call_at} are not fully traced, so \
                 whether each one checks who the caller is is not determined: {reason}"
            ),
        ));
    }
}

fn finding(
    site: &CallSite,
    entry: &Entrypoint,
    call_at: &str,
    repo: &RepoView<'_>,
) -> ArchViolation {
    let mut message = format!(
        "The {} at {}:{} reaches the model call at {call_at} and does not check who the caller \
         is before the call, so anyone who finds its address can use the app's model account \
         with the app's key.",
        kind_words(entry.kind),
        entry.at.file,
        entry.at.line
    );
    if entry.kind == EntrypointKind::EdgeFunction
        && jwt_check_switched_off(entry.at.file.as_str(), repo)
    {
        message.push_str(&format!(
            " supabase/config.toml turns off this function's JWT check (verify_jwt = false), \
             which {SUPABASE_JWT_RULE} reports as a setting; this finding is the model use that \
             setting leaves open, one cause with that one."
        ));
    }
    ArchViolation {
        grade: ViolationGrade::Defect,
        rule_id: RULE_ENDPOINT_CALLER_CHECK.to_string(),
        file: entry.at.file.to_string(),
        line: entry.at.line as usize,
        object: Some(site.id().to_string()),
        message,
        severity: SEVERITY_HIGH,
    }
}

fn note(site: &CallSite, text: String) -> CoverageNote {
    CoverageNote {
        rule_id: RULE_ENDPOINT_CALLER_CHECK.to_string(),
        entry: Some(site.id().clone()),
        // The text is built from non-empty parts, so it is never blank.
        reason: Reason::new(text).unwrap_or_else(|_| Reason::not_extracted()),
    }
}

fn kind_words(kind: EntrypointKind) -> &'static str {
    match kind {
        EntrypointKind::HttpRoute => "HTTP route",
        EntrypointKind::EdgeFunction => "edge function",
    }
}

/// Whether the Supabase config beside the function's `supabase/functions/<name>/` folder sets
/// `verify_jwt = false` in that function's `[functions.<name>]` block. A config the code does not
/// hold, or one that sets it for another function only, reads false.
fn jwt_check_switched_off(function_file: &str, repo: &RepoView<'_>) -> bool {
    const FUNCTIONS: &str = "supabase/functions/";
    let padded = format!("/{function_file}");
    let Some(at) = padded.find(&format!("/{FUNCTIONS}")) else {
        return false;
    };
    let prefix = &padded[1..at + 1];
    let Some(name) = padded[at + 1 + FUNCTIONS.len()..].split('/').next() else {
        return false;
    };
    let config_path = format!("{prefix}supabase/config.toml");
    let Some((_, config)) = repo.files.iter().find(|(p, _)| *p == config_path) else {
        return false;
    };
    let mut in_block = false;
    for raw in config.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if line.starts_with('[') {
            let header: String = line.chars().filter(|c| !matches!(c, '"' | '\'')).collect();
            in_block = header.trim_start_matches('[').trim_end_matches(']').trim()
                == format!("functions.{name}");
            continue;
        }
        if in_block {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "verify_jwt" && value.trim() == "false" {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests;

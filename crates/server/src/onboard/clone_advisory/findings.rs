//! What reaches a client: the finding for a confirmed candidate and the not-assessed row. There is
//! no convention ("clean") row: a search that found nothing, or whose candidates were all judged
//! not to be the thing, does not claim the absence of anything (orchestrator decision D1, W29
//! Wave C review).
//!
//! Every sentence about a candidate is a fact the producer computed by token comparison (where
//! the copies are, how long, whether they agree and what differs). The only clause the judge
//! writes is the concept, and it is phrased as an appearance ("appears to be"). No em-dashes, no
//! product names: this text is a client deliverable.

use std::collections::BTreeMap;

use camerata_api_types::audit::{FindingKind, NotAssessedKind, NotAssessedReason};
use camerata_checks::clone_rules::{
    Candidate, CloneRule, NameSite, NamedDisagreement, RuleFacts, Site,
};

use crate::onboard::architectural::ARCH_PREVIEW_TOOL;
use crate::onboard::Finding;

/// The default (adopted) option of each rule: the convention a clean repo follows.
pub fn default_option_id(rule: CloneRule) -> &'static str {
    match rule {
        CloneRule::SingleSourceLogic => "each-decision-is-implemented-once",
        CloneRule::NamingOneConcept => "one-concept-has-one-name",
        CloneRule::SharedPrimitive => "repeated-ui-mechanisms-are-one-shared-component",
    }
}

/// The `violates` option of each rule: the state a finding reports the code to be in.
pub fn violating_option_id(rule: CloneRule) -> &'static str {
    match rule {
        CloneRule::SingleSourceLogic => "the-same-decision-is-written-in-several-places",
        CloneRule::NamingOneConcept => "the-same-helper-exists-under-several-names",
        CloneRule::SharedPrimitive => "ui-mechanisms-are-hand-written-per-component",
    }
}

/// A token text safe to put between backticks in a sentence.
fn quoted(text: &str) -> String {
    // A token is a fragment cut from a client file, so it is redacted as one BEFORE the cut to 40
    // characters: a 64-hex key cut short is no longer recognisable (#856 story 3).
    let flat: String = camerata_secrets::redact_fragment_for_client(text)
        .chars()
        .map(|c| if c == '`' || c.is_control() { '\'' } else { c })
        .take(40)
        .collect();
    format!("`{flat}`")
}

fn place(path: &str, line: u32) -> String {
    quoted(&format!("{path}:{line}"))
}

fn site_ref(site: &Site) -> String {
    quoted(&format!("{}:{}", site.path, site.lines()))
}

/// `a`, `a and b`, `a, b and c`.
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

/// "at `a:44` the code has `0.2` while `b:18` has `0.15`", the first three, then "and N more".
/// Decision differences are named first.
fn disagreement_clause(ds: &[NamedDisagreement]) -> String {
    let mut ordered: Vec<&NamedDisagreement> = ds.iter().filter(|d| d.decision).collect();
    ordered.extend(ds.iter().filter(|d| !d.decision));
    let named: Vec<String> = ordered
        .iter()
        .take(3)
        .map(|d| {
            format!(
                "at {} the code has {} while {} has {}",
                place(&d.path_a, d.line_a),
                quoted(&d.a),
                place(&d.path_b, d.line_b),
                quoted(&d.b)
            )
        })
        .collect();
    let mut text = named.join("; ");
    if ds.len() > 3 {
        text.push_str(&format!(", and {} more", ds.len() - 3));
    }
    text
}

/// The concept without its leading article, for "the same ___".
fn bare(concept: &str) -> &str {
    let lower = concept.to_ascii_lowercase();
    for article in ["the ", "a ", "an "] {
        if lower.starts_with(article) {
            return &concept[article.len()..];
        }
    }
    concept
}

/// The first source line of a site, trimmed and capped, or empty when the file is missing. The
/// line is cut from the file redacted as a whole, so a key known only by its context (a wallet
/// word on the line above) never shows (#856 story 3).
fn first_line(site: &Site, files: &[(String, String)]) -> String {
    files
        .iter()
        .find(|(path, _)| *path == site.path)
        .and_then(|(_, content)| {
            crate::onboard::redact::redact_visible_for_client(content)
                .lines()
                .nth((site.start_line as usize).saturating_sub(1))
                .map(|line| crate::onboard::redact::snippet_from_line(line, 200))
        })
        .unwrap_or_default()
}

fn name_of(n: &NameSite) -> String {
    quoted(n.name.as_deref().unwrap_or("<anonymous>"))
}

fn logic_detail(c: &Candidate, concept: &str) -> String {
    let n = c.member_count();
    let sites: Vec<String> = c.facts.sites.iter().map(site_ref).collect();
    let appears = if concept.is_empty() {
        String::new()
    } else {
        format!(", which appears to be {concept}")
    };
    let block = format!(
        "{} are the same {}-token block apart from variable names{appears}",
        join_and(&sites),
        c.facts.token_len
    );
    if c.facts.agree {
        format!(
            "The same decision is written in {n} places and the copies currently agree. \
             {block}. Implement it once and import it, so the copies cannot drift. Verify by \
             diffing the listed lines."
        )
    } else if decision_differs(c) {
        format!(
            "The same decision is written in {n} places and the copies do not agree. {block}, \
             but {}. Implement it once: one function in one module, imported at every listed \
             site, so a change to any of these values is one edit. Verify by diffing the listed \
             lines: the only differences are variable names and the differences described here.",
            disagreement_clause(&c.facts.disagreements)
        )
    } else {
        // The copies differ, but not in any operator, number or tested property: the decision
        // itself is the same, and what differs is named after it.
        format!(
            "The same decision is written in {n} places. {block}. The operators, numbers and \
             tested properties are the same in every copy, and the copies differ only in these \
             places: {}. Implement it once and import it, so the copies cannot drift. Verify by diffing \
             the listed lines: the only differences are variable names and the differences \
             described here.",
            disagreement_clause(&c.facts.disagreements)
        )
    }
}

/// The detail of copies that the rule text calls correct for `reason`: what was found and the
/// reason, with no fix.
fn correct_logic_detail(c: &Candidate, concept: &str, reason: &str) -> String {
    let sites: Vec<String> = c.facts.sites.iter().map(site_ref).collect();
    let appears = if concept.is_empty() {
        String::new()
    } else {
        format!(", which appears to be {concept}")
    };
    let state = if c.facts.agree {
        "The copies currently agree.".to_string()
    } else {
        format!(
            "The copies differ: {}.",
            disagreement_clause(&c.facts.disagreements)
        )
    };
    format!(
        "{} are the same {}-token block apart from variable names{appears}. The rule text calls \
         this correct because {reason}. {state} Verify that every copy decides what it should.",
        join_and(&sites),
        c.facts.token_len
    )
}

/// Whether the copies differ in an operator, a number or a property inside a decision test.
fn decision_differs(c: &Candidate) -> bool {
    c.facts.disagreements.iter().any(|d| d.decision)
}

fn naming_detail(c: &Candidate) -> String {
    let RuleFacts::Naming { names, module } = &c.facts.rule else {
        return String::new();
    };
    let agreement = if c.facts.agree {
        "and they currently agree".to_string()
    } else {
        format!(
            "and they do not agree: {}",
            disagreement_clause(&c.facts.disagreements)
        )
    };
    if let Some(module) = module {
        let pairs: Vec<String> = module
            .pairs
            .iter()
            .map(|p| {
                format!(
                    "{} matches {} ({} / {})",
                    name_of(&p.a),
                    name_of(&p.b),
                    site_ref(&p.a.site),
                    site_ref(&p.b.site)
                )
            })
            .collect();
        let overlap = if c.facts.agree {
            "The overlapping bodies currently agree.".to_string()
        } else {
            format!(
                "The overlapping bodies do not all agree: {}.",
                disagreement_clause(&c.facts.disagreements)
            )
        };
        return format!(
            "{} and {} overlap: {}. {overlap} Keep one module; re-export from the other during \
             the move, then delete it.",
            quoted(&module.files[0]),
            quoted(&module.files[1]),
            join_and(&pairs)
        );
    }
    let called: Vec<String> = names
        .iter()
        .map(|n| format!("{} in {}", name_of(n), site_ref(&n.site)))
        .collect();
    format!(
        "The same thing is called {}: the {} bodies are the same {}-token block apart from \
         variable names, {agreement}. Keep one, re-export or delete the other, and give it the \
         name that says what it does. Verify by diffing the {} bodies.",
        join_and(&called),
        names.len(),
        c.facts.token_len,
        names.len()
    )
}

fn primitive_detail(c: &Candidate, concept: &str) -> String {
    let RuleFacts::Primitive {
        differing_strings, ..
    } = &c.facts.rule
    else {
        return String::new();
    };
    let n = c.member_count();
    let sites: Vec<String> = c.facts.sites.iter().map(site_ref).collect();
    let what = if concept.is_empty() {
        "UI mechanism".to_string()
    } else {
        bare(concept).to_string()
    };
    let strings = if differing_strings.is_empty() {
        String::new()
    } else {
        let mut seen: Vec<(&str, &str)> = Vec::new();
        for d in differing_strings {
            if !seen.contains(&(d.a.as_str(), d.b.as_str())) {
                seen.push((d.a.as_str(), d.b.as_str()));
            }
        }
        let shown: Vec<String> = seen
            .iter()
            .take(4)
            .map(|(a, b)| format!("{} and {}", quoted(a), quoted(b)))
            .collect();
        format!(
            " The strings that differ between the copies are {}.",
            shown.join("; ")
        )
    };
    // Anything that differs and is not a string (a callee, a property, a number) is named too:
    // "apart from variable names and strings" is said only of what the copies share.
    let others: Vec<NamedDisagreement> = c
        .facts
        .disagreements
        .iter()
        .filter(|d| !differing_strings.contains(d))
        .cloned()
        .collect();
    let also = if others.is_empty() {
        String::new()
    } else {
        format!(
            " The copies also differ where {}.",
            disagreement_clause(&others)
        )
    };
    format!(
        "{n} components hand-write the same {what}: {} contain the same {}-token block apart \
         from variable names and strings.{strings}{also} Make it one hook or component in the \
         shared UI module and use it in each listed place. Verify by diffing the listed ranges.",
        join_and(&sites),
        c.facts.token_len
    )
}

/// The client findings for a candidate the judge confirmed: one row per site (design amendment
/// A11). Every row carries the candidate's shared text (what the copies are, where each is,
/// whether they agree and what differs) and its own path, line and quoted first line, so the
/// grouping can place it, the evidence check can look at it and a reviewer can decide it. The
/// rows share the candidate's captures, which is what links them to each other in the tree. A
/// candidate with no site yields the one placeless row it always did.
pub fn confirmed_findings(
    repo: &str,
    c: &Candidate,
    concept: &str,
    files: &[(String, String)],
) -> Vec<Finding> {
    // High only when the copies disagree on the decision itself (an operator, a number, a tested
    // property). Other differences (a string, a template name, an action type, a callee) are
    // named in the detail and do not raise the severity.
    let severity = match c.rule {
        CloneRule::SingleSourceLogic if decision_differs(c) && c.facts.correct_reason.is_none() => {
            "high"
        }
        CloneRule::SingleSourceLogic => "medium",
        CloneRule::NamingOneConcept | CloneRule::SharedPrimitive => "low",
    };
    let concept_with_article = if concept.is_empty() {
        String::new()
    } else if concept.to_ascii_lowercase().starts_with("the ") {
        concept.to_string()
    } else {
        format!("the {concept}")
    };
    // A decision may be a price or a permission, so copies the text calls correct are held for a
    // person instead of dropped.
    let held = c.facts.correct_reason.is_some();
    let detail = match c.rule {
        CloneRule::SingleSourceLogic => match c.facts.correct_reason {
            Some(reason) => correct_logic_detail(c, &concept_with_article, reason),
            None => logic_detail(c, &concept_with_article),
        },
        CloneRule::NamingOneConcept => naming_detail(c),
        CloneRule::SharedPrimitive => primitive_detail(c, &concept_with_article),
    };
    let mut captures: BTreeMap<String, String> = BTreeMap::new();
    if !concept.is_empty() {
        let key = if c.rule == CloneRule::SharedPrimitive {
            "mechanism"
        } else {
            "concept"
        };
        captures.insert(key.to_string(), concept.to_string());
    }
    // The family id both rules share when the same block is also a naming candidate: lets a
    // reader (and the exporter) link the two rows without merging them.
    let family =
        c.id.strip_prefix(&format!("{}:", c.rule.id()))
            .unwrap_or(&c.id);
    captures.insert("family".to_string(), family.to_string());

    let places: Vec<(String, usize, String)> = if c.facts.sites.is_empty() {
        vec![(String::new(), 0, String::new())]
    } else {
        c.facts
            .sites
            .iter()
            .map(|site| {
                (
                    site.path.clone(),
                    site.start_line as usize,
                    first_line(site, files),
                )
            })
            .collect()
    };
    places
        .into_iter()
        .map(|(path, line, snippet)| {
            let mut finding = Finding {
                repo: repo.to_string(),
                path,
                line,
                rule_id: c.rule.id().to_string(),
                severity: severity.to_string(),
                snippet,
                detail: detail.clone(),
                // The candidate is code's (token comparisons) and the decision that it is real is the
                // model's, so the package calls the row model-reviewed
                // (`report_export::how_checked`). Never calibrated; held for review only when the judge
                // was unsure ([`unsure_findings`]) or the rule text calls the copies correct.
                preview: true,
                preview_tool: Some(ARCH_PREVIEW_TOOL.to_string()),
                needs_review: held,
                confidence: Some(if held { "needs-review" } else { "high" }.to_string()),
                captures: captures.clone(),
                // No `evaluated_option_id`, like every other deterministic checker's defect: the
                // fix text lives on the rule's default option (the violating option carries
                // none), and the export resolves a finding's Fix through `evaluated_option_id`
                // first. Naming the violating option here would make the Fix line vanish and the
                // row be held for want of one.
                evaluated_option_id: None,
                kind: Some(FindingKind::Defect),
                ..Finding::default()
            };
            // The detail can quote the string literals the copies differ in, which may be
            // secrets.
            crate::onboard::redact::redact_finding(&mut finding);
            finding
        })
        .collect()
}

/// The rows for a candidate the review looked at and answered "unsure" about, in a rule where
/// other candidates were judged: one per site, like a confirmed candidate, but marked unsure
/// (`needs_review` and a needs-review confidence, the same held state calibration uses), so the
/// release gate holds each until the reviewer confirms it, rules it a false positive or edits its
/// severity. The detail is the row's problem statement in the client files, so it states only
/// what is true before and after that decision: what was found, where, and that the automated
/// review could not tell whether the places share one mechanism. The prompt to decide lives in
/// the "why waiting" text and the gate's message, never here.
pub fn unsure_findings(repo: &str, c: &Candidate, files: &[(String, String)]) -> Vec<Finding> {
    let sites: Vec<String> = c.facts.sites.iter().map(site_ref).collect();
    let subject = match c.rule {
        CloneRule::SingleSourceLogic => "one application decision written in more than one place",
        CloneRule::NamingOneConcept => "one concept that goes by more than one name",
        CloneRule::SharedPrimitive => "one UI mechanism written by hand in each place",
    };
    let detail = format!(
        "The same {}-token block, apart from variable names, was found at {}. The automated \
         review could not tell whether these places are {subject}. Verify by diffing the listed \
         lines.",
        c.facts.token_len,
        join_and(&sites)
    );
    let mut rows = confirmed_findings(repo, c, "", files);
    for row in &mut rows {
        row.detail.clone_from(&detail);
        row.needs_review = true;
        row.confidence = Some("needs-review".to_string());
        row.captures
            .insert("judge_verdict".to_string(), "unsure".to_string());
        crate::onboard::redact::redact_finding(row);
    }
    rows
}

/// One `not_assessed` row for a rule that was armed and found candidates but could not decide
/// them (never a finding, never clean).
pub fn not_assessed_row(
    repo: &str,
    rule: CloneRule,
    reason: NotAssessedReason,
    reason_detail: String,
    detail: String,
) -> Finding {
    let mut finding = Finding {
        repo: repo.to_string(),
        path: String::new(),
        line: 0,
        rule_id: rule.id().to_string(),
        severity: "info".to_string(),
        snippet: crate::onboard::redact::snippet_from_line(&reason_detail, 200),
        detail,
        located: false,
        preview: true,
        preview_tool: Some(ARCH_PREVIEW_TOOL.to_string()),
        kind: Some(FindingKind::NotAssessed(NotAssessedKind {
            reason,
            reason_detail,
        })),
        ..Finding::default()
    };
    crate::onboard::redact::redact_finding(&mut finding);
    finding
}

#[cfg(test)]
mod key_context_tests {
    //! A clone finding quotes single tokens and a site's first line, each cut from the client's
    //! files. Neither may carry a wallet key whose wallet word is elsewhere (#856 story 3, review
    //! round 2). Every key here is made up at runtime by `camerata_secrets::fixtures`.

    use super::*;

    /// Whether `text` holds any 12-character run of `key`'s hex body: a cut key still leaks.
    fn holds_part_of(text: &str, key: &str) -> bool {
        let body = &key[2..];
        (0..=body.len() - 12).any(|i| text.contains(&body[i..i + 12]))
    }

    #[test]
    fn a_quoted_token_that_is_a_key_is_masked_before_it_is_cut() {
        let key = camerata_secrets::fixtures::wallet_hex_key(460);
        let shown = quoted(&format!("\"{key}\""));
        assert!(!holds_part_of(&shown, &key), "part of the key shows");
    }

    #[test]
    fn a_first_line_whose_key_is_named_above_shows_no_key() {
        let key = camerata_secrets::fixtures::wallet_hex_key(461);
        let files = vec![(
            "src/payout.ts".to_string(),
            format!("// payout wallet\nexport const k = () =>\n  \"{key}\";\n"),
        )];
        let site = Site {
            path: "src/payout.ts".to_string(),
            start_line: 3,
            end_line: 3,
        };
        let shown = first_line(&site, &files);
        assert!(!holds_part_of(&shown, &key), "part of the key shows");
        assert!(shown.contains("private signing material"));
    }
}

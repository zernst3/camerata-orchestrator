//! Suppressions: the baseline/ratchet + the auditable waiver mechanism.
//!
//! The make-or-break brownfield decision: a legacy repo has hundreds of pre-existing
//! violations. If onboarding froze all new work until that debt was fixed, no team
//! would adopt it. So Camerata REPORTS everything but ENFORCES on the delta — new or
//! changed code — exactly like eslint/ruff/sonar baselines. A violation that is
//! suppressed (baselined or waived) does not block; a NEW one does.
//!
//! Two homes for two kinds of exception (per Zach's design):
//! - **Inline waiver** — a per-line, surgical exception, co-located with the code:
//!   `// camerata:allow RULE-ID -- reason [, TICKET]`. Shows in the PR diff (a
//!   reviewable, challengeable act), `git blame` gives who/when for free, travels
//!   through refactors. The linter model.
//! - **Central baseline** — bulk / legacy / policy exceptions in `.camerata/baseline.json`
//!   with metadata. The 400-violations-at-onboarding snapshot lives here, NOT as 400
//!   scattered comments.
//!
//! Three governance invariants regardless of home:
//! 1. **Reason required.** A reason-less waiver is itself a violation
//!    (`CAM-WAIVER-NEEDS-REASON`) — the un-auditable hole this exists to prevent.
//! 2. **Indexed centrally.** Inline waivers roll up into one queryable registry, so
//!    "show me everything we've waived" is a lookup, not a grep.
//! 3. **Stale ones surfaced.** A waiver whose violation no longer exists is a dead
//!    directive silently masking future violations — flag it for removal.
//!
//! Tie-back: a waiver can carry its tech-debt ticket (`-- accepted as debt, JIRA-123`),
//! so "ignore" and "create a story" become one auditable act.

use camerata_rules::merged_ids::same_rule;
use serde::{Deserialize, Serialize};

/// The inline waiver marker scanned out of source.
const MARKER: &str = "camerata:allow";

/// How far below its own line a standalone (own-line) waiver may reach. A reasoned
/// `camerata:allow` on its own line annotates the contiguous non-blank line run that follows
/// it (the statement/block it sits above), but no further than this many lines — the cap is
/// what stops a stray comment silencing half a file. Trailing (same-line) markers are
/// unaffected. See [`parse_inline_waivers`] / [`inline_applies`].
const MAX_WAIVER_REACH: usize = 10;

/// A per-line inline waiver parsed from a source comment.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct InlineWaiver {
    pub rule_id: String,
    /// The mandatory justification. `None` = a reason-less waiver (itself a violation).
    pub reason: Option<String>,
    /// Optional tracked ticket the waiver links to (the debt-story tie-back).
    pub ticket: Option<String>,
    pub path: String,
    /// 1-based line the marker is on.
    pub line: usize,
    /// 1-based last line (inclusive) this waiver reaches BELOW its marker, computed at parse
    /// time from the file's contiguous non-blank run under the marker, capped at
    /// [`MAX_WAIVER_REACH`]. `0` (the value hand-built waivers leave unset) means "fall back
    /// to the legacy same-line / directly-below rule" — see [`effective_reach`]. Reasoned
    /// waivers above a multi-line construct rely on this to cover the whole annotated block,
    /// not just the line directly below.
    #[serde(default)]
    pub reach_end: usize,
}

/// One entry in the central baseline (`.camerata/baseline.json`): a bulk/legacy/policy
/// suppression with full provenance.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BaselineEntry {
    pub rule_id: String,
    pub path: String,
    /// Content fingerprint (survives line drift; changes when the offending code itself
    /// changes — touching debt un-baselines it, which is the ratchet working).
    pub fingerprint: String,
    /// Mandatory reason (e.g. "pre-existing at onboarding").
    pub reason: String,
    pub accepted_by: String,
    /// ISO-8601 timestamp (stamped by the caller — this module stays time-free/pure).
    pub accepted_at: String,
    /// `baseline` (onboarding snapshot) | `policy` (org-wide waive-until).
    #[serde(default)]
    pub kind: String,
    /// Optional linked ticket.
    #[serde(default)]
    pub ticket: Option<String>,
}

/// The committed baseline document.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Baseline {
    #[serde(default)]
    pub entries: Vec<BaselineEntry>,
}

/// A minimal view of a finding this module needs to classify it (decoupled from
/// `onboard::Finding` so the logic stays pure and testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingRef {
    pub rule_id: String,
    pub path: String,
    pub line: usize,
    pub snippet: String,
}

/// How a finding is classified against the suppressions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// New / unwaived — the gate ENFORCES on these.
    Active,
    /// Waived by an inline `camerata:allow` comment.
    SuppressedInline,
    /// In the central baseline (accepted pre-existing debt / policy).
    SuppressedBaseline,
}

/// A unified suppression record for the central audit registry (inline + baseline rolled
/// up into one queryable view).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SuppressionRecord {
    pub rule_id: String,
    pub path: String,
    #[serde(default)]
    pub line: Option<usize>,
    pub reason: Option<String>,
    #[serde(default)]
    pub ticket: Option<String>,
    /// `inline` | `baseline`.
    pub source: String,
    #[serde(default)]
    pub accepted_by: Option<String>,
    #[serde(default)]
    pub accepted_at: Option<String>,
    /// True when this suppression no longer matches a live violation (dead directive).
    pub stale: bool,
    /// The repo (`owner/repo`) this suppression was found in. Set by the orchestration layer
    /// ([`crate::onboard::suppression_registry`]); the per-source builders leave it empty.
    #[serde(default)]
    pub repo: String,
}

// ── fingerprinting ──────────────────────────────────────────────────────────

// The hash and the fingerprint live in `camerata-api-types` so the review UI's decision memory
// calls the SAME function the baseline commits its values from (one implementation, no copy to
// drift). Re-exported here so every existing call site (`crate::suppression::fingerprint`, and
// `fnv1a` for the scan cache) resolves unchanged.
pub use camerata_api_types::fingerprint::fingerprint;
pub(crate) use camerata_api_types::fingerprint::fnv1a;

/// Build a baseline entry for a finding (accepted pre-existing debt). The caller
/// supplies who/when/reason so this stays time-free and pure.
pub fn baseline_entry(
    f: &FindingRef,
    accepted_by: &str,
    accepted_at: &str,
    reason: &str,
) -> BaselineEntry {
    BaselineEntry {
        rule_id: f.rule_id.clone(),
        path: f.path.clone(),
        fingerprint: fingerprint(&f.rule_id, &f.snippet),
        reason: reason.to_string(),
        accepted_by: accepted_by.to_string(),
        accepted_at: accepted_at.to_string(),
        kind: "baseline".to_string(),
        ticket: None,
    }
}

// ── inline waiver parsing ───────────────────────────────────────────────────

/// True if `t` looks like a ticket id, e.g. `JIRA-123`, `AB#42`, `GH-7`.
fn is_ticket(t: &str) -> bool {
    let Some(i) = t.find(['-', '#']) else {
        return false;
    };
    i > 0
        && i < t.len() - 1
        && t[..i].chars().all(|c| c.is_ascii_uppercase())
        && t[i + 1..].chars().all(|c| c.is_ascii_digit())
}

fn extract_ticket(reason: &str) -> Option<String> {
    reason
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(|t| t.trim())
        .find(|t| is_ticket(t))
        .map(|t| t.to_string())
}

/// Parse inline `camerata:allow RULE-ID -- reason [, TICKET]` waivers from one file.
pub fn parse_inline_waivers(path: &str, content: &str) -> Vec<InlineWaiver> {
    let lines: Vec<&str> = content.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(idx) = line.find(MARKER) else {
            continue;
        };
        let rest = line[idx + MARKER.len()..].trim();
        let mut parts = rest.splitn(2, char::is_whitespace);
        let rule_id = parts.next().unwrap_or("").trim().to_string();
        if rule_id.is_empty() {
            continue;
        }
        let after = parts.next().unwrap_or("").trim();
        let reason = after
            .strip_prefix("--")
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty());
        let ticket = reason.as_deref().and_then(extract_ticket);
        let marker_line = i + 1;
        out.push(InlineWaiver {
            rule_id,
            reason,
            ticket,
            path: path.to_string(),
            line: marker_line,
            reach_end: waiver_reach_end(&lines, i),
        });
    }
    out
}

/// The last (1-based, inclusive) line a waiver on `marker_idx` (0-based) reaches below itself:
/// the end of the contiguous run of non-blank lines directly under the marker, capped at
/// [`MAX_WAIVER_REACH`] lines. A blank line immediately below terminates the run (the marker
/// annotates nothing multi-line) and the result equals the marker's own line. This is the
/// standard linter-directive convention generalized from "the line directly below" to "the
/// block directly below", so a reasoned waiver above a multi-line construct covers all of it.
fn waiver_reach_end(lines: &[&str], marker_idx: usize) -> usize {
    let marker_line = marker_idx + 1;
    let mut end = marker_line;
    let cap = marker_line + MAX_WAIVER_REACH;
    let mut j = marker_idx + 1;
    while j < lines.len() {
        let ln = j + 1;
        if ln > cap || lines[j].trim().is_empty() {
            break;
        }
        end = ln;
        j += 1;
    }
    end
}

// ── classification ──────────────────────────────────────────────────────────

/// The last (1-based, inclusive) line a waiver reaches. A parsed waiver carries a computed
/// `reach_end` (the non-blank run under the marker, capped at [`MAX_WAIVER_REACH`]); a
/// hand-built waiver leaves it `0`, which falls back to the legacy "directly below" line so
/// existing callers keep their exact behavior.
fn effective_reach(w: &InlineWaiver) -> usize {
    if w.reach_end > w.line {
        w.reach_end
    } else {
        w.line + 1
    }
}

/// An inline waiver applies to a finding when they share rule + file and the finding sits on
/// the marker's own line (trailing) or anywhere within the marker's reach below it — the
/// contiguous block a reasoned waiver annotates, up to [`MAX_WAIVER_REACH`] lines.
fn inline_applies(w: &InlineWaiver, f: &FindingRef) -> bool {
    same_rule(&w.rule_id, &f.rule_id)
        && w.path == f.path
        && f.line >= w.line
        && f.line <= effective_reach(w)
}

/// Whether a baseline entry accepts this finding. The entry's fingerprint was made with the rule id
/// of its time, so it is compared under the entry's own id (a rule may have been merged since).
fn baseline_covers(e: &BaselineEntry, f: &FindingRef) -> bool {
    same_rule(&e.rule_id, &f.rule_id) && fingerprint(&e.rule_id, &f.snippet) == e.fingerprint
}

/// Classify one finding against the inline waivers + baseline.
pub fn classify_one(f: &FindingRef, inline: &[InlineWaiver], baseline: &Baseline) -> Status {
    // A reason-less inline waiver does NOT suppress (it's invalid; the finding stays
    // active and the waiver itself becomes a violation elsewhere).
    if inline
        .iter()
        .any(|w| w.reason.is_some() && inline_applies(w, f))
    {
        return Status::SuppressedInline;
    }
    if baseline.entries.iter().any(|e| baseline_covers(e, f)) {
        return Status::SuppressedBaseline;
    }
    Status::Active
}

/// The require-reason violations: every inline waiver with no reason. These are findings
/// the gate enforces — a bare `camerata:allow` is the un-auditable hole.
pub fn reasonless_waivers(inline: &[InlineWaiver]) -> Vec<&InlineWaiver> {
    inline.iter().filter(|w| w.reason.is_none()).collect()
}

/// The rule id surfaced for a reason-less waiver.
pub const REASONLESS_RULE_ID: &str = "CAM-WAIVER-NEEDS-REASON";

// ── stale detection + registry ──────────────────────────────────────────────

/// Inline waivers that match NO current finding — dead directives masking future
/// violations. (Only reasoned waivers can be "covering" something, so we check those.)
pub fn stale_inline<'a>(
    inline: &'a [InlineWaiver],
    findings: &[FindingRef],
) -> Vec<&'a InlineWaiver> {
    inline
        .iter()
        .filter(|w| w.reason.is_some())
        .filter(|w| !findings.iter().any(|f| inline_applies(w, f)))
        .collect()
}

/// Baseline entries whose fingerprint matches no current finding — resolved/moved debt
/// whose suppression should be removed.
pub fn stale_baseline<'a>(
    baseline: &'a Baseline,
    findings: &[FindingRef],
) -> Vec<&'a BaselineEntry> {
    baseline
        .entries
        .iter()
        .filter(|e| !findings.iter().any(|f| baseline_covers(e, f)))
        .collect()
}

/// Roll inline waivers + baseline entries into one auditable registry, each flagged
/// stale or not against the current findings.
pub fn registry(
    inline: &[InlineWaiver],
    baseline: &Baseline,
    findings: &[FindingRef],
) -> Vec<SuppressionRecord> {
    let stale_in: Vec<usize> = stale_inline(inline, findings)
        .iter()
        .map(|w| w.line)
        .collect();
    let mut out: Vec<SuppressionRecord> = inline
        .iter()
        .filter(|w| w.reason.is_some())
        .map(|w| SuppressionRecord {
            rule_id: w.rule_id.clone(),
            path: w.path.clone(),
            line: Some(w.line),
            reason: w.reason.clone(),
            ticket: w.ticket.clone(),
            source: "inline".to_string(),
            accepted_by: None,
            accepted_at: None,
            stale: stale_in.contains(&w.line),
            repo: String::new(),
        })
        .collect();
    let stale_bl: Vec<String> = stale_baseline(baseline, findings)
        .iter()
        .map(|e| e.fingerprint.clone())
        .collect();
    out.extend(baseline.entries.iter().map(|e| SuppressionRecord {
        rule_id: e.rule_id.clone(),
        path: e.path.clone(),
        line: None,
        reason: Some(e.reason.clone()),
        ticket: e.ticket.clone(),
        source: "baseline".to_string(),
        accepted_by: Some(e.accepted_by.clone()),
        accepted_at: Some(e.accepted_at.clone()),
        stale: stale_bl.contains(&e.fingerprint),
        repo: String::new(),
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(rule: &str, path: &str, line: usize, snip: &str) -> FindingRef {
        FindingRef {
            rule_id: rule.to_string(),
            path: path.to_string(),
            line,
            snippet: snip.to_string(),
        }
    }

    /// A client's code and committed baseline name the rule by the id it had when they were written.
    #[test]
    fn a_waiver_and_a_baseline_entry_under_a_merged_id_still_hold() {
        let old = "PYTHON-PARAMETERIZED-SQL-1";
        let f = FindingRef {
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
            path: "app.py".to_string(),
            line: 2,
            snippet: "db.execute(f\"select {x}\")".to_string(),
        };
        let code = format!(
            "# camerata:allow {old} -- fixed list of columns\n{}\n",
            f.snippet
        );
        let inline = parse_inline_waivers("app.py", &code);
        let none = Baseline::default();
        assert_eq!(classify_one(&f, &inline, &none), Status::SuppressedInline);
        assert!(stale_inline(&inline, std::slice::from_ref(&f)).is_empty());

        let was = FindingRef {
            rule_id: old.to_string(),
            ..f.clone()
        };
        let baseline = Baseline {
            entries: vec![baseline_entry(&was, "someone", "2026-10-01", "accepted")],
        };
        assert_eq!(classify_one(&f, &[], &baseline), Status::SuppressedBaseline);
        assert!(stale_baseline(&baseline, std::slice::from_ref(&f)).is_empty());

        // Another rule's waiver still says nothing about this one.
        let other = parse_inline_waivers("app.py", &code.replace(old, "SQL-MONEY-FLOAT-1"));
        assert_eq!(classify_one(&f, &other, &none), Status::Active);
    }

    #[test]
    fn fingerprint_is_stable_and_whitespace_insensitive() {
        let a = fingerprint("SEC-X", "let t =  \"abc\";");
        let b = fingerprint("SEC-X", "let t = \"abc\";");
        assert_eq!(a, b, "whitespace collapses");
        // A real edit to the offending code changes it (un-baselines -> ratchet).
        assert_ne!(a, fingerprint("SEC-X", "let t = \"xyz\";"));
        // Stable value (regression guard on the algorithm).
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn parses_inline_waiver_with_reason_and_ticket() {
        let src = "let k = sandbox_key; // camerata:allow SEC-NO-HARDCODED-SECRETS-1 -- public sandbox value, JIRA-123\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].rule_id, "SEC-NO-HARDCODED-SECRETS-1");
        assert_eq!(
            w[0].reason.as_deref(),
            Some("public sandbox value, JIRA-123")
        );
        assert_eq!(w[0].ticket.as_deref(), Some("JIRA-123"));
        assert_eq!(w[0].line, 1);
    }

    #[test]
    fn reasonless_waiver_is_flagged_and_does_not_suppress() {
        let src = "bad(); // camerata:allow SEC-X\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        assert!(w[0].reason.is_none());
        assert_eq!(reasonless_waivers(&w).len(), 1);
        // It does NOT suppress a matching finding (invalid waiver).
        let finding = f("SEC-X", "a.rs", 1, "bad()");
        assert_eq!(
            classify_one(&finding, &w, &Baseline::default()),
            Status::Active
        );
    }

    #[test]
    fn inline_suppresses_same_line_or_line_above() {
        let waivers = vec![InlineWaiver {
            rule_id: "R".into(),
            reason: Some("ok".into()),
            ticket: None,
            path: "a.rs".into(),
            line: 5,
            reach_end: 0,
        }];
        // trailing (same line)
        assert_eq!(
            classify_one(&f("R", "a.rs", 5, "x"), &waivers, &Baseline::default()),
            Status::SuppressedInline
        );
        // comment directly above (finding on line 6)
        assert_eq!(
            classify_one(&f("R", "a.rs", 6, "x"), &waivers, &Baseline::default()),
            Status::SuppressedInline
        );
        // unrelated line is NOT suppressed
        assert_eq!(
            classify_one(&f("R", "a.rs", 9, "x"), &waivers, &Baseline::default()),
            Status::Active
        );
        // different rule is NOT suppressed
        assert_eq!(
            classify_one(&f("OTHER", "a.rs", 5, "x"), &waivers, &Baseline::default()),
            Status::Active
        );
    }

    /// B.5 moved `fingerprint` to `camerata-api-types` so the review UI shares it. A baseline file
    /// COMMITTED before the move holds literal fingerprint strings, so the suppression results must
    /// be exactly what they were: these entries carry the pre-move values as literals, computed
    /// independently of the function under test and pinned, and a baseline written now reproduces
    /// them.
    #[test]
    fn suppression_results_are_unchanged_by_moving_the_fingerprint() {
        let snippet = "let t = \"abc\";";
        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "SEC-X".into(),
                path: "a.rs".into(),
                fingerprint: "61727d97b8fb274a".into(),
                reason: "pre-existing at onboarding".into(),
                accepted_by: "zach".into(),
                accepted_at: "2026-06-16T00:00:00Z".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };
        // Matched, including through a whitespace change and a drifted line.
        assert_eq!(
            classify_one(&f("SEC-X", "a.rs", 1, snippet), &[], &baseline),
            Status::SuppressedBaseline
        );
        assert_eq!(
            classify_one(
                &f("SEC-X", "a.rs", 40, "  let t =\t\"abc\";  "),
                &[],
                &baseline
            ),
            Status::SuppressedBaseline
        );
        // An edit, or another rule, is active.
        assert_eq!(
            classify_one(&f("SEC-X", "a.rs", 1, "let t = \"abd\";"), &[], &baseline),
            Status::Active
        );
        assert_eq!(
            classify_one(&f("SEC-Y", "a.rs", 1, snippet), &[], &baseline),
            Status::Active
        );
        // A baseline written today holds the same literal, and the server's re-export IS the
        // shared function.
        let written = baseline_entry(&f("SEC-X", "a.rs", 1, snippet), "z", "t", "r");
        assert_eq!(written.fingerprint, "61727d97b8fb274a");
        assert_eq!(
            fingerprint("SEC-X", snippet),
            camerata_api_types::fingerprint::fingerprint("SEC-X", snippet)
        );
        // Not stale while the finding still exists.
        assert!(stale_baseline(&baseline, &[f("SEC-X", "a.rs", 1, snippet)]).is_empty());
    }

    #[test]
    fn baseline_suppresses_by_fingerprint_and_ratchets_on_edit() {
        let snippet = "let token = \"ghp_xxx\";";
        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "SEC-X".into(),
                path: "a.rs".into(),
                fingerprint: fingerprint("SEC-X", snippet),
                reason: "pre-existing at onboarding".into(),
                accepted_by: "zach".into(),
                accepted_at: "2026-06-16T00:00:00Z".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };
        // Same offending content (even on a drifted line) is suppressed.
        assert_eq!(
            classify_one(&f("SEC-X", "a.rs", 99, snippet), &[], &baseline),
            Status::SuppressedBaseline
        );
        // Edited offending content is NEW -> active (the ratchet tightens).
        assert_eq!(
            classify_one(
                &f("SEC-X", "a.rs", 99, "let token = \"new\";"),
                &[],
                &baseline
            ),
            Status::Active
        );
    }

    #[test]
    fn stale_suppressions_are_detected() {
        // An inline waiver covering nothing (the violation was fixed) is stale.
        let waivers = vec![InlineWaiver {
            rule_id: "R".into(),
            reason: Some("x".into()),
            ticket: None,
            path: "a.rs".into(),
            line: 5,
            reach_end: 0,
        }];
        let findings: Vec<FindingRef> = vec![]; // no live violation
        assert_eq!(stale_inline(&waivers, &findings).len(), 1);
        // A baseline entry with no matching finding is stale.
        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "R".into(),
                path: "a.rs".into(),
                fingerprint: fingerprint("R", "gone"),
                reason: "x".into(),
                accepted_by: "z".into(),
                accepted_at: "t".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };
        assert_eq!(stale_baseline(&baseline, &findings).len(), 1);
    }

    #[test]
    fn registry_rolls_up_inline_and_baseline_with_stale_flags() {
        let waivers = vec![InlineWaiver {
            rule_id: "R".into(),
            reason: Some("x".into()),
            ticket: Some("AB-9".into()),
            path: "a.rs".into(),
            line: 5,
            reach_end: 0,
        }];
        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "S".into(),
                path: "b.rs".into(),
                fingerprint: fingerprint("S", "live"),
                reason: "debt".into(),
                accepted_by: "z".into(),
                accepted_at: "t".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };
        // The baseline entry matches a live finding; the inline one does not.
        let findings = vec![f("S", "b.rs", 3, "live")];
        let reg = registry(&waivers, &baseline, &findings);
        assert_eq!(reg.len(), 2);
        let inline_rec = reg.iter().find(|r| r.source == "inline").unwrap();
        assert!(inline_rec.stale, "inline waiver covers no live finding");
        assert_eq!(inline_rec.ticket.as_deref(), Some("AB-9"));
        let bl_rec = reg.iter().find(|r| r.source == "baseline").unwrap();
        assert!(!bl_rec.stale, "baseline entry still covers a live finding");
        assert_eq!(bl_rec.accepted_by.as_deref(), Some("z"));
    }

    // ── baseline_entry builder ──────────────────────────────────────────────────

    #[test]
    fn baseline_entry_builder_fills_all_fields() {
        let finding = f("SEC-X", "src/main.rs", 42, "let k = \"secret\";");
        let entry = baseline_entry(&finding, "alice", "2026-06-19T00:00:00Z", "pre-existing");
        assert_eq!(entry.rule_id, "SEC-X");
        assert_eq!(entry.path, "src/main.rs");
        assert_eq!(entry.accepted_by, "alice");
        assert_eq!(entry.accepted_at, "2026-06-19T00:00:00Z");
        assert_eq!(entry.reason, "pre-existing");
        assert_eq!(entry.kind, "baseline");
        assert!(entry.ticket.is_none());
        // The fingerprint must match what fingerprint() would compute independently.
        assert_eq!(
            entry.fingerprint,
            fingerprint("SEC-X", "let k = \"secret\";")
        );
    }

    #[test]
    fn baseline_entry_fingerprint_is_whitespace_insensitive() {
        let f1 = f("R", "a.rs", 1, "let x  =  1;");
        let f2 = f("R", "a.rs", 1, "let x = 1;");
        let e1 = baseline_entry(&f1, "z", "t", "reason");
        let e2 = baseline_entry(&f2, "z", "t", "reason");
        assert_eq!(
            e1.fingerprint, e2.fingerprint,
            "whitespace collapse means both produce same fingerprint"
        );
    }

    // ── fingerprint changes when rule-id changes ─────────────────────────────

    #[test]
    fn fingerprint_differs_across_rule_ids() {
        let fp1 = fingerprint("SEC-A", "let k = 1;");
        let fp2 = fingerprint("SEC-B", "let k = 1;");
        assert_ne!(
            fp1, fp2,
            "same snippet under different rules must produce different fingerprints"
        );
    }

    // ── parse_inline_waivers edge cases ─────────────────────────────────────

    #[test]
    fn parses_multiple_waivers_in_same_file() {
        let src = "\
line1; // camerata:allow R1 -- reason one\n\
line2;\n\
line3; // camerata:allow R2 -- reason two, GH-7\n";
        let w = parse_inline_waivers("x.rs", src);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].rule_id, "R1");
        assert_eq!(w[0].line, 1);
        assert_eq!(w[1].rule_id, "R2");
        assert_eq!(w[1].line, 3);
        // GH-7 matches the ticket pattern (2 uppercase letters + hyphen + digits).
        assert_eq!(w[1].ticket.as_deref(), Some("GH-7"));
    }

    #[test]
    fn parse_inline_waivers_ignores_lines_without_marker() {
        let src = "// just a normal comment\ncode();\n// TODO: fix this\n";
        let w = parse_inline_waivers("x.rs", src);
        assert!(w.is_empty());
    }

    #[test]
    fn parse_inline_waivers_marker_embedded_in_code_comment() {
        // The marker can appear anywhere on the line (typical: end of code line).
        let src = "foo.bar(); /* camerata:allow SEC-Y -- embedded ok */\n";
        let w = parse_inline_waivers("y.rs", src);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].rule_id, "SEC-Y");
        assert!(w[0].reason.is_some());
    }

    #[test]
    fn parse_inline_waivers_bare_marker_with_no_rule_id_is_skipped() {
        // A bare `camerata:allow` with nothing after it should produce no entry.
        let src = "code(); // camerata:allow\n";
        let w = parse_inline_waivers("a.rs", src);
        assert!(w.is_empty(), "a marker with no rule id must be skipped");
    }

    // ── ticket extraction with both separators ───────────────────────────────

    #[test]
    fn ticket_with_hyphen_separator_is_extracted() {
        // AB-123 uses a hyphen (different from the JIRA-style hash).
        let src = "code(); // camerata:allow R -- reason, AB-123\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].ticket.as_deref(), Some("AB-123"));
    }

    #[test]
    fn ticket_with_hash_separator_is_extracted() {
        // GH#42 uses a hash (GitHub issue link style).
        let src = "code(); // camerata:allow R -- see GH#42\n";
        let w = parse_inline_waivers("a.rs", src);
        // GH#42: prefix="GH" (uppercase), separator='#', digits="42" -> valid ticket.
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].ticket.as_deref(), Some("GH#42"));
    }

    // ── classify_one: different path means no suppression ───────────────────

    #[test]
    fn inline_does_not_suppress_finding_in_different_file() {
        let waivers = vec![InlineWaiver {
            rule_id: "R".into(),
            reason: Some("ok".into()),
            ticket: None,
            path: "a.rs".into(),
            line: 1,
            reach_end: 0,
        }];
        // Same rule, same line, but DIFFERENT path — must not suppress.
        let finding = f("R", "b.rs", 1, "x");
        assert_eq!(
            classify_one(&finding, &waivers, &Baseline::default()),
            Status::Active
        );
    }

    // ── reasonless_waivers: only returns waivers without a reason ────────────

    #[test]
    fn reasonless_waivers_does_not_include_reasoned_waivers() {
        let waivers = vec![
            InlineWaiver {
                rule_id: "A".into(),
                reason: Some("because".into()),
                ticket: None,
                path: "a.rs".into(),
                line: 1,
                reach_end: 0,
            },
            InlineWaiver {
                rule_id: "B".into(),
                reason: None, // reasonless
                ticket: None,
                path: "a.rs".into(),
                line: 2,
                reach_end: 0,
            },
        ];
        let bad = reasonless_waivers(&waivers);
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].rule_id, "B");
    }

    #[test]
    fn fingerprint_whitespace_insensitivity_edge_cases() {
        // Edge case: various forms of whitespace (tabs, multiple spaces, newlines).
        // Fingerprint should normalize all to single spaces.
        let a = fingerprint("R", "let x  =  1;");
        let b = fingerprint("R", "let x = 1;");
        assert_eq!(a, b, "double spaces normalize");

        let c = fingerprint("R", "fn\tfoo\t()\t{}\n");
        let d = fingerprint("R", "fn foo () {}");
        assert_eq!(c, d, "tabs and newlines normalize to spaces");

        // Leading/trailing whitespace on the snippet is also collapsed.
        let e = fingerprint("R", "   code   ");
        let f = fingerprint("R", "code");
        assert_eq!(e, f, "leading/trailing whitespace removed");
    }

    #[test]
    fn classify_one_inline_waiver_without_reason_is_not_suppression() {
        // Edge case: inline waiver with no reason should NOT suppress the finding.
        // The finding itself stays active, and the waiver becomes a violation
        // (CAM-WAIVER-NEEDS-REASON).
        let waivers = vec![InlineWaiver {
            rule_id: "SEC-X".into(),
            reason: None, // no reason
            ticket: None,
            path: "a.rs".into(),
            line: 5,
            reach_end: 0,
        }];
        let finding = f("SEC-X", "a.rs", 5, "bad code");
        let status = classify_one(&finding, &waivers, &Baseline::default());
        assert_eq!(
            status,
            Status::Active,
            "waiver without reason does NOT suppress"
        );
    }

    #[test]
    fn baseline_fingerprint_content_changes_invalidate_suppression() {
        // Edge case: baseline matches by fingerprint. Any edit to the offending
        // code (even one character) flips the fingerprint and un-baselines it.
        let snippet_original = "let key = \"abc123\";";
        let snippet_edited = "let key = \"abc124\";";

        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "SEC-X".into(),
                path: "a.rs".into(),
                fingerprint: fingerprint("SEC-X", snippet_original),
                reason: "pre-existing".into(),
                accepted_by: "z".into(),
                accepted_at: "t".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };

        // Original snippet is suppressed.
        let finding_orig = f("SEC-X", "a.rs", 1, snippet_original);
        assert_eq!(
            classify_one(&finding_orig, &[], &baseline),
            Status::SuppressedBaseline
        );

        // Edited snippet is NOT suppressed (ratchet tightens).
        let finding_edited = f("SEC-X", "a.rs", 1, snippet_edited);
        assert_eq!(
            classify_one(&finding_edited, &[], &baseline),
            Status::Active
        );
    }

    #[test]
    fn parse_inline_waivers_reason_with_multiple_commas() {
        // Edge case: reason can contain commas; only the last comma-separated
        // token that looks like a ticket is extracted.
        let src = "code(); // camerata:allow R -- reason, part1, JIRA-99, part2\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        // The ticket finder looks for the first match, so it will be JIRA-99.
        assert_eq!(w[0].ticket.as_deref(), Some("JIRA-99"));
    }

    #[test]
    fn inline_waiver_line_numbering_is_1_based() {
        // Edge case: line numbers in inline waivers should be 1-based (human-friendly),
        // not 0-based.
        let src = "// line 1\ncode(); // camerata:allow R -- ok\n// line 3\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].line, 2, "second line is line 2 (1-based)");
    }

    #[test]
    fn stale_detection_ignores_reasonless_waivers() {
        // Edge case: stale_inline should only flag REASONED waivers as stale.
        // Reasonless waivers are violations in their own right, not "stale" suppressions.
        let waivers = vec![
            InlineWaiver {
                rule_id: "R".into(),
                reason: Some("valid".into()),
                ticket: None,
                path: "a.rs".into(),
                line: 1,
                reach_end: 0,
            },
            InlineWaiver {
                rule_id: "R".into(),
                reason: None, // reasonless (a violation, not a suppression)
                ticket: None,
                path: "a.rs".into(),
                line: 2,
                reach_end: 0,
            },
        ];
        let findings: Vec<FindingRef> = vec![]; // no findings
        let stale = stale_inline(&waivers, &findings);
        // Only the reasoned waiver on line 1 should be flagged as stale.
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].line, 1);
    }

    #[test]
    fn registry_excludes_reasonless_waivers_from_suppression_records() {
        // Edge case: registry rolls up suppressions. Reasonless waivers should NOT
        // appear in the registry (they're violations, not suppressions).
        let waivers = vec![
            InlineWaiver {
                rule_id: "R1".into(),
                reason: Some("ok".into()),
                ticket: None,
                path: "a.rs".into(),
                line: 1,
                reach_end: 0,
            },
            InlineWaiver {
                rule_id: "R2".into(),
                reason: None, // excluded from registry
                ticket: None,
                path: "a.rs".into(),
                line: 2,
                reach_end: 0,
            },
        ];
        let baseline = Baseline::default();
        let findings = vec![f("R1", "a.rs", 1, "x")];
        let reg = registry(&waivers, &baseline, &findings);

        // Only one record (the reasoned waiver).
        assert_eq!(reg.len(), 1);
        assert_eq!(reg[0].rule_id, "R1");
    }

    #[test]
    fn ticket_extraction_with_mixed_case_and_formats() {
        // Edge case: ticket IDs must have uppercase prefix + separator + digits.
        // Mixed-case or invalid formats should not match.
        let src = "code(); // camerata:allow R -- reason, lowercase-123\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        // lowercase-123 has a lowercase prefix, so it's not a valid ticket.
        assert!(w[0].ticket.is_none());

        // Valid uppercase version.
        let src2 = "code(); // camerata:allow R -- reason, VALID-123\n";
        let w2 = parse_inline_waivers("a.rs", src2);
        assert_eq!(w2[0].ticket.as_deref(), Some("VALID-123"));
    }

    #[test]
    fn baseline_match_by_content_not_line_number() {
        // Edge case: baseline suppresses by fingerprint (content), not line number.
        // A finding on a completely different line with the same snippet is still suppressed.
        let snippet = "dangerous_api_call();";
        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "API-X".into(),
                path: "a.rs".into(),
                fingerprint: fingerprint("API-X", snippet),
                reason: "pre-existing".into(),
                accepted_by: "z".into(),
                accepted_at: "t".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };

        // Same snippet on line 1 is suppressed.
        assert_eq!(
            classify_one(&f("API-X", "a.rs", 1, snippet), &[], &baseline),
            Status::SuppressedBaseline
        );

        // Same snippet on line 999 (file edited, lines shifted) is STILL suppressed.
        assert_eq!(
            classify_one(&f("API-X", "a.rs", 999, snippet), &[], &baseline),
            Status::SuppressedBaseline
        );
    }

    #[test]
    fn classify_one_baseline_does_not_suppress_different_rule() {
        // Edge case: baseline suppresses by rule ID + fingerprint. A baseline
        // entry for SEC-X does NOT suppress a finding on SEC-Y, even with the same snippet.
        let snippet = "x = 1;";
        let baseline = Baseline {
            entries: vec![BaselineEntry {
                rule_id: "SEC-X".into(),
                path: "a.rs".into(),
                fingerprint: fingerprint("SEC-X", snippet),
                reason: "ok".into(),
                accepted_by: "z".into(),
                accepted_at: "t".into(),
                kind: "baseline".into(),
                ticket: None,
            }],
        };

        // Finding on different rule is NOT suppressed.
        let finding = f("SEC-Y", "a.rs", 1, snippet);
        assert_eq!(classify_one(&finding, &[], &baseline), Status::Active);
    }

    #[test]
    fn own_line_waiver_reaches_contiguous_block_below() {
        // A reasoned own-line waiver annotates the whole non-blank construct beneath it,
        // not just the line directly below.
        let src = "\
// camerata:allow R -- covers the block below\n\
create table t (\n\
  id int,\n\
  name text\n\
);\n";
        let w = parse_inline_waivers("a.sql", src);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].line, 1);
        assert_eq!(w[0].reach_end, 5, "the 4-line construct + marker line");
        // A finding anywhere inside the block is suppressed.
        for ln in 2..=5 {
            assert_eq!(
                classify_one(&f("R", "a.sql", ln, "x"), &w, &Baseline::default()),
                Status::SuppressedInline,
                "line {ln} within the reached block"
            );
        }
        // The line after the block (blank-terminated run) is NOT reached.
        assert_eq!(
            classify_one(&f("R", "a.sql", 6, "x"), &w, &Baseline::default()),
            Status::Active
        );
    }

    #[test]
    fn blank_line_immediately_below_terminates_reach() {
        // A marker with a blank line under it annotates nothing multi-line: reach_end == line.
        let src = "// camerata:allow R -- nothing below\n\ncode();\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        assert_eq!(
            w[0].reach_end, 1,
            "blank line terminates the run at the marker line"
        );
        // Legacy fallback still lets it reach the directly-below line (effective_reach).
        assert_eq!(
            classify_one(&f("R", "a.rs", 2, "x"), &w, &Baseline::default()),
            Status::SuppressedInline
        );
        // But not two lines down.
        assert_eq!(
            classify_one(&f("R", "a.rs", 3, "x"), &w, &Baseline::default()),
            Status::Active
        );
    }

    #[test]
    fn waiver_reach_is_capped_at_max() {
        // A marker above a huge unbroken block only reaches MAX_WAIVER_REACH lines.
        let mut src = String::from("// camerata:allow R -- big block\n");
        for i in 0..30 {
            src.push_str(&format!("line{i};\n"));
        }
        let w = parse_inline_waivers("a.rs", &src);
        assert_eq!(w.len(), 1);
        assert_eq!(
            w[0].reach_end,
            1 + MAX_WAIVER_REACH,
            "reach stops at the cap"
        );
        // The last reached line is suppressed…
        assert_eq!(
            classify_one(
                &f("R", "a.rs", 1 + MAX_WAIVER_REACH, "x"),
                &w,
                &Baseline::default()
            ),
            Status::SuppressedInline
        );
        // …the one past the cap is not.
        assert_eq!(
            classify_one(
                &f("R", "a.rs", 2 + MAX_WAIVER_REACH, "x"),
                &w,
                &Baseline::default()
            ),
            Status::Active
        );
    }

    #[test]
    fn reasonless_own_line_waiver_still_does_not_suppress_within_reach() {
        // Reach extension must not weaken the reason requirement: a reason-less waiver
        // suppresses nothing, even inside its computed block.
        let src = "// camerata:allow R\ncode_a();\ncode_b();\n";
        let w = parse_inline_waivers("a.rs", src);
        assert_eq!(w.len(), 1);
        assert!(w[0].reason.is_none());
        assert!(
            w[0].reach_end >= 3,
            "block is computed regardless of reason"
        );
        assert_eq!(
            classify_one(&f("R", "a.rs", 2, "x"), &w, &Baseline::default()),
            Status::Active,
            "reason-less waiver does not suppress even within reach"
        );
    }

    #[test]
    fn is_ticket_edge_cases() {
        // Internal function, but worth verifying edge cases.
        // Valid tickets: uppercase prefix, separator (- or #), digits.
        assert!(is_ticket("JIRA-123"));
        assert!(is_ticket("GH#99"));
        assert!(is_ticket("A-1"));
        assert!(is_ticket("ABCD#9999"));

        // Invalid: lowercase prefix.
        assert!(!is_ticket("jira-123"));
        // Invalid: no separator.
        assert!(!is_ticket("JIRA123"));
        // Invalid: separator at boundary.
        assert!(!is_ticket("-123"));
        assert!(!is_ticket("JIRA-"));
        // Invalid: non-digit after separator.
        assert!(!is_ticket("JIRA-abc"));
    }
}

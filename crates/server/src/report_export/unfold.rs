//! Places a ruled-out row carries for another rule become rows of their own.
//!
//! A merge puts other rules' problems on a row: sites of another rule or another service in its
//! `also_locations`, and rules it `also_matches` at its own place. A reviewer who rules that row
//! out has ruled on its own problem and nothing else (owner ruling, 2026-11-15): the places it
//! carried for other rules stay open until they are ruled on themselves. Left on the ruled-out
//! row they would leave `findings` with it and be counted nowhere, a finding merged away. So the
//! overlay, which every export and the cockpit read, unfolds each of them into a row of its own.
//!
//! # The row
//!
//! * rule id, repo, path and line are the carried place's; the snippet is the one the host held
//!   for that place (nothing is invented: a place the host held no snippet for carries none, and
//!   the internal note says so);
//! * it is held for a decision (`needs_review`), with the neutral client note
//!   [`UNFOLD_CLIENT_NOTE`] as its explanation (after the absorbed site's own headline, when the
//!   host recorded one) and an internal-only note, [`UNFOLDED_FROM_CAPTURE`], that names the host
//!   by its readable id;
//! * its severity is the higher of the place's own recorded severity and the host's before the
//!   ruling; the exporters then apply the
//!   carried rule's own bounds (its floor, among them) like any other row;
//! * its site key is built from the host's key, the carried rule and the place's own key, so a
//!   decision on it sticks across exports, and a ruling that rules it out leaves nothing to unfold
//!   again;
//! * a place that already has a row of its own (the same rule at the same repo, path and line, the
//!   identity the review tree's unfold uses) gets no second row.
//!
//! # A ruling about one rule (V1 item 33 finding 1)
//!
//! A closing record that says what it is about ([`RuledOut::ThisRule`], `ruling_scope` on the
//! record) rules out its own rule and nothing else. The other rules the host cited at its own
//! place are not unfolded into one empty row each: ONE row is promoted. It takes the host's
//! headline, detail, snippet and severity, carries the next rule by `primary_rank`, and keeps the
//! remaining rules as "Also matches". It is held for a decision like any unfolded row, and a
//! ruling on it by name promotes the next one (the loop below runs again over the rows it added).
//! A [`RuledOut::WholePlace`] record says nothing is wrong at the place for any rule: nothing is
//! promoted and the carried rules close with the host, unless the host is rated High or Critical
//! (owner ruling 2026-11-30): then it is read as a ruling on the host's own rule. A record with no scope
//! ([`RuledOut::Legacy`]) is read exactly as before. Places at other lines (`also_locations`)
//! unfold in every mode, and in the two new modes inherit the host's headline when they recorded
//! none.
//!
//! The carried places are removed from the host as they are unfolded, so a count that reads the
//! host and the new rows (a Patterns across services cell) counts each place once, and
//! `open_beside_ruled_out` stays empty in a normal export.

use std::collections::{BTreeMap, HashSet};

use camerata_api_types::audit::FindingKind;
use camerata_api_types::snippet::is_outside_tool;

use super::finding_key;
use crate::onboard::patterns_matrix::is_other_rules_place;
use crate::onboard::{Finding, ScanReport};
use crate::scan_tools::code_line::{shown_code, CODE_LINE_CAPTURE};

/// The `captures` key on an unfolded row: the internal-only note that names the ruled-out row
/// the place was merged into. A bookkeeping key; no client output reads it.
pub const UNFOLDED_FROM_CAPTURE: &str = "unfolded_from";
/// What a client reads on an unfolded row.
pub const UNFOLD_CLIENT_NOTE: &str = "Was grouped with a problem that was ruled out; still open.";

/// How a ruled-out row was ruled out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuledOut {
    /// A record from before the ruling said what it was about: the carried rules unfold into one
    /// row each, as they always did.
    Legacy,
    /// The ruling is about the host's own rule: one row is promoted to carry the problem.
    ThisRule,
    /// The ruling says nothing is wrong at this place for any rule: nothing is promoted.
    WholePlace,
}

/// One place a ruled-out row carried for another rule.
struct Carried {
    repo: String,
    path: String,
    line: usize,
    rule_id: String,
    /// What the row's key is made from, so it stays as it was stored.
    snippet: String,
    /// The code of the place, as a reader sees it.
    code: String,
    headline: String,
    /// The severity the place was rated before it was grouped; empty when none was recorded.
    severity: String,
    consequence: bool,
}

/// Unfold the places every row `ruled_out` names carries for another rule, in `report`. Returns
/// how many rows were added. The carried places leave the ruled-out row whether or not they get a
/// row (a place with a row of its own is already counted there).
pub(crate) fn unfold_ruled_out(
    report: &mut ScanReport,
    ruled_out: &dyn Fn(&Finding) -> Option<RuledOut>,
) -> usize {
    // Most reports have no ruled-out row that carries anything: build nothing for them.
    if !report.findings.iter().any(|f| {
        (!f.also_locations.is_empty()
            || !f.also_matches.is_empty()
            || f.flagged_by.iter().any(|b| b.tool.is_none()))
            && ruled_out(f).is_some()
    }) {
        return 0;
    }
    let mut keys: HashSet<String> = HashSet::new();
    let mut placed: HashSet<(String, String, usize, String)> = HashSet::new();
    for f in &report.findings {
        let rule = f.rule_id.to_ascii_uppercase();
        keys.insert(finding_key(f));
        placed.insert((f.repo.clone(), f.path.clone(), f.line, rule));
        // A ruled-out row's folded sources are carried below, so they do not stand for a place.
        for b in f.flagged_by.iter().filter(|_| ruled_out(f).is_none()) {
            placed.insert((
                f.repo.clone(),
                b.path.clone(),
                b.line,
                b.rule_id.to_ascii_uppercase(),
            ));
        }
    }

    // The rows added in one round are looked at in the next: a promoted row the reviewer ruled out
    // by name hands the problem to the rule after it.
    let total_before = report.findings.len();
    let mut from = 0;
    loop {
        let hosts: Vec<usize> = (from..report.findings.len())
            .filter(|&i| ruled_out(&report.findings[i]).is_some())
            .collect();
        from = report.findings.len();
        let mut added: Vec<Finding> = Vec::new();
        for i in hosts {
            let host = &mut report.findings[i];
            let mut mode = ruled_out(host).unwrap_or(RuledOut::Legacy);
            // Owner ruling 2026-11-30: no ruling on the whole place when the row heading it is
            // rated High or Critical. Such a record closes the host's own rule and nothing it
            // carries: the rest is promoted, as a ruling on that rule alone would.
            if mode == RuledOut::WholePlace
                && crate::decisions::routes::whole_place_blocked(&host.severity)
            {
                mode = RuledOut::ThisRule;
            }
            unfold_host(host, mode, &mut keys, &mut placed, &mut added);
        }
        if added.is_empty() {
            break;
        }
        report.findings.extend(added);
    }
    report.findings.len() - total_before
}

fn unfold_host(
    host: &mut Finding,
    mode: RuledOut,
    keys: &mut HashSet<String>,
    placed: &mut HashSet<(String, String, usize, String)>,
    added: &mut Vec<Finding>,
) {
    let host_key = finding_key(host);
    let mut carried: Vec<Carried> = Vec::new();
    let (carried_sites, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut host.also_locations)
        .into_iter()
        .partition(|l| is_other_rules_place(host, &l.repo, &l.rule_id));
    // The places that stay are put back as they were; nothing here makes a site.
    let mut kept = kept;
    std::mem::swap(&mut host.also_locations, &mut kept);
    for l in carried_sites {
        carried.push(Carried {
            repo: l.repo,
            path: l.path,
            line: l.line,
            rule_id: l.rule_id,
            code: l.snippet.clone(),
            snippet: l.snippet,
            headline: l.headline,
            severity: l.severity,
            consequence: l.consequence,
        });
    }
    // The rules at the host's own place. A whole-place ruling closes them with the host.
    let mut own_place: Vec<String> = Vec::new();
    // A row the collapse folded into the host under a rule of its own is a place the ruling does
    // not cover. A source from an external tool stays: the host's own rule covers it. A folded
    // source at the host's own place is one more rule there (a whole-place ruling closes it); one
    // at another place unfolds like a carried site.
    let (folded, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut host.flagged_by)
        .into_iter()
        .partition(|b| b.tool.is_none() && is_other_rules_place(host, &host.repo, &b.rule_id));
    host.flagged_by = stay;
    for b in folded {
        let at_host = b.path == host.path && b.line == host.line;
        if at_host && mode == RuledOut::WholePlace {
            host.flagged_by.push(b);
            continue;
        }
        if at_host && mode == RuledOut::ThisRule {
            if !own_place.iter().any(|r| r.eq_ignore_ascii_case(&b.rule_id)) {
                own_place.push(b.rule_id);
            }
            continue;
        }
        // The host's snippet is evidence for the host's own place only.
        let (snippet, code) = if at_host {
            (host.snippet.clone(), shown_code(host).to_string())
        } else {
            Default::default()
        };
        carried.push(Carried {
            repo: host.repo.clone(),
            path: b.path,
            line: b.line,
            rule_id: b.rule_id,
            snippet,
            code,
            headline: String::new(),
            severity: String::new(),
            consequence: false,
        });
    }
    if mode != RuledOut::WholePlace {
        for rule in std::mem::take(&mut host.also_matches) {
            if is_other_rules_place(host, &host.repo, &rule) {
                own_place.push(rule);
            } else {
                host.also_matches.push(rule);
            }
        }
    }
    match mode {
        RuledOut::Legacy => {
            for rule in own_place {
                carried.push(Carried {
                    repo: host.repo.clone(),
                    path: host.path.clone(),
                    line: host.line,
                    rule_id: rule,
                    snippet: host.snippet.clone(),
                    code: shown_code(host).to_string(),
                    headline: String::new(),
                    severity: String::new(),
                    consequence: false,
                });
            }
        }
        RuledOut::ThisRule => promote_next(host, &host_key, own_place, keys, placed, added),
        RuledOut::WholePlace => {}
    }
    let inherited = host_headline(host);
    for mut c in carried {
        if mode != RuledOut::Legacy && c.headline.trim().is_empty() {
            c.headline.clone_from(&inherited);
        }
        let own_key =
            camerata_api_types::site_key::site_key(&c.repo, &c.path, &c.rule_id, &c.snippet, 0);
        let place = (
            c.repo.clone(),
            c.path.clone(),
            c.line,
            c.rule_id.to_ascii_uppercase(),
        );
        if placed.contains(&place) {
            continue;
        }
        let key = unfolded_key(&host_key, &c.rule_id, &own_key, c.line, keys);
        placed.insert(place);
        added.push(row_for(host, &host_key, c, key));
    }
}

/// The stable key of an unfolded row: the host's key, the carried rule and the place's own key,
/// so a decision on it sticks across exports. Two places of one rule in one file can share a
/// snippet (or have none): the place's line tells them apart, then a counter for the rest.
fn unfolded_key(
    host_key: &str,
    rule_id: &str,
    own_key: &str,
    line: usize,
    keys: &mut HashSet<String>,
) -> String {
    let base = format!("{host_key}\u{0}unfolded\u{0}{rule_id}\u{0}{own_key}");
    let mut key = base.clone();
    if keys.contains(&key) {
        key = format!("{base}\u{0}line{line}");
    }
    let mut n = 1;
    while keys.contains(&key) {
        key = format!("{base}\u{0}{n}");
        n += 1;
    }
    keys.insert(key.clone());
    key
}

/// The title of the host's problem: the text before the headline separator, or the whole detail
/// when the host has no separate title.
fn host_headline(host: &Finding) -> String {
    match host.detail.split_once(crate::ai_audit::HEADLINE_SEP) {
        Some((title, _)) => title.trim().to_string(),
        None => host.detail.trim().to_string(),
    }
}

/// Promote ONE row to carry the host's problem under the next rule it cited at its own place:
/// the highest `primary_rank` among the rules that do not already have a row of their own there.
/// The others stay on the promoted row as "Also matches". Nothing is promoted when no rule is
/// left, or when every one already has a row of its own (the problem is then open under them).
fn promote_next(
    host: &Finding,
    host_key: &str,
    rules: Vec<String>,
    keys: &mut HashSet<String>,
    placed: &mut HashSet<(String, String, usize, String)>,
    added: &mut Vec<Finding>,
) {
    let group_len = rules.len();
    let pick = rules
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            !placed.contains(&(
                host.repo.clone(),
                host.path.clone(),
                host.line,
                r.to_ascii_uppercase(),
            ))
        })
        .max_by_key(|(i, r)| {
            let as_rule = Finding {
                rule_id: (*r).clone(),
                ..host.clone()
            };
            crate::ai_audit::primary_rank(&as_rule, group_len, *i)
        })
        .map(|(i, _)| i);
    let Some(pick) = pick else {
        return;
    };
    let mut rules = rules;
    let rule = rules.remove(pick);
    let own_key =
        camerata_api_types::site_key::site_key(&host.repo, &host.path, &rule, &host.snippet, 0);
    let key = unfolded_key(host_key, &rule, &own_key, host.line, keys);
    placed.insert((
        host.repo.clone(),
        host.path.clone(),
        host.line,
        rule.to_ascii_uppercase(),
    ));
    let mut note = format!(
        "Promoted from {} at {}:{} in {} (problem {}): that rule was ruled out, the problem is \
         still open.",
        host.rule_id,
        host.path,
        host.line,
        host.repo,
        super::site_id(host_key)
    );
    if host.snippet.is_empty() {
        note.push_str(" The host held no snippet for this place.");
    }
    let preview_tool = crate::scan_tools::tool_for_rule_id(&rule).map(str::to_string);
    let captures = captures_of(note, preview_tool.as_deref(), shown_code(host));
    added.push(Finding {
        repo: host.repo.clone(),
        path: host.path.clone(),
        line: host.line,
        preview_tool,
        rule_id: rule,
        also_matches: rules,
        severity: host.severity.clone(),
        snippet: host.snippet.clone(),
        detail: host.detail.clone(),
        fix_specific: host.fix_specific.clone(),
        effort: host.effort.clone(),
        in_test: host.in_test,
        status: "active".to_string(),
        needs_review: true,
        located: host.located,
        kind: host.kind.clone().or(Some(FindingKind::Defect)),
        site_key: key,
        captures,
        ..Finding::default()
    });
}

/// The captures of an added row: where it came from, and on a row of a tool's rule the code of its
/// line. Such a row shows that code and never its snippet, which on a row the tool itself wrote is
/// the tool's message ([`crate::scan_tools::code_line`]).
fn captures_of(note: String, preview_tool: Option<&str>, code: &str) -> BTreeMap<String, String> {
    let mut captures = BTreeMap::from([(UNFOLDED_FROM_CAPTURE.to_string(), note)]);
    if is_outside_tool(preview_tool) && !code.trim().is_empty() {
        captures.insert(CODE_LINE_CAPTURE.to_string(), code.to_string());
    }
    captures
}

fn row_for(host: &Finding, host_key: &str, c: Carried, key: String) -> Finding {
    let detail = if c.headline.trim().is_empty() {
        UNFOLD_CLIENT_NOTE.to_string()
    } else {
        format!(
            "{}{}{UNFOLD_CLIENT_NOTE}",
            c.headline.trim(),
            crate::ai_audit::HEADLINE_SEP
        )
    };
    let mut note = format!(
        "Grouped with {} at {}:{} in {} (problem {}), which was ruled out.",
        host.rule_id,
        host.path,
        host.line,
        host.repo,
        super::site_id(host_key)
    );
    if c.snippet.is_empty() {
        note.push_str(" The host held no snippet for this place.");
    }
    let preview_tool = crate::scan_tools::tool_for_rule_id(&c.rule_id).map(str::to_string);
    let captures = captures_of(note, preview_tool.as_deref(), &c.code);
    Finding {
        repo: c.repo,
        path: c.path,
        line: c.line,
        rule_id: c.rule_id,
        severity: higher_severity(&c.severity, &host.severity),
        snippet: c.snippet,
        detail,
        status: "active".to_string(),
        needs_review: true,
        // The source is the place's own, not the host's: a merged place records none, so it is
        // read from the carried rule id (a tool's rule keeps its tool, a native rule has none,
        // whatever tool the host came from). No confidence is set that would relabel it; the
        // hold is `needs_review`.
        preview_tool,
        located: !c.consequence,
        kind: Some(FindingKind::Defect),
        site_key: key,
        captures,
        ..Finding::default()
    }
}

/// The more severe of two severities (an empty one counts for nothing). The exporters then apply
/// the carried rule's own bounds.
fn higher_severity(own: &str, host: &str) -> String {
    use camerata_rules::severity_bounds::{normalize_severity, severity_rank};
    if own.trim().is_empty() {
        return host.to_string();
    }
    if host.trim().is_empty() {
        return own.to_string();
    }
    if severity_rank(&normalize_severity(own)) < severity_rank(&normalize_severity(host)) {
        own.to_string()
    } else {
        host.to_string()
    }
}

#[cfg(test)]
mod scope_tests;

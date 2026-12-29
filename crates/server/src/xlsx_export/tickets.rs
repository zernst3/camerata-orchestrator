//! `csv/tickets.csv`: one ticket per Task (#690; design 3B item 4, D16, item #1), a file a client
//! can import into Jira, Linear or GitHub Issues. A Task is one thing a developer needs to do and
//! covers one or more Fixes ([`super::tasks`]): the dependency upgrades of a repository are one
//! ticket that lists every upgrade. A Task of one Fix is the ticket of that Fix: a Fix is one
//! change, so one committed secret flagged by six rules is one ticket that lists every rule and
//! its citation.
//!
//! Generic columns, one row per Task with something left to fix. A false positive or an
//! ignored place is on no ticket. Every Fix of the Fix plan is on exactly one ticket, named in the
//! Fix ids column. The places a ticket names are listed inline up to [`INLINE_SITES`], then the
//! cell points at the All problems sheet filter that lists the rest.

use super::subgroups::{plan_facts, FixFacts, RuleState};
use super::tasks::{tasks_of, TaskFacts};
use super::vocabulary as v;
use crate::report_export::ReviewedReport;

/// The archive path of the ticket file.
pub use camerata_api_types::package_paths::TICKETS_CSV;

/// The most places a ticket's Places cell lists before it points at the All problems sheet.
pub const INLINE_SITES: usize = 50;

/// The ticket file's columns, in order. Every column that names a concept takes its word from
/// the vocabulary, so a ticket says "Places" for the count, as the workbook does, "Place list"
/// for the places it names, "Task id" for the Task a ticket is and "Fix ids" for the Fixes the
/// Task addresses.
pub const TICKET_HEADERS: [&str; 9] = [
    "Title",
    "Description",
    "Priority",
    "Labels",
    "Estimate",
    v::H_TASK_ID,
    v::H_FIX_IDS,
    v::H_PLACES,
    v::H_PLACE_LIST,
];

fn priority_of(severity: &str) -> &'static str {
    match severity.to_ascii_lowercase().as_str() {
        "critical" => "Highest",
        "high" => "High",
        "medium" => "Medium",
        _ => "Low",
    }
}

/// `low` effort as the band the report states for a finding of that effort.
fn estimate_of(effort: &str, places: usize) -> String {
    if effort.is_empty() {
        return "not estimated this run".to_string();
    }
    let (_, band) = crate::report_export::effort_hours_bounds(Some(effort));
    if places > 1 {
        format!("{band} {}", v::PER_PLACE)
    } else {
        band
    }
}

fn label_part(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c.to_ascii_lowercase());
        } else {
            dash = true;
        }
    }
    out
}

/// Why a Fix waits for a decision, in the words of the rules that wait; empty when none says.
fn decision_why(g: &FixFacts) -> String {
    let mut why: Vec<&str> = Vec::new();
    for r in &g.rules {
        if r.state == RuleState::Open && !r.waiting.is_empty() && !why.contains(&r.waiting.as_str())
        {
            why.push(&r.waiting);
        }
    }
    why.join("; ")
}

/// A line of the rules a ticket closes: the rule, then each of its sources as a sentence of its own.
/// One run-on sentence would put the words of one source beside the framework another source
/// names ("pass only the fields it uses" beside OWASP), which reads as a claim the ticket never
/// makes.
fn closes_line(rule: &str, citation: &str) -> String {
    let mut line = format!("- {}", rule.trim_end_matches('.'));
    for source in citation
        .split("; ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        line.push_str(". ");
        line.push_str(source.trim_end_matches('.'));
    }
    line.push('.');
    line
}

/// The ticket of a Task of one Fix: the Fix's own ticket.
fn ticket_row(g: &FixFacts) -> [String; 9] {
    let title = super::tasks::one_fix_title(g);
    let mut description = Vec::new();
    // A Fix that waits for a decision is on the plan, and its ticket says so first, so it does not
    // import into a tracker as ordinary work (#626).
    if g.class == crate::review_tree::FixClass::NeedsDecision {
        description.push(v::needs_a_decision_line(&decision_why(g)));
    }
    // What to check comes before what to do.
    description.extend(crate::report_export::checks::ticket_paragraphs(
        &g.checks.iter().collect::<Vec<_>>(),
        &g.to_do_places,
        false,
    ));
    // The reviewer's summary is not here: a ticket carries the two reasons written for the client.
    if !g.why_business.is_empty() {
        description.push(format!("{}: {}", v::H_WHY_BUSINESS, g.why_business));
    }
    if !g.why_technical.is_empty() {
        description.push(format!("{}: {}", v::H_WHY_TECHNICAL, g.why_technical));
    }
    if !g.cause.is_empty() {
        description.push(format!("Why these places belong together: {}", g.cause));
    }
    // Every rule the ticket closes, with its citation: nothing a Fix satisfies is left out.
    let closes: Vec<String> = g
        .rules
        .iter()
        .map(|r| {
            // A rule the corpus lacks already carries its id beside its name.
            let mut line = r.line(g.to_do_places.len());
            if r.known {
                line.push_str(&format!(" ({})", r.rule_id));
            }
            closes_line(&line, &r.citation)
        })
        .collect();
    description.push(format!("{}\n{}", v::TICKET_CLOSES, closes.join("\n")));
    if !g.fix.is_empty() {
        description.push(format!("Fix: {}", g.fix));
    }
    if !g.worked_example.is_empty() {
        description.push(format!("{}: {}", v::H_EXAMPLE, g.worked_example));
    }
    if !g.compared_with.is_empty() {
        description.push(compared_lines(g, ""));
    }
    if !g.repo.is_empty() {
        description.push(v::repository_line(&g.repo));
    }
    if !g.siblings.is_empty() {
        description.push(format!(
            "{}: {}",
            v::H_SAME_CHANGE_IN,
            g.siblings.join("; ")
        ));
    }
    description.push(v::ticket_covers_line(
        g.is_dependency,
        g.covers_advisories,
        g.to_do_places.len(),
    ));
    description.push(format!(
        "{}, listed as rows below and on the {} sheet (filter {} = {}).",
        v::places_count(g.to_do_places.len()),
        v::ALL_PROBLEMS,
        v::H_FIX_ID,
        g.id
    ));
    let mut labels = vec!["camerata".to_string()];
    for rule in &g.rules {
        let part = label_part(&rule.rule_id);
        if !part.is_empty() && !labels.contains(&part) {
            labels.push(part);
        }
    }
    for area in g.category.split(", ") {
        let category = label_part(area);
        if !category.is_empty() && !labels.contains(&category) {
            labels.push(category);
        }
    }
    // The list itself, so it is as long as Places says.
    let mut sites = place_lines(&g.to_do_places, false);
    if g.to_do_places.len() > INLINE_SITES {
        sites.push_str(&format!(
            "\nand {} more places, see the {} sheet, filter {} = {}",
            g.to_do_places.len() - INLINE_SITES,
            v::ALL_PROBLEMS,
            v::H_FIX_ID,
            g.id
        ));
    }
    [
        title,
        description.join("\n\n"),
        priority_of(&g.severity).to_string(),
        labels.join(","),
        estimate_of(&g.effort, g.to_do_places.len()),
        g.id.clone(),
        g.id.clone(),
        g.to_do_places.len().to_string(),
        sites,
    ]
}

/// The other places the Fix's places were compared with (#1776), one per line.
fn compared_lines(g: &FixFacts, indent: &str) -> String {
    let lines: Vec<String> = g
        .compared_with
        .iter()
        .map(|c| format!("{indent}{}", c.text()))
        .collect();
    lines.join("\n")
}

/// The first places of a list, one per line.
fn place_lines(places: &[crate::onboard::SitePlace], with_repo: bool) -> String {
    let shown: Vec<String> = places
        .iter()
        .take(INLINE_SITES)
        .map(|at| super::subgroups::place_label(at, with_repo))
        .collect();
    shown.join("\n")
}

/// The Estimate of a ticket of several Fixes: the true total. Each Fix that has an estimate counts
/// its per-place band once for every place of it, and the total is stated for those places and
/// Fixes, with the Fixes that have no estimate counted apart.
fn total_estimate(fixes: &[&FixFacts]) -> String {
    let (mut low, mut high, mut estimated, mut places) = (0u32, 0u32, 0, Vec::new());
    for g in fixes {
        if let (Some((lo, hi)), _) = crate::report_export::effort_hours_bounds(Some(&g.effort)) {
            let n = g.to_do_places.len().max(1);
            low += lo * n as u32;
            high += hi * n as u32;
            places.extend(g.to_do_places.iter().cloned());
            estimated += 1;
        }
    }
    v::task_estimate(
        (estimated > 0).then_some((low, high)),
        crate::review_tree::distinct_places(places).len(),
        estimated,
        fixes.len() - estimated,
    )
}

/// The ticket of a Task of several Fixes: what to do once, then every Fix it covers with its
/// rules, so nothing a Fix says is lost by putting it on a shared ticket.
fn task_ticket_row(task: &TaskFacts, plan: &[&FixFacts]) -> [String; 9] {
    let fixes: Vec<&FixFacts> = task.fixes.iter().map(|i| plan[*i]).collect();
    let several_repos = task.repos.len() > 1;
    let mut description = Vec::new();
    // A Fix that waits for a decision says so first, with its reason, as its own ticket would: the
    // Task never imports into a tracker as work to start (#626).
    for g in fixes
        .iter()
        .filter(|g| g.class == crate::review_tree::FixClass::NeedsDecision)
    {
        description.push(v::needs_a_decision_fix_line(
            &g.label,
            &g.id,
            &decision_why(g),
        ));
    }
    let checks: Vec<_> = fixes.iter().flat_map(|g| &g.checks).collect();
    description.extend(crate::report_export::checks::ticket_paragraphs(
        &checks,
        &task.places,
        several_repos,
    ));
    if !task.what_to_do.is_empty() {
        description.push(format!("{}: {}", v::H_WHAT_TO_DO, task.what_to_do));
    }
    let mut shown_why: std::collections::BTreeSet<(&str, String)> = Default::default();
    let listed: Vec<String> = fixes
        .iter()
        .map(|g| {
            let repo = if several_repos {
                super::tasks::repo_of(g)
            } else {
                String::new()
            };
            let mut line = format!(
                "- {}, {}",
                v::task_fix_line(&repo, &g.label, &g.id, &g.severity, g.to_do_places.len()),
                v::fix_class_label(g.class)
            );
            // The Fix's own instruction, under the Fix: it is this Fix's, not the Task's.
            if !g.fix.is_empty() && g.fix != task.what_to_do {
                line.push_str(&format!("\n  {}: {}", v::H_WHAT_TO_DO, g.fix));
            }
            // The example from the client's own code, as the Fix's own ticket gives it.
            if !g.worked_example.is_empty() {
                line.push_str(&format!("\n  {}: {}", v::H_EXAMPLE, g.worked_example));
            }
            if !g.compared_with.is_empty() {
                line.push_str(&format!("\n{}", compared_lines(g, "  ")));
            }
            // Why it matters, as the Fix's own ticket says it, once for each distinct text.
            for (head, text) in [
                (v::H_WHY_BUSINESS, &g.why_business),
                (v::H_WHY_TECHNICAL, &g.why_technical),
            ] {
                if !text.is_empty() && shown_why.insert((head, text.clone())) {
                    line.push_str(&format!("\n  {head}: {text}"));
                }
            }
            line
        })
        .collect();
    description.push(format!("{}\n{}", v::task_covers_line(), listed.join("\n")));
    // Every rule the ticket closes, once, with its citation.
    let mut closes: Vec<String> = Vec::new();
    for g in &fixes {
        for r in &g.rules {
            let line = closes_line(&format!("{} ({})", r.title, r.rule_id), &r.citation);
            if !closes.contains(&line) {
                closes.push(line);
            }
        }
    }
    description.push(format!("{}\n{}", v::TICKET_CLOSES, closes.join("\n")));
    // Every repository the Task touches is named.
    for repo in task.repos.iter().filter(|r| !r.is_empty()) {
        description.push(v::repository_line(repo));
    }
    description.push(v::task_places_line(task.places.len()));
    let mut labels = vec!["camerata".to_string()];
    if let super::tasks::TaskKind::Lint { tool, .. } = &task.kind {
        labels.push(label_part(tool));
    }
    for g in &fixes {
        for area in g.category.split(", ") {
            let category = label_part(area);
            if !category.is_empty() && !labels.contains(&category) {
                labels.push(category);
            }
        }
    }
    let mut sites = place_lines(&task.places, several_repos);
    if task.places.len() > INLINE_SITES {
        sites.push_str(&format!(
            "\n{}",
            v::task_more_places(task.places.len() - INLINE_SITES)
        ));
    }
    [
        task.title.clone(),
        description.join("\n\n"),
        priority_of(&task.severity).to_string(),
        labels.join(","),
        total_estimate(&fixes),
        task.id.clone(),
        fixes
            .iter()
            .map(|g| g.id.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        task.places.len().to_string(),
        sites,
    ]
}

/// The bytes of `csv/tickets.csv` for `reviewed`.
pub fn tickets_csv(
    reviewed: &ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    chosen_options: &std::collections::HashMap<String, String>,
) -> anyhow::Result<Vec<u8>> {
    let (rows, deps) = super::partition_rows_for(reviewed, corpus, chosen_options, false);
    // The tickets are the Tasks of the plan: every Fix of the plan on exactly one ticket, in the
    // order of the plan.
    let groups = plan_facts(reviewed, &rows, &deps, corpus);
    let plan: Vec<&FixFacts> = groups.iter().collect();
    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    writer.write_record(TICKET_HEADERS)?;
    for task in tasks_of(&plan) {
        let row = if task.is_several() {
            task_ticket_row(&task, &plan)
        } else {
            // A Task of one Fix is that Fix's ticket, under the Task's own name and id when a
            // rule named it (the dependency upgrades of a repository with one upgrade).
            let mut row = ticket_row(plan[task.fixes[0]]);
            if !matches!(task.kind, super::tasks::TaskKind::OneFix { .. }) {
                row[0] = task.title.clone();
            }
            row[5] = task.id.clone();
            row
        };
        writer.write_record(crate::csv_cell::safe_record(row))?;
    }
    Ok(writer.into_inner()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_source_of_a_rule_is_a_sentence_of_its_own() {
        assert_eq!(
            closes_line(
                "Check input (ARCH-1)",
                "Zod docs, parse; OWASP Top 10, A05."
            ),
            "- Check input (ARCH-1). Zod docs, parse. OWASP Top 10, A05."
        );
        assert_eq!(closes_line("Check input.", ""), "- Check input.");
    }

    /// The lines of every rule of the library in one ticket hold no word the release gate refuses.
    /// The title of one source ("pass only the fields it uses") beside a framework another source
    /// names stopped the export of a real inspection on 2026-12-25.
    #[tokio::test]
    async fn no_ticket_of_library_rules_reads_like_a_certificate() {
        let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        let registry = camerata_rules::FrameworkRegistry::bundled().expect("the registry parses");
        let mut lines = Vec::new();
        for rule in corpus.iter() {
            let row = crate::onboard::Finding {
                rule_id: rule.id.0.clone(),
                ..Default::default()
            };
            let citation = crate::report_export::citation_for_finding(&row, Some(&corpus));
            lines.push(closes_line(
                &format!("{} ({})", rule.title, rule.id.0),
                &citation.label,
            ));
        }
        assert!(lines.len() > 200, "the library loaded: {}", lines.len());
        let ids: Vec<&str> = corpus.iter().map(|r| r.id.0.as_str()).collect();
        let ticket = lines.join("\n");
        let hits: Vec<String> =
            camerata_rules::framework_claim_hits_outside_rule_ids(&ticket, &registry, &ids)
                .into_iter()
                .map(|h| ticket[h.start..h.end].to_string())
                .collect();
        assert_eq!(hits, Vec::<String>::new());
    }
}

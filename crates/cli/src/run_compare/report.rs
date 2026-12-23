//! The result as text. What changes how the numbers read comes above them: a difference in the
//! tier that must be equal, a part that failed, answers taken from an earlier inspection.

use std::fmt::Write as _;

use crate::arch_proof::counted;

use super::baseline::{Baseline, ByName, Counted, Named};
use super::differ::{CountRow, PairComparison, Place, Presence, Shared};
use super::{Comparison, RunFacts};

/// A rule, or that a problem has none.
fn rule(id: &str) -> &str {
    if id.is_empty() {
        "(no rule)"
    } else {
        id
    }
}

/// The whole text of a comparison.
pub fn text(c: &Comparison) -> String {
    let mut out = String::new();
    deterministic(&mut out, c);
    out.push_str("Runs\n");
    for run in &c.runs {
        facts(&mut out, run);
    }
    above_the_numbers(&mut out, &c.runs);
    for pair in &c.pairs {
        pair_text(&mut out, pair);
    }
    if !c.presence.is_empty() {
        presence(&mut out, &c.presence, c.runs.len());
    }
    if let Some(b) = &c.baseline {
        baseline(&mut out, b);
    }
    out
}

/// What the first lines of the result are about. Said with either result, because "equal" alone
/// would promise more than was compared.
const DETERMINISTIC_SCOPE: &str = "Compared are the problems Camerata's own automatic checks \
    report: rule, file, line and quoted code. Not compared here: their severity, and what other \
    tools, the copied code rules and the vulnerability data report.";

/// Said first when the deterministic tier differs: between two runs of one build it is a fault in
/// Camerata, not a difference between two answers.
fn deterministic(out: &mut String, c: &Comparison) {
    if c.deterministic_equal {
        let _ = writeln!(
            out,
            "The deterministic tier is the same in all runs. {DETERMINISTIC_SCOPE}\n"
        );
        return;
    }
    let _ = writeln!(
        out,
        "THE DETERMINISTIC TIER DIFFERS: {}. {DETERMINISTIC_SCOPE}",
        counted(
            c.deterministic_differences.len(),
            "problem is in one run only",
            "problems are in one run only"
        )
    );
    if c.deterministic_differences.iter().any(|d| d.one_build) {
        out.push_str(
            "Between two runs of one build it must be the same, because no model takes part in it: \
             that is a bug in Camerata.\n",
        );
    }
    if c.deterministic_differences.iter().any(|d| !d.one_build) {
        out.push_str(
            "Between two builds, or builds that are not known, the difference can come from a \
             change of the checks.\n",
        );
    }
    for d in &c.deterministic_differences {
        let _ = writeln!(
            out,
            "  in run {}, not in run {}{}: {}",
            d.in_run,
            d.not_in_run,
            if d.one_build {
                ""
            } else {
                " (two builds, or one not known)"
            },
            line(&d.place)
        );
    }
    out.push('\n');
}

fn facts(out: &mut String, run: &RunFacts) {
    let _ = writeln!(out, "  run {}: {} ({})", run.run, run.run_id, run.given);
    let _ = writeln!(
        out,
        "    started {}, backend {}, build {}",
        run.started.as_deref().unwrap_or("at an unknown time"),
        run.backend,
        run.build
    );
    let _ = writeln!(out, "    {}", run.models.join(", "));
    if run.run > 1 {
        let _ = if run.other_settings.is_empty() {
            writeln!(out, "    the settings of run 1")
        } else {
            writeln!(
                out,
                "    other settings than run 1: {}",
                run.other_settings.join(", ")
            )
        };
    }
    let _ = writeln!(
        out,
        "    {}, {} not compared (conventions and rules not assessed)",
        counted(run.problems, "problem", "problems"),
        counted(run.other_rows, "other row", "other rows")
    );
}

/// What makes two runs differ, or agree, for another reason than the model's answers.
fn above_the_numbers(out: &mut String, runs: &[RunFacts]) {
    let mut notes = Vec::new();
    for run in runs {
        for part in &run.failed_parts {
            notes.push(format!("run {}: {part}", run.run));
        }
        if !run.not_assessed.is_empty() {
            notes.push(format!(
                "run {}: not assessed: {}",
                run.run,
                run.not_assessed.join(", ")
            ));
        }
        if run.files_reused > 0 {
            notes.push(format!(
                "run {}: the problems of {} come from an earlier inspection, not from an answer in \
                 this run. Start a run with `--full` to compare answers",
                run.run,
                counted(run.files_reused, "file", "files")
            ));
        }
    }
    if notes.is_empty() {
        return;
    }
    out.push_str(
        "\nRead this before the numbers: what a run did not read is no difference between answers\n",
    );
    for note in notes {
        let _ = writeln!(out, "  {note}");
    }
}

fn pair_text(out: &mut String, p: &PairComparison) {
    let c = &p.counts;
    let _ = writeln!(out, "\nRun {} and run {}", p.first, p.second);
    let _ = writeln!(
        out,
        "  same {}, same but moved {}, only in run {}: {}, only in run {}: {}",
        c.same, c.moved, p.first, c.only_first, p.second, c.only_second
    );
    let _ = writeln!(
        out,
        "  of the shared ones: severity differs {}, held for review differs {}",
        c.severity_differs, c.held_differs
    );
    let _ = writeln!(
        out,
        "  same place, other rule {} (also counted as only in one run)",
        p.same_place_other_rule.len()
    );
    for (run, other, unread) in [
        (p.first, p.second, p.only_first_not_read_in_second),
        (p.second, p.first, p.only_second_not_read_in_first),
    ] {
        if unread > 0 {
            let _ = writeln!(
                out,
                "  of those only in run {run}, {unread} in files a failed part of run {other} did \
                 not read"
            );
        }
    }
    table(out, "by severity", &p.by_severity, p);
    table(out, "by tier", &p.by_tier, p);
    table(out, "by rule", &p.by_rule, p);
    places(out, &format!("only in run {}", p.first), &p.only_first);
    places(out, &format!("only in run {}", p.second), &p.only_second);
    shared(out, "same place, other rule", &p.same_place_other_rule);
    shared(out, "same but moved", &p.moved);
    shared(out, "severity differs", &p.severity_differs);
    if !p.held_differs.is_empty() {
        out.push_str("  held for review in one run only\n");
        for h in &p.held_differs {
            let _ = writeln!(out, "    held in run {}: {}", h.held_in, line(&h.first));
        }
    }
}

fn table(out: &mut String, title: &str, rows: &[CountRow], p: &PairComparison) {
    if rows.is_empty() {
        return;
    }
    let width = rows
        .iter()
        .map(|r| rule(&r.key).len())
        .chain([title.len()])
        .max()
        .unwrap_or(0);
    let (only_first, only_second) = (format!("only {}", p.first), format!("only {}", p.second));
    let _ = writeln!(
        out,
        "  {title:width$}  {:>5} {:>6} {only_first:>7} {only_second:>7} {:>9} {:>5}",
        "same", "moved", "severity", "held"
    );
    for r in rows {
        let c = &r.counts;
        let _ = writeln!(
            out,
            "  {:width$}  {:>5} {:>6} {:>7} {:>7} {:>9} {:>5}",
            rule(&r.key),
            c.same,
            c.moved,
            c.only_first,
            c.only_second,
            c.severity_differs,
            c.held_differs
        );
    }
}

fn places(out: &mut String, title: &str, rows: &[Place]) {
    if rows.is_empty() {
        return;
    }
    let _ = writeln!(out, "  {title}");
    for place in rows {
        let _ = writeln!(out, "    {}", line(place));
    }
}

fn shared(out: &mut String, title: &str, rows: &[Shared]) {
    if rows.is_empty() {
        return;
    }
    let _ = writeln!(out, "  {title}");
    for s in rows {
        let _ = writeln!(out, "    {} | {}", line(&s.first), line(&s.second));
    }
}

fn presence(out: &mut String, rows: &[Presence], runs: usize) {
    out.push_str("\nIn how many runs each problem was found\n");
    for n in (1..=runs).rev() {
        let count = rows.iter().filter(|p| p.found_in.len() == n).count();
        let _ = writeln!(out, "  in {n} of {runs}: {count}");
    }
    for p in rows.iter().filter(|p| p.found_in.len() < runs) {
        let found: Vec<String> = p.found_in.iter().map(usize::to_string).collect();
        let _ = writeln!(
            out,
            "    {} of {runs} (run {}): {}",
            p.found_in.len(),
            found.join(", "),
            line(&p.place)
        );
    }
}

/// `1, 2 and 3`.
fn numbers(runs: &[usize]) -> String {
    let words: Vec<String> = runs.iter().map(usize::to_string).collect();
    match words.split_last() {
        Some((last, before)) if !before.is_empty() => format!("{} and {last}", before.join(", ")),
        _ => words.join(""),
    }
}

fn baseline(out: &mut String, b: &Baseline) {
    let labels: Vec<[String; 2]> = b
        .rows
        .iter()
        .map(|r| {
            let name = if r.in_baseline { " (baseline)" } else { "" };
            [format!("{}{name}", r.run), numbers(&r.others)]
        })
        .collect();
    let width = labels.iter().map(|l| l[1].len()).max().unwrap_or(0).max(7);
    let _ = writeln!(
        out,
        "\nEvery run beside runs of the baseline\n  {:14}{:width$}  {:51}all severities",
        "", "", "critical and high"
    );
    let head = "reports  shared  lacks   side  holds    any  only it";
    let _ = writeln!(out, "  {:14}{:width$}  {head}  {head}", "run", "against");
    for (r, [run, others]) in b.rows.iter().zip(&labels) {
        let _ = writeln!(
            out,
            "  {run:14}{others:width$}  {}  {}",
            cells(&r.critical_and_high),
            cells(&r.all_severities)
        );
    }
    let _ = match b.rows.first().map_or(0, |r| r.others.len()) {
        1 => writeln!(
            out,
            "  Every row is measured against one run of the baseline: a baseline run against the \
             other one, a further run against each of the two."
        ),
        n => writeln!(
            out,
            "  Every row is measured against {n} runs of the baseline: a baseline run against all \
             the others, a further run against each group that leaves one out."
        ),
    };
    out.push_str(
        "  reports: the problems the run reports. shared: the problems all the runs it is measured \
         against report; the next four count of these.\n  lacks: not in the run. side: all of them \
         rate it critical or high and the run lower, or the reverse. holds: held for review by the \
         run. any: at least one of the three, counted once.\n  only it: the run reports it and \
         none of them does.\n  critical and high: under reports \
         and only it those the run rates so, under the others those at least one of the runs it is \
         measured against rates so.\n",
    );
    out.push_str(
        "\nCritical and high problems by name: rated so by at least one other run of the baseline, \
         and lacked, rated lower or held by the run. A further run is listed against the whole \
         baseline, so compare numbers in the table and not the lengths of the lists\n",
    );
    for list in &b.by_name {
        by_name(out, list);
    }
    let _ = writeln!(out, "\n{}", b.note);
}

fn cells(c: &Counted) -> String {
    format!(
        "{:>7}  {:>6}  {:>5}  {:>5}  {:>5}  {:>5}  {:>7}",
        c.reports, c.others_have, c.lacks, c.other_side, c.holds, c.any_of_the_three, c.only_it
    )
}

fn by_name(out: &mut String, r: &ByName) {
    let _ = writeln!(
        out,
        "  run {}, beside {} {}: {}",
        r.run,
        if r.others.len() == 1 { "run" } else { "runs" },
        numbers(&r.others),
        r.problems.len()
    );
    for n in &r.problems {
        let _ = writeln!(
            out,
            "    {}: {} (in {} {}{})",
            what(n),
            line(&n.place),
            if n.reported_by.len() == 1 {
                "run"
            } else {
                "runs"
            },
            numbers(&n.reported_by),
            if n.reported_by.len() < r.others.len() {
                " only"
            } else {
                ""
            }
        );
    }
}

/// What the run does with the problem.
fn what(n: &Named) -> String {
    match (&n.rates_lower, n.holds) {
        (Some(severity), true) => format!("rates it {severity} and holds it"),
        (Some(severity), false) => format!("rates it {severity}"),
        (None, true) => "holds it".to_string(),
        (None, false) => "lacks it".to_string(),
    }
}

fn line(p: &Place) -> String {
    let counted = p
        .counted_under
        .as_ref()
        .map(|rule| format!(" (counted under {rule})"))
        .unwrap_or_default();
    format!(
        "{}/{}:{} {}{counted} [{}, {}]",
        p.repo,
        p.path,
        p.line,
        rule(&p.rule),
        p.severity,
        p.tier
    )
}

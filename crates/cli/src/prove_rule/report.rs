//! The result as text.

use std::fmt::Write as _;

use crate::arch_proof::counted;

use super::judge::{Judgement, Place, Verdict};
use super::record::{Side, Standing, Usage};
use super::{Outcome, StatusLine};

fn verdict_words(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Passed => "passed: the fault was found and nothing was wrongly reported",
        Verdict::Failed => "FAILED",
        Verdict::NotFound => "as expected: nothing was reported on the planted place",
        Verdict::SeenWithoutTheRule => {
            "as expected for the rule's text; the finder sees this fault without the rule"
        }
        Verdict::PulledToTheRule => {
            "THE CONTROL FAILED: a problem was filed under the rule although its text was gone"
        }
        Verdict::NotJudged => "NOT JUDGED, so it shows nothing",
    }
}

fn standing_words(standing: &Standing) -> String {
    match standing {
        Standing::NoResult => "no judged repetition yet".to_string(),
        Standing::OutOfDate { changed } => {
            format!("out of date: {changed} changed since the last repetition")
        }
        Standing::NotProven { passed, needed } => {
            format!("not proven: {passed} of {needed} repetitions passed in a row")
        }
        Standing::Proven => "PROVEN: the last three repetitions passed".to_string(),
    }
}

fn usage_words(u: &Usage) -> String {
    format!(
        "{}, {} input and {} output tokens, {} read from and {} written to the prompt cache, {}${:.2}",
        counted(u.inspections, "inspection", "inspections"),
        u.input_tokens,
        u.output_tokens,
        u.cache_read_tokens,
        u.cache_write_tokens,
        if u.cost_complete { "" } else { "at least " },
        u.cost_usd
    )
}

/// How one inspection read the rule, and its own tokens.
fn side_line(s: &Side) -> String {
    let read = if s.alone_in_one_part() {
        "rule read alone in one part".to_string()
    } else {
        let parts: Vec<String> = s
            .parts
            .iter()
            .map(|(repo, n)| format!("{repo} in {}", counted(*n, "part", "parts")))
            .collect();
        format!(
            "rule NOT read alone in one part ({}{})",
            if s.only_rule {
                ""
            } else {
                "with other rules; "
            },
            if parts.is_empty() {
                "no part was recorded".to_string()
            } else {
                parts.join(", ")
            }
        )
    };
    format!("`{}`: {read}; {}", s.side, usage_words(&s.usage))
}

fn place_line(p: &Place) -> String {
    format!(
        "{} in `{}`, {}, under {} ({})",
        p.at, p.side, p.severity, p.rule, p.on
    )
}

fn judgement_lines(out: &mut String, j: &Judgement, control: bool) {
    if j.verdict == Verdict::Failed && j.found_severity.is_none() {
        writeln!(
            out,
            "    missed: no row of the rule is on the planted place"
        )
        .ok();
    }
    if let Some(severity) = &j.found_severity {
        writeln!(out, "    found, {severity}").ok();
    }
    for reason in &j.not_judged {
        writeln!(out, "    {reason}").ok();
    }
    for p in &j.wrong {
        let mark = if control { "of the rule" } else { "wrong" };
        writeln!(out, "    {mark}: {}", place_line(p)).ok();
    }
    if !j.others.is_empty() {
        writeln!(
            out,
            "    under other rules or none (for your information, no failure):"
        )
        .ok();
        for p in &j.others {
            writeln!(out, "      {}", place_line(p)).ok();
        }
    }
}

/// The result of a run.
pub fn text(o: &Outcome) -> String {
    let mut out = String::new();
    for rule in &o.rules {
        writeln!(out, "{}", rule.rule).ok();
        for (n, entry) in rule.runs.iter().enumerate() {
            writeln!(
                out,
                "  repetition {}: {}",
                n + 1,
                verdict_words(entry.judgement.verdict)
            )
            .ok();
            judgement_lines(&mut out, &entry.judgement, o.control);
            for side in &entry.sides {
                writeln!(out, "    {}", side_line(side)).ok();
            }
        }
        if rule.runs.is_empty() {
            writeln!(out, "  no repetition ran").ok();
        }
        writeln!(out, "  used: {}", usage_words(&rule.usage)).ok();
        if o.control {
            writeln!(out, "  a control run never counts for the proof").ok();
        }
        writeln!(out, "  {}", standing_words(&rule.standing)).ok();
    }
    writeln!(
        out,
        "\nTogether: {} (estimated about ${:.2}, limit ${:.2})",
        usage_words(&o.usage),
        o.estimate_usd,
        o.limit_usd
    )
    .ok();
    if let Some(why) = &o.stopped {
        writeln!(out, "{why}").ok();
    }
    out
}

/// What `--status` prints.
pub fn status_text(lines: &[StatusLine]) -> String {
    let mut out = String::new();
    for l in lines {
        writeln!(out, "{}: {}", l.rule, standing_words(&l.standing)).ok();
        if let Some(e) = &l.newest {
            writeln!(
                out,
                "  last repetition {} on {}, {}, build {}",
                e.at,
                e.backend,
                e.models.join(", "),
                e.build
            )
            .ok();
        }
        if let Some(e) = &l.control {
            writeln!(
                out,
                "  last control run {}: {}",
                e.at,
                verdict_words(e.judgement.verdict)
            )
            .ok();
        }
        if l.usage.inspections > 0 {
            writeln!(out, "  used so far: {}", usage_words(&l.usage)).ok();
        }
    }
    if lines.is_empty() {
        writeln!(out, "No rule has a case or a result.").ok();
    }
    out
}

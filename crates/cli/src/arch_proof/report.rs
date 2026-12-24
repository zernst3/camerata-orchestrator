//! The compare's result, for a person and as JSON.
//!
//! The text names every miss and every wrong report with its run and its place, so a person can
//! open the file. It reads as plain words with no dashes: an owner may paste it into a note.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::{json, Value};

use super::judge::{Bar, RangeFrom, RuleVerdict, RunResult, Verdict, Wrong, WrongAt};
use super::key::ResolvedKey;

fn wrong_place(w: &Wrong) -> String {
    let at = match &w.at {
        WrongAt::Twin => "on the twin".to_string(),
        WrongAt::Trap(case) => format!("on the trap {case}"),
        WrongAt::Unplanted => "where nothing is planted".to_string(),
    };
    format!("{} {}:{} ({}) {at}", w.app, w.path, w.line, w.severity)
}

fn verdict_words(v: &Verdict) -> String {
    match v {
        Verdict::Passes => "passes the bar".to_string(),
        Verdict::Below(reasons) => format!("below the bar: {}", reasons.join("; ")),
        Verdict::NotEnoughRuns { judged, bar } => format!("not enough runs: {judged} of {bar}"),
        Verdict::NotInspected => "not inspected in these runs".to_string(),
    }
}

fn short_verdict(v: &Verdict) -> &'static str {
    match v {
        Verdict::Passes => "passes",
        Verdict::Below(_) => "below the bar",
        Verdict::NotEnoughRuns { .. } => "not enough runs",
        Verdict::NotInspected => "not inspected",
    }
}

fn range_from(from: RangeFrom) -> &'static str {
    match from {
        RangeFrom::Corpus => "from the rule library",
        RangeFrom::Story => "from the story",
    }
}

/// The apps of the keys that no run inspected together with their twins, by name.
fn not_inspected(verdicts: &[RuleVerdict]) -> BTreeSet<&str> {
    verdicts
        .iter()
        .flat_map(|v| v.not_inspected.iter().map(String::as_str))
        .collect()
}

/// What keeps the runs from covering every key: each app of `keys` that no run inspected together
/// with its twin, and each run that read only one of the two.
pub fn not_complete(runs: &[RunResult], keys: &[ResolvedKey]) -> Vec<String> {
    let mut out: Vec<String> = keys
        .iter()
        .filter(|k| runs.iter().all(|r| r.apps_not_in_run.contains(&k.app)))
        .map(|k| format!("no run inspected {} together with its twin", k.app))
        .collect();
    out.extend(runs.iter().flat_map(|r| {
        r.half_pairs
            .iter()
            .map(|(read, left_out)| format!("{} inspected {read} without {left_out}", r.run))
    }));
    out
}

/// How many rules pass the bar, and how many were judged at all.
fn passing(verdicts: &[RuleVerdict]) -> (usize, usize) {
    let count = |of: fn(&Verdict) -> bool| verdicts.iter().filter(|v| of(&v.verdict)).count();
    (
        count(|v| *v == Verdict::Passes),
        count(|v| *v != Verdict::NotInspected),
    )
}

/// The result as text: one block per rule with what was found, missed and wrongly reported, the
/// severity check and the verdict, then the rows outside the key and the apps not inspected.
pub fn text(runs: &[RunResult], verdicts: &[RuleVerdict], bar: usize) -> String {
    let bar = bar.max(1);
    let mut out = String::new();
    let names: Vec<&str> = runs.iter().map(|r| r.run.as_str()).collect();
    let _ = writeln!(
        out,
        "{}, bar {bar}: {}",
        super::runs(runs.len()),
        names.join(", ")
    );
    for v in verdicts {
        let _ = writeln!(out);
        if v.verdict == Verdict::NotInspected {
            let words = verdict_words(&v.verdict);
            let _ = writeln!(out, "{} (story {}): {words}", v.rule, v.story);
            continue;
        }
        let _ = writeln!(
            out,
            "{} (story {}), judged in {}: {}",
            v.rule,
            v.story,
            super::runs(v.runs_judged),
            verdict_words(&v.verdict)
        );
        for c in &v.cases {
            let _ = writeln!(
                out,
                "  {} found in {} of {} ({})",
                c.case,
                c.found,
                super::runs(c.runs),
                c.class.words()
            );
        }
        for (run, m) in &v.missed {
            match &m.filed_under {
                Some(f) => {
                    let _ = writeln!(
                        out,
                        "  found, filed under {}: {} in {run} at {}",
                        f.rule, m.case, f.at
                    );
                }
                None => {
                    let _ = writeln!(out, "  missed: {} in {run} at {} {}", m.case, m.app, m.at);
                }
            }
        }
        for (run, m) in &v.silent {
            let _ = writeln!(
                out,
                "  said nothing: {} in {run} at {} {}",
                m.case, m.app, m.at
            );
        }
        for (run, w) in &v.wrong {
            let _ = writeln!(out, "  wrongly reported: {run} at {}", wrong_place(w));
        }
        let repeated: usize = runs
            .iter()
            .flat_map(|r| &r.rules)
            .filter(|r| r.rule == v.rule && r.judged)
            .flat_map(|r| &r.found)
            .filter(|f| f.rows > 1)
            .count();
        if repeated > 0 {
            let _ = writeln!(
                out,
                "  told more than once: {}",
                super::counted(repeated, "case", "cases")
            );
        }
        for (run, at) in &v.not_assessed {
            let short = run.split(' ').next().unwrap_or(run);
            let _ = writeln!(
                out,
                "  not assessed: in {short} at {} {}, so {short} does not count for this rule",
                at.app, at.at
            );
        }
        if v.severity_checked > 0 {
            let _ = writeln!(
                out,
                "  severity in the range {} ({}): {} of {}",
                v.range.words(),
                range_from(v.range_from),
                v.severity_checked - v.severity_outside,
                v.severity_checked
            );
        }
    }
    let outside: Vec<String> = runs
        .iter()
        .filter(|r| !r.outside_the_key.is_empty())
        .map(|r| {
            let apps: Vec<String> = r
                .outside_the_key
                .iter()
                .map(|(app, n)| format!("{app} {n}"))
                .collect();
            format!("{}: {}", r.run, apps.join(", "))
        })
        .collect();
    let _ = writeln!(out);
    if !outside.is_empty() {
        let _ = writeln!(
            out,
            "rows of rules no key proves, not judged: {}",
            outside.join("; ")
        );
    }
    // A run of one app beside the keys of others is how the proof is run. A run that inspected no
    // app of any key together with its twin is a mistake, so it is named with each of them.
    for r in runs.iter().filter(|r| r.rules.iter().all(|x| !x.judged)) {
        for app in &r.apps_not_in_run {
            let _ = writeln!(out, "{} did not inspect both {app} and its twin", r.run);
        }
    }
    let unseen = not_inspected(verdicts);
    for app in &unseen {
        let _ = writeln!(
            out,
            "{app}: not inspected in these runs, so they prove nothing of its cases"
        );
    }
    let (passing, judged) = passing(verdicts);
    let _ = write!(out, "{passing} of {judged} rules pass the bar");
    if !unseen.is_empty() {
        let _ = write!(out, " in the apps inspected");
    }
    match verdicts.len() - judged {
        0 => {}
        1 => out.push_str(", 1 rule was not inspected"),
        n => {
            let _ = write!(out, ", {n} rules were not inspected");
        }
    }
    out.push('\n');
    out
}

/// The result as JSON, one entry per rule, for the private notes.
pub fn json(runs: &[RunResult], verdicts: &[RuleVerdict], bar: &Bar) -> Value {
    let mut rules = serde_json::Map::new();
    for v in verdicts {
        let cases: serde_json::Map<String, Value> = v
            .cases
            .iter()
            .map(|c| {
                (
                    c.case.clone(),
                    json!({ "found": c.found, "runs": c.runs, "class": c.class.words() }),
                )
            })
            .collect();
        let missed: Vec<Value> = v
            .missed
            .iter()
            .map(|(run, m)| {
                let mut one = json!({ "run": run, "case": m.case, "app": m.app, "at": m.at });
                if let Some(f) = &m.filed_under {
                    one["filed_under"] = json!(f.rule);
                    one["filed_at"] = json!(f.at);
                }
                one
            })
            .collect();
        let silent: Vec<Value> = v
            .silent
            .iter()
            .map(|(run, m)| json!({ "run": run, "case": m.case, "app": m.app, "at": m.at }))
            .collect();
        let wrong: Vec<Value> = v
            .wrong
            .iter()
            .map(|(run, w)| json!({ "run": run, "at": wrong_place(w) }))
            .collect();
        let not_assessed: Vec<Value> = v
            .not_assessed
            .iter()
            .map(|(run, at)| json!({ "run": run, "app": at.app, "at": at.at }))
            .collect();
        rules.insert(
            v.rule.clone(),
            json!({
                "story": v.story,
                "verdict": short_verdict(&v.verdict),
                "detail": verdict_words(&v.verdict),
                "runs_judged": v.runs_judged,
                "not_inspected": v.not_inspected,
                "cases": cases,
                "missed": missed,
                "said_nothing": silent,
                "wrong": wrong,
                "not_assessed": not_assessed,
                "severity_range": v.range.words(),
                "severity_range_from": range_from(v.range_from),
                "severity_in_range": v.severity_checked - v.severity_outside,
                "severity_checked": v.severity_checked,
            }),
        );
    }
    json!({
        "bar": bar.runs.max(1),
        "sealed_share": bar.sealed_share,
        "minor_share": bar.minor_share,
        "every_app": bar.every_app,
        "runs": runs.iter().map(|r| r.run.clone()).collect::<Vec<_>>(),
        "rules": rules,
        "passing": passing(verdicts).0,
        "not_inspected": not_inspected(verdicts),
    })
}

/// Whether every rule that was inspected passes the bar. A rule no run inspected is no pass and
/// the text names it; runs that inspected no rule at all do not pass.
pub fn all_pass(verdicts: &[RuleVerdict]) -> bool {
    let (passing, judged) = passing(verdicts);
    passing > 0 && passing == judged
}

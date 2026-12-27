//! The result as text.

use std::fmt::Write as _;

use crate::arch_proof::counted;

use super::judge::{FiledBy, Judgement, Place, Rated, Verdict, Words};
use super::record::{CaseResult, SeverityProof, Side, Standing, Usage};
use super::{CaseStatus, Outcome, StatusLine};

/// How the fault is rated against what the key accepts, when the key states it.
fn rating_words(j: &Judgement) -> Option<String> {
    let rating = j.rating?;
    let was = j.found_severity.as_deref().unwrap_or("without a severity");
    let word = |s: Option<crate::arch_proof::key::Severity>| s.map_or("", |s| s.word());
    Some(match rating.result {
        Rated::AsExpected => format!("rated {was}, as expected ({})", rating.accepted.words()),
        Rated::TooLow => format!(
            "rated {was}, at least {} expected{}",
            word(rating.accepted.lowest),
            j.shared_with
                .as_deref()
                .map_or(String::new(), |rule| format!(" (one row with {rule})"))
        ),
        Rated::TooSevere => format!(
            "rated {was}, too severe: at most {} expected",
            word(rating.accepted.highest)
        ),
        Rated::Unclear => format!(
            "its severity cannot be told: the engine made one row of it and of {}, at the highest \
             severity of them ({was})",
            j.shared_with.as_deref().unwrap_or("another rule")
        ),
    })
}

fn verdict_words(j: &Judgement) -> String {
    let words = match j.verdict {
        Verdict::Passed => "passed: the fault was found and nothing was wrongly reported",
        Verdict::Failed => "FAILED",
        Verdict::RatedTooLow | Verdict::RatedTooSevere => {
            return format!(
                "FAILED on the severity: found, but {}",
                rating_words(j).as_deref().unwrap_or("rated wrongly")
            )
        }
        Verdict::SeverityUnclear => {
            return format!(
                "NO PASS: found, but {}",
                rating_words(j)
                    .as_deref()
                    .unwrap_or("its severity cannot be told")
            )
        }
        Verdict::FoundButHeld => {
            return format!(
                "NO PASS: found, but held for review: {}",
                j.held.as_deref().unwrap_or("no reason was recorded")
            )
        }
        Verdict::NotFound => "as expected: nothing was reported on the planted place",
        Verdict::SeenWithoutTheRule => {
            "as expected for the rule's text; the finder sees this fault without the rule"
        }
        Verdict::PulledToTheRule => {
            "THE CONTROL FAILED: a problem was filed under the rule although its text was gone"
        }
        Verdict::NotJudged => "NOT JUDGED, so it shows nothing",
    };
    words.to_string()
}

fn filed_words(by: FiledBy) -> &'static str {
    match by {
        FiledBy::TheFinder => "filed under the rule by the finder",
        FiledBy::TheRuleFitJudge => {
            "named by the finder in its own words and assigned to the rule by the rule fit judge"
        }
        FiledBy::ItsName => {
            "named by the finder in its own words and matched to the rule by that name, no call"
        }
        FiledBy::AMergedRow => "filed under another rule, with a row of this rule merged into it",
    }
}

fn standing_words(standing: &Standing) -> String {
    match standing {
        Standing::NoResult => "no judged repetition yet".to_string(),
        Standing::OutOfDate { changed } => {
            format!("out of date: {changed} changed since the last repetition")
        }
        Standing::OtherSettings => {
            "not proven: its cases were not all tried with the same models, backend and efficiency \
             measures"
                .to_string()
        }
        Standing::NotProven { passed, needed } => {
            format!("not proven: {passed} of {needed} repetitions passed in a row")
        }
        Standing::Proven => "PROVEN: the last three repetitions passed".to_string(),
    }
}

fn severity_words(severity: SeverityProof) -> &'static str {
    match severity {
        SeverityProof::Proven => "severity: proven",
        SeverityProof::NotProven => "severity: not proven",
        SeverityProof::NoCase => {
            "severity: no such case (none says how severe a serious fault has to be rated)"
        }
    }
}

/// The addition to a line about results of another model than the one a run without a model flag
/// uses now; empty when it is the same one or nothing is counted.
fn other_model(c: &CaseResult, now: &[String]) -> String {
    let counted = matches!(c.standing, Standing::Proven | Standing::NotProven { .. });
    let kept = c.settings.as_ref().filter(|_| counted);
    let kept = kept.map(|s| s.models.as_slice()).unwrap_or(now);
    let not_in = |these: &[String], those: &[String]| {
        let left: Vec<&str> = these
            .iter()
            .filter(|m| !those.contains(m))
            .map(String::as_str)
            .collect();
        left.join(", ")
    };
    let (then, now) = (not_in(kept, now), not_in(now, kept));
    if then.is_empty() && now.is_empty() {
        return String::new();
    }
    format!(", by another model than the one set now ({then}; now {now})")
}

/// One of several cases: its name, the severity its key accepts and what its results say.
fn case_line(c: &CaseResult) -> String {
    let severity = match c.severity {
        SeverityProof::Proven => ", severity proven",
        SeverityProof::NotProven => ", severity not proven",
        SeverityProof::NoCase => "",
    };
    format!(
        "case {}, {} expected: {}{severity}",
        c.case,
        c.accepted.words(),
        standing_words(&c.standing)
    )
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

/// How much of a finding's words the text shows. The record holds them whole.
const TITLE_CHARS: usize = 160;
const EXPLANATION_CHARS: usize = 420;
const CODE_CHARS: usize = 160;
/// The width the words are wrapped at, without their indent.
const WORDS_WIDTH: usize = 92;

/// `text` on one line, cut between two words when it is longer than `max` characters.
fn shortened(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((end, _)) = line.char_indices().nth(max) else {
        return line;
    };
    let cut = &line[..end];
    let cut = cut.rfind(' ').map_or(cut, |space| &cut[..space]);
    format!("{cut} [...]")
}

/// `text` in lines of at most [`WORDS_WIDTH`] characters, the later ones two spaces further in.
fn wrapped(out: &mut String, text: &str) {
    let mut line = String::new();
    let mut indent = "      ";
    for word in text.split(' ') {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > WORDS_WIDTH {
            writeln!(out, "{indent}{line}").ok();
            line.clear();
            indent = "        ";
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    writeln!(out, "{indent}{line}").ok();
}

/// What the AI wrote in the finding at `p`, indented. `said` holds the words already printed (a
/// finding with several places is a line for each) and `reason` the hold that is already printed.
fn word_lines<'a>(out: &mut String, p: &'a Place, said: &mut Vec<&'a Words>, reason: Option<&str>) {
    let Some(words) = &p.words else {
        return;
    };
    if said.contains(&words) {
        wrapped(out, "the same words as above");
        return;
    }
    said.push(words);
    if let Some(rule) = &words.written_for {
        let whose = format!(
            "these are the words of {rule}; the engine kept only the place of this rule's row"
        );
        wrapped(out, &whose);
    }
    let parts = [
        ("title", words.title.as_str(), TITLE_CHARS),
        ("explanation", &words.explanation, EXPLANATION_CHARS),
        (
            "quoted code",
            words.code.as_deref().unwrap_or_default(),
            CODE_CHARS,
        ),
    ];
    for (name, text, max) in parts {
        if !text.trim().is_empty() {
            wrapped(out, &format!("{name}: {}", shortened(text, max)));
        }
    }
    if let Some(own) = words.ai_severity.as_ref().filter(|own| **own != p.severity) {
        wrapped(out, &format!("the AI itself rated it {own}"));
    }
    if let Some(why) = words.held.as_deref().filter(|why| Some(*why) != reason) {
        wrapped(out, &format!("held for review: {why}"));
    }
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
        let filed = j.filed_by.map(filed_words).unwrap_or("not recorded how");
        let own = match &j.ai_severity {
            Some(own) if own != severity => format!(" (the AI itself rated it {own})"),
            _ => String::new(),
        };
        writeln!(out, "    found, {severity}{own}, {filed}").ok();
    }
    let said_already = matches!(
        j.verdict,
        Verdict::RatedTooLow | Verdict::RatedTooSevere | Verdict::SeverityUnclear
    );
    if let (Some(words), false) = (rating_words(j), said_already) {
        writeln!(out, "    severity: {words}").ok();
    }
    if let (Some(why), false) = (&j.held, j.verdict == Verdict::FoundButHeld) {
        writeln!(out, "    held for review: {why}").ok();
    }
    for reason in &j.not_judged {
        writeln!(out, "    {reason}").ok();
    }
    let mut said = Vec::new();
    // In a control run a row on the planted place is what the control failed on.
    let is_held = |p: &Place| p.words.as_ref().is_some_and(|w| w.held.is_some());
    for p in j.found.iter().filter(|p| control || is_held(p)) {
        let mark = if control { "of the rule" } else { "held" };
        writeln!(out, "    {mark}: {}", place_line(p)).ok();
        word_lines(out, p, &mut said, j.held.as_deref());
    }
    for p in &j.also_at {
        writeln!(out, "    also at: {}", place_line(p)).ok();
        word_lines(out, p, &mut said, j.held.as_deref());
    }
    for p in &j.wrong {
        let mark = if control { "of the rule" } else { "wrong" };
        writeln!(out, "    {mark}: {}", place_line(p)).ok();
        word_lines(out, p, &mut said, None);
    }
    for d in &j.discarded {
        writeln!(
            out,
            "    thrown out by the engine, in no report: {}: {}",
            place_line(&d.place),
            d.reason
        )
        .ok();
    }
    if let Some(why) = &j.skipped {
        writeln!(out, "    {why}").ok();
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
        let mut n = 0;
        let mut case = "";
        for entry in &rule.runs {
            n = if entry.case == case { n + 1 } else { 1 };
            case = &entry.case;
            let of_case = if case.is_empty() {
                String::new()
            } else {
                format!("case {case}, ")
            };
            writeln!(
                out,
                "  {of_case}repetition {n}: {}",
                verdict_words(&entry.judgement)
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
        for case in rule.cases.iter().filter(|c| !c.case.is_empty()) {
            writeln!(out, "  {}", case_line(case)).ok();
        }
        writeln!(out, "  {}", standing_words(&rule.standing)).ok();
        writeln!(out, "  {}", severity_words(rule.severity)).ok();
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
    for problem in &o.not_kept {
        writeln!(
            out,
            "THIS RESULT could not be kept, so a later `--status` does not know it: {problem}"
        )
        .ok();
    }
    out
}

/// The newest repetition and control run of one case, each line behind `indent`.
fn case_status(out: &mut String, c: &CaseStatus, indent: &str) {
    if let Some(e) = &c.newest {
        writeln!(
            out,
            "{indent}last repetition {}: {}\n{indent}  on {}, {}, build {}",
            e.at,
            verdict_words(&e.judgement),
            e.backend,
            e.models.join(", "),
            e.build
        )
        .ok();
    }
    if let Some(e) = &c.control {
        writeln!(
            out,
            "{indent}last control run {}: {}",
            e.at,
            verdict_words(&e.judgement)
        )
        .ok();
    }
}

/// What `--status` prints.
pub fn status_text(lines: &[StatusLine]) -> String {
    let mut out = String::new();
    for l in lines {
        // The cases of a rule that is counted have the same settings.
        let tried = l.cases.iter().find(|c| c.result.settings.is_some());
        let counted = matches!(l.standing, Standing::Proven | Standing::NotProven { .. });
        let other = tried
            .filter(|_| counted)
            .map(|c| other_model(&c.result, &l.models_now))
            .unwrap_or_default();
        writeln!(out, "{}: {}{other}", l.rule, standing_words(&l.standing)).ok();
        let of_severity = if l.severity == SeverityProof::NoCase {
            ""
        } else {
            &other
        };
        writeln!(out, "  {}{of_severity}", severity_words(l.severity)).ok();
        for case in &l.cases {
            if case.result.case.is_empty() {
                case_status(&mut out, case, "  ");
            } else {
                let other = other_model(&case.result, &l.models_now);
                writeln!(out, "  {}{other}", case_line(&case.result)).ok();
                case_status(&mut out, case, "    ");
            }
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

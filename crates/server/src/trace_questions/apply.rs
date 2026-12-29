//! What a settled question changes on its rows.
//!
//! * **A fault** stays where it is, loses the unsure mark, gets the severity of the answer within
//!   the limits of the row's own rule, and its text says where the value comes from.
//! * **No fault** is thrown out by the engine and kept ([`crate::engine_discard`]): the row stands
//!   under "Thrown out" with this reason, its evidence is in its text, and one click puts it back.
//! * **It can't be told** writes the condition into the text, and the check into a field of its own.
//!
//! Each row of a question is looked at alone: one answer can settle one row and not the other.
//!
//! A row that only asks (a lead) and turns out to be a problem gets words of its own, or gives what
//! was found to the row that already reports it ([`already_reported`]).

use super::answers::{Asks, BarrierKind, Quoted, Verdict};
use super::judge::{rank, Settled};
use super::record::{
    Between, Check, CheckAnswer, CodeAt, Disagrees, Lowered, Outcome, SuppliedAt, TiedBy, Traced,
};
use crate::ai_audit::agent_finder::reply::{
    FINDER_SURE_CAPTURE, FINDER_SURE_TWIN_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use crate::ai_audit::agent_finder::unsettled::without_the_open_state;
use crate::ai_audit::{title_and_explanation, HEADLINE_SEP};
use crate::onboard::Finding;
use crate::two_ends::{out_of_room, RepoCode};

/// What became of one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    Changed,
    /// The answer doesn't fit this row, and why. It stays as it is.
    Left(&'static str),
}

/// Put what was settled onto one row.
pub(crate) fn apply(
    f: &mut Finding,
    (question, disagrees_with): (&str, Vec<Disagrees>),
    settled: &Settled,
    code: &[RepoCode],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Applied {
    let answer = &settled.answer;
    let before = f.severity.clone();
    let mut traced = record_of(question, settled, &before, code);
    traced.disagrees_with = disagrees_with;
    let is_lead = super::is_a_lead(f);
    match answer.answer {
        Verdict::NoFault => {
            // Another source reported the same without a doubt. Only the doubt was answered.
            if f.captures.contains_key(FINDER_SURE_TWIN_CAPTURE) {
                return Applied::Left("another source reported it without a doubt");
            }
            traced.text_before = super::wording::settle(f, question, answer, false);
            add_to_text(
                f,
                &format!("{} {}", sentence(&traced.why), came_from(&traced, &f.repo)),
            );
            crate::engine_discard::mark(f, crate::engine_discard::TRACED_NO_FAULT);
        }
        Verdict::Fault => {
            let given = answer.severity.as_deref().unwrap_or_default();
            let given = given.trim().to_ascii_lowercase();
            if rank(&given) < rank(&before) && !settled.complete {
                return Applied::Left("not every supplier is known, so the rating is not lowered");
            }
            let is_lower = rank(&given) < rank(&before);
            let keeps = is_lower && settled.keeps_rating.is_some();
            // It falls only as far as the second reader rates what can still happen.
            let worst = settled
                .worst
                .as_ref()
                .and_then(|w| Some((w, w.severity.clone()?)));
            let worst = worst.filter(|(_, worst)| rank(worst) > rank(&given));
            let given = match &worst {
                _ if keeps => before.clone(),
                Some((_, worst)) => worst.clone(),
                None => given,
            };
            let is_proven = is_lower && !keeps && !is_lead;
            traced.keeps_rating = settled.keeps_rating.clone().filter(|_| keeps);
            traced.lowered = answer
                .rating
                .as_ref()
                .filter(|_| is_proven)
                .map(|rating| lowered_by(rating, worst.as_ref().map(|(w, _)| *w), code));
            if !is_lead {
                // An effect goes from the text only when both readers rate what is left alike.
                let is_gone = is_proven && worst.is_none();
                traced.text_before = super::wording::settle(f, question, answer, is_gone);
            }
            without_doubt(f, &given);
            rate(f, &given, corpus);
            let left = traced.lowered.as_ref().map(|l| sentence(&l.left));
            let left = left.map_or_else(String::new, |left| format!(" {left}"));
            let said = format!(
                "{} {}{left}",
                came_from(&traced, &f.repo),
                sentence(&traced.why)
            );
            if is_lead {
                // The words of a question are no words for a problem. No rule says how severe it
                // may be, so a person still sees it first.
                let title = headline(answer.title.as_deref().unwrap_or(question));
                f.detail = format!("{title}{HEADLINE_SEP}{}", said.trim());
                f.needs_review = true;
            } else {
                add_to_text(f, &said);
            }
        }
        Verdict::CannotTell => {
            let Some(check) = &mut traced.check else {
                return Applied::Left("the answer has no check");
            };
            // Every result within the limits of this row's rule.
            let bounded = |severity: &str| {
                let mut row = f.clone();
                rate(&mut row, severity, corpus);
                row.severity
            };
            for one in &mut check.answers {
                one.severity = one.severity.as_deref().map(&bounded);
            }
            let severities = || check.answers.iter().filter_map(|a| a.severity.as_deref());
            let Some(highest) = severities().max_by_key(|s| rank(s)).map(str::to_string) else {
                return Applied::Left("the answer has no result that is a problem");
            };
            if rank(&highest) < rank(&before) {
                return Applied::Left("no result of the check is as severe as the rating");
            }
            let condition = condition(check);
            rate(f, &highest, corpus);
            add_to_text(f, &condition);
        }
    }
    traced.put(f);
    Applied::Changed
}

/// The question of `lead` is answered with a problem that `reported` already has. That row takes
/// over what was found, its rating is never lowered by it, and the lead is thrown out and kept.
pub(crate) fn already_reported(
    lead: &mut Finding,
    reported: &mut Finding,
    question: &str,
    settled: &Settled,
    code: &[RepoCode],
    corpus: Option<&camerata_rules::RuleSet>,
) {
    let of_lead = record_of(question, settled, &lead.severity, code);
    let before = reported.severity.clone();
    let given = settled.answer.severity.as_deref().unwrap_or_default();
    let given = given.trim().to_ascii_lowercase();
    let highest = if rank(&given) > rank(&before) {
        &given
    } else {
        &before
    };
    if open_question_of(reported) {
        without_doubt(reported, highest);
    }
    if *highest != before {
        rate(reported, highest, corpus);
    }
    let said = came_from(&of_lead, &reported.repo);
    add_to_text(reported, &format!("{said} {}", sentence(&of_lead.why)));
    if Traced::of(reported).is_none() {
        let of_reported = Traced {
            severity_before: before,
            ..of_lead.clone()
        };
        of_reported.put(reported);
    }
    lead.detail = without_the_open_state(&lead.detail);
    let there = format!("{}:{}", reported.path, reported.line);
    let there = match reported.repo == lead.repo {
        true => there,
        false => format!("{there} in {}", reported.repo),
    };
    add_to_text(lead, &format!("The finding at {there} already reports it."));
    of_lead.put(lead);
    crate::engine_discard::mark(lead, crate::engine_discard::TRACED_REPORTED);
}

/// Whether the row's own agent was not sure.
fn open_question_of(f: &Finding) -> bool {
    f.captures
        .get(FINDER_SURE_CAPTURE)
        .is_some_and(|sure| sure == "unsure")
}

/// A title as a headline: one line, no full stop.
pub(super) fn headline(title: &str) -> String {
    let title = clean(&crate::name_links::cut(title, 160));
    title.trim().trim_end_matches('.').to_string()
}

/// Take the doubt off a row: the mark and its reason, and what followed from them (the row waited
/// for a person, and its severity was held because of the doubt).
fn without_doubt(f: &mut Finding, severity: &str) {
    f.captures
        .insert(FINDER_SURE_CAPTURE.to_string(), "yes".to_string());
    f.captures.remove(FINDER_UNSURE_WHY_CAPTURE);
    f.captures
        .remove(crate::follow_reviewers::SEVERITY_HOLD_DETAIL_CAPTURE);
    f.severity = severity.to_string();
    let verdict = serde_json::json!({ "verdicts": [{
        "index": 0,
        "severity": severity,
        "real": "yes",
        "reason": "Followed to where the value comes from.",
    }] });
    let rated = crate::ai_audit::apply_verdicts(&verdict.to_string(), vec![f.clone()]);
    if let Some(rated) = rated.into_iter().next() {
        *f = rated;
    }
}

/// Give a row a severity, within the limits of its rule. What an earlier rating noted about those
/// limits is about that rating.
fn rate(f: &mut Finding, severity: &str, corpus: Option<&camerata_rules::RuleSet>) {
    f.captures
        .remove(crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE);
    f.severity = severity.to_string();
    crate::severity_bounds::apply_scan_severity_bounds(std::slice::from_mut(f), corpus);
}

fn record_of(question: &str, settled: &Settled, before: &str, code: &[RepoCode]) -> Traced {
    let answer = &settled.answer;
    let own = |path: &str| match out_of_room(code, path) {
        Some((repo, own)) => (repo.repo.clone(), own.to_string()),
        None => (String::new(), path.to_string()),
    };
    // A path of the agent's room is the path in its repository.
    let words = |text: &str| {
        let folders = code.iter().map(|repo| format!("{}/", repo.folder));
        folders.fold(clean(text), |text, folder| text.replace(&folder, ""))
    };
    // Code stays as it is written, on one line and without a secret.
    let code_line = |quote: &str| crate::two_ends::own_words(&crate::name_links::cut(quote, 300));
    let quoted = |all: &[Quoted]| -> Vec<CodeAt> {
        let all = all.iter().map(|at| {
            let (repo, path) = own(&at.path);
            CodeAt {
                repo,
                path,
                line: at.line,
                quote: code_line(&at.quote),
            }
        });
        all.collect()
    };
    let asks_code = answer.asks == Asks::Code;
    let suppliers = answer.suppliers.iter().map(|s| {
        let (repo, path) = own(&s.at.path);
        SuppliedAt {
            repo,
            path,
            line: s.at.line,
            from: s.from.words().to_string(),
            how: words(&s.how),
            quote: code_line(&s.at.quote),
            between: s
                .between
                .iter()
                .map(|b| {
                    let what = match b.kind {
                        BarrierKind::Check => "a check",
                        BarrierKind::Signature => "a signature or a shared key",
                        BarrierKind::Login => "a login",
                        BarrierKind::Column => "the type or limit of a stored column",
                        BarrierKind::Other => "a step",
                    };
                    Between {
                        what: what.to_string(),
                        path: own(&b.at.path).1,
                        line: b.at.line,
                        quote: code_line(&b.at.quote),
                    }
                })
                .collect(),
        }
    });
    let check = answer.to_check.as_ref();
    let check = check.filter(|_| answer.answer == Verdict::CannotTell);
    Traced {
        question: words(question),
        outcome: match answer.answer {
            Verdict::Fault => Outcome::Fault,
            Verdict::NoFault => Outcome::NoFault,
            Verdict::CannotTell => Outcome::CannotTell,
        },
        why: words(&answer.why),
        value: words(&answer.value),
        reached_by: answer
            .reached_by
            .iter()
            .map(|hop| words(&format!("{} {}", hop.kind.word(), hop.name)))
            .collect(),
        suppliers: suppliers.collect(),
        no_supplier_found: settled.nobody,
        severity_before: before.to_string(),
        check: check.map(|check| Check {
            what: words(&check.what),
            how: words(&check.place),
            answers: check
                .answers
                .iter()
                .map(|a| {
                    let severity = a.severity.trim().to_ascii_lowercase();
                    CheckAnswer {
                        when: words(&a.when),
                        because: words(&a.because),
                        severity: (severity != "none").then_some(severity),
                    }
                })
                .collect(),
        }),
        shown_by: quoted(if asks_code { &answer.shown_by } else { &[] }),
        lowered: None,
        ruled_out: quoted(&settled.ruled_out),
        keeps_rating: None,
        text_before: None,
        disagrees_with: Vec::new(),
        tied_by: settled.tie.as_ref().map(|(path, tie)| TiedBy {
            how: words(&tie.how),
            path: own(path).1,
            line: tie.line,
            quote: code_line(&tie.quote),
        }),
    }
}

/// `worst` is what the second reader says, when it rates what is left higher.
fn lowered_by(
    rating: &super::answers::Rating,
    worst: Option<&super::second_says::Worst>,
    code: &[RepoCode],
) -> Lowered {
    let at = &rating.disproved_by;
    let (repo, path) = match out_of_room(code, &at.path) {
        Some((repo, own)) => (repo.repo.clone(), own.to_string()),
        None => (String::new(), at.path.clone()),
    };
    Lowered {
        effect: clean(&rating.effect),
        repo,
        path,
        line: at.line,
        quote: crate::two_ends::own_words(&crate::name_links::cut(&at.quote, 300)),
        left: clean(worst.map_or(&rating.left, |worst| &worst.how)),
        rule_says: {
            let says = worst.map_or(&rating.rule_says, |worst| &worst.rule_says);
            crate::two_ends::own_words(&crate::name_links::cut(says, 400))
        },
    }
}

/// How many suppliers the text names. All of them are in the record.
const MOST_NAMED: usize = 4;

/// "The value comes from the app itself at web/start.ts:12: built from the stored row". A place in
/// another repository than `repo`, the one of the finding, is named with its repository.
fn came_from(traced: &Traced, repo: &str) -> String {
    let mut named: Vec<String> = traced
        .suppliers
        .iter()
        .take(MOST_NAMED)
        .map(|s| {
            let how = match s.how.trim_end_matches('.') {
                "" => String::new(),
                how => format!(": {how}"),
            };
            let between = match s.between.as_slice() {
                [] => String::new(),
                all => {
                    let all = all.iter();
                    let all = all.map(|b| format!("{} ({}:{})", b.what, b.path, b.line));
                    format!(", behind {}", all.collect::<Vec<_>>().join(" and "))
                }
            };
            let of = match s.repo == repo || s.repo.is_empty() {
                true => String::new(),
                false => format!(" in {}", s.repo),
            };
            format!("{} at {}:{}{of}{between}{how}", s.from, s.path, s.line)
        })
        .collect();
    let more = traced.suppliers.len().saturating_sub(MOST_NAMED);
    if more > 0 {
        named.push(format!("{more} more places"));
    }
    if named.is_empty() {
        let shown = traced.shown_by.iter().take(MOST_NAMED).map(|at| {
            let of = match at.repo == repo || at.repo.is_empty() {
                true => String::new(),
                false => format!(" in {}", at.repo),
            };
            format!("{}:{}{of}", at.path, at.line)
        });
        let shown: Vec<String> = shown.collect();
        return match shown.is_empty() {
            true => String::new(),
            false => format!(
                "The code that decides it stands at {}.",
                shown.join(" and ")
            ),
        };
    }
    format!("The value comes {}.", named.join("; "))
}

/// "This is high if ..., because ... It is no problem if ... To find out, look at ..."
fn condition(check: &Check) -> String {
    let mut answers: Vec<&CheckAnswer> = check.answers.iter().collect();
    answers.sort_by_key(|a| std::cmp::Reverse(a.severity.as_deref().and_then(rank)));
    let mut text = Vec::new();
    for (at, one) in answers.iter().enumerate() {
        let start = if at == 0 { "This is" } else { "It is" };
        let severity = one.severity.as_deref().unwrap_or("no problem");
        let when = inside(&one.when, &["if ", "when "]);
        let because = inside(&one.because, &["because "]);
        let because = match because.is_empty() {
            true => String::new(),
            false => format!(", because {because}"),
        };
        text.push(format!("{start} {severity} if {when}{because}."));
    }
    let place = inside(&check.how, &["look at ", "look in ", "in ", "at "]);
    text.push(format!("To find out, look at {place}."));
    text.join(" ")
}

/// Words that go on inside a sentence of ours, without the word that sentence already has.
fn inside(text: &str, starts: &[&str]) -> String {
    let text = text.trim().trim_end_matches(['.', ',']).trim_end();
    let lower = text.to_ascii_lowercase();
    let start = starts.iter().find(|start| lower.starts_with(*start));
    text[start.map_or(0, |start| start.len())..]
        .trim()
        .to_string()
}

fn sentence(text: &str) -> String {
    let text = clean(text);
    let text = text.trim_end_matches('.');
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), letters.as_str())
    })
}

/// A model's words as a client may read them: on one line, without dashes, without a secret and
/// without the comma before the last "and" of a list.
pub(super) fn clean(text: &str) -> String {
    let text = crate::two_ends::own_words(&crate::name_links::cut(text, 600));
    crate::client_text::plain(&text).replace(", and ", " and ")
}

/// Add to what the row says, behind its own words.
fn add_to_text(f: &mut Finding, more: &str) {
    let (title, explanation) = title_and_explanation(f);
    let explanation = match explanation {
        "" => String::new(),
        said if said.ends_with(['.', '!', '?', ')']) => format!("{said} "),
        said => format!("{said}. "),
    };
    let more = more.trim();
    f.detail = match title {
        "" => format!("{explanation}{more}"),
        title => format!("{title}{HEADLINE_SEP}{explanation}{more}"),
    };
}

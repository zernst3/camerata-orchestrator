//! What an answer is worth. The agent proposes, code decides: every place has to hold what is
//! quoted from it, the code's own search may find no supplier the answer leaves out, and "no fault"
//! needs more than a word for it.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;

use super::answers::{Answer, BarrierKind, By, From, Hop, Possible, Quoted, Verdict, YesNo};
use super::columns;
use super::quoted::{squeezed, without_comments};
use super::suppliers::Suppliers;
use crate::two_ends::{own_words, RepoCode};

/// The lines a place may be off by: an agent counts from the call or from the value in it.
const NEAR: usize = 3;
/// The most names a value may pass on its way.
const MOST_HOPS: usize = 4;

/// An answer that holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    pub answer: Answer,
    /// Whether every supplier is known and named. Without that a severity is never lowered.
    pub complete: bool,
    /// Whether the code's own search found nobody that supplies the value.
    pub nobody: bool,
}

/// How a question ended after the last word of the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Settled(Box<Settled>),
    /// Nothing was settled, and why. The rows stay as they are.
    Open(String),
}

/// A severity by its rank. `None` for a word that is none of the scale.
pub fn rank(severity: &str) -> Option<u8> {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => Some(4),
        "high" => Some(3),
        "medium" => Some(2),
        "low" => Some(1),
        _ => None,
    }
}

/// What the judge knows: the code, its own search and the rows of the question.
pub struct Judge<'a> {
    pub code: &'a [RepoCode],
    pub suppliers: &'a Suppliers<'a>,
}

/// A row as the judge needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The path in the agent's room.
    pub path: String,
    pub severity: String,
    /// Nobody reported it as a problem yet: it is a place to look at.
    pub is_lead: bool,
    /// The numbers of the other findings the sheet shows beside it.
    pub others: Vec<u32>,
}

/// What is wrong with an answer. `fatal` keeps it from being used at all; the rest only keeps it
/// from being complete.
#[derive(Debug, Default)]
struct Lacks {
    fatal: Vec<String>,
    incomplete: Vec<String>,
}

impl Judge<'_> {
    /// What the answer still lacks, in words for the agent. Empty when nothing is to be asked again.
    pub fn lacking(&self, answer: &Answer, rows: &[&Row]) -> Vec<String> {
        let lacks = self.look(answer, rows);
        let all = lacks.fatal.into_iter().chain(lacks.incomplete);
        all.map(|lack| format!("question {}: {lack}", answer.n))
            .collect()
    }

    /// What the answer settles for one row, once nobody is asked again.
    pub fn settle(&self, answer: Option<&Answer>, row: &Row) -> Ended {
        let Some(answer) = answer else {
            return Ended::Open("the agent gave no answer that could be read".to_string());
        };
        let lacks = self.look(answer, &[row]);
        let complete = lacks.incomplete.is_empty();
        let why_not = match answer.answer {
            Verdict::NoFault => lacks.fatal.iter().chain(&lacks.incomplete).next(),
            _ => lacks.fatal.first(),
        };
        match why_not {
            Some(why) => Ended::Open(why.clone()),
            None => Ended::Settled(Box::new(Settled {
                answer: answer.clone(),
                complete,
                nobody: self.finds_nobody(answer),
            })),
        }
    }

    /// Whether nothing in the repositories supplies what arrives under the first name.
    fn finds_nobody(&self, answer: &Answer) -> bool {
        let first = answer.reached_by.first().map(|hop| self.suppliers.of(hop));
        answer.suppliers.is_empty() && first.is_some_and(|found| found.is_ok_and(|p| p.is_empty()))
    }

    fn look(&self, answer: &Answer, rows: &[&Row]) -> Lacks {
        let mut lacks = Lacks::default();
        if answer.why.trim().is_empty() {
            lacks.fatal.push("`why` is missing".to_string());
        }
        let quoted = answer.suppliers.iter().flat_map(|s| {
            let between = s.between.iter().map(|b| &b.at);
            std::iter::once(&s.at).chain(between)
        });
        for place in quoted {
            if let Err(why) = self.holds(place) {
                lacks.fatal.push(why);
            }
        }
        match answer.answer {
            Verdict::Fault => {
                self.fault(answer, rows, &mut lacks);
                as_a_finding(answer, rows, &mut lacks);
            }
            Verdict::NoFault => self.no_fault(answer, &mut lacks),
            Verdict::CannotTell => cannot_tell(answer, rows, self.code, &mut lacks),
        }
        lacks
    }

    fn fault(&self, answer: &Answer, rows: &[&Row], lacks: &mut Lacks) {
        if answer.suppliers.is_empty() {
            let why = "a fault needs at least one place in `suppliers` that puts the value in";
            lacks.fatal.push(why.to_string());
        }
        match answer.severity.as_deref().and_then(rank) {
            None => lacks.fatal.push(
                "a fault needs a `severity`: `critical`, `high`, `medium` or `low`".to_string(),
            ),
            Some(given) => {
                let is_lower = |row: &&Row| rank(&row.severity).is_some_and(|had| given < had);
                if rows.iter().any(is_lower) {
                    self.left_out(answer, lacks);
                }
            }
        }
    }

    fn no_fault(&self, answer: &Answer, lacks: &mut Lacks) {
        if answer.suppliers.is_empty() {
            let why =
                "no fault needs every place that supplies the value in `suppliers`; when the \
                       code shows none, the answer is `cannot_tell`";
            lacks.fatal.push(why.to_string());
        }
        for supplier in answer.suppliers.iter().filter(|s| !s.is_checked()) {
            let at = shown(&supplier.at);
            if supplier.from != From::App {
                lacks.fatal.push(format!(
                    "{at} has the value {}, and nothing in `between` checks it or shows by a \
                     signature or a key who sent it; a login alone does not. Then it is no `no_fault`",
                    supplier.from.words()
                ));
            } else if let Some(line) = self.reads_a_request(&supplier.at) {
                lacks.fatal.push(format!(
                    "{at} is said to be from the app itself, but line {line} there takes it out of \
                     a request or an event; name the check in `between`, or follow it further"
                ));
            } else if answer.reached_by.iter().any(|hop| hop.kind == By::Address) {
                lacks.fatal.push(format!(
                    "the value arrives at an address, which anybody may call and not only {at}; \
                     name the check or the signature the address itself makes in `between`, or \
                     answer `cannot_tell`"
                ));
            }
        }
        match answer.others_can_send {
            YesNo::No => {}
            YesNo::Yes => lacks.fatal.push(
                "something outside these repositories can send the value (`others_can_send` is \
                 `yes`), so it is no `no_fault`"
                    .to_string(),
            ),
            YesNo::Unknown => lacks.fatal.push(
                "`others_can_send` has to be `no`, and shown by the code, for a `no_fault`; when \
                 you can't tell, the answer is `cannot_tell`"
                    .to_string(),
            ),
        }
        lacks
            .incomplete
            .extend(columns::lacking(self.code, self.suppliers, answer));
        self.left_out(answer, lacks);
    }

    /// Whether the code that answers the address `hop` checks what arrives, for every supplier. Who
    /// calls it doesn't matter then.
    fn checks_at_the_address(&self, answer: &Answer, hop: &Hop) -> bool {
        hop.kind == By::Address
            && answer.suppliers.iter().all(|s| {
                s.between.iter().any(|b| {
                    matches!(b.kind, BarrierKind::Check | BarrierKind::Signature)
                        && self.suppliers.answers(&b.at.path, hop)
                })
            })
    }

    /// Hold the suppliers against the code's own search, name by name.
    fn left_out(&self, answer: &Answer, lacks: &mut Lacks) {
        let hops = &answer.reached_by;
        if hops.is_empty() {
            lacks.incomplete.push(
                "`reached_by` is empty: name the event, queue, job, function, address or table the \
                 value arrives through, so that every place that uses the name can be looked up"
                    .to_string(),
            );
            return;
        }
        if hops.len() > MOST_HOPS {
            let why = format!("`reached_by` has more than {MOST_HOPS} names");
            lacks.incomplete.push(why);
            return;
        }
        for (at, hop) in hops.iter().enumerate() {
            // A column that takes no wrong value holds for everybody who writes to it, and for
            // everything further back.
            if columns::holds_for_all(self.code, self.suppliers, answer, hop) {
                break;
            }
            let name = own_words(&crate::name_links::cut(&hop.name, 100));
            let unread = self.suppliers.unread_with(hop);
            if let Some(first) = unread.first() {
                lacks.incomplete.push(format!(
                    "`{name}` may also stand in {} that nobody was shown, such as {}, so not every \
                     supplier is known; then the answer is `cannot_tell`",
                    if unread.len() == 1 { "a file" } else { "files" },
                    own_words(first)
                ));
            }
            let places = match self.suppliers.of(hop) {
                Ok(places) => places,
                Err(why) => {
                    lacks.incomplete.push(why.0);
                    continue;
                }
            };
            if places.is_empty() && self.checks_at_the_address(answer, hop) {
                continue;
            }
            if places.is_empty() {
                lacks.incomplete.push(format!(
                    "the code's own search finds no place that supplies `{name}`, so whoever does \
                     is not in these repositories; then the answer is `cannot_tell`"
                ));
                continue;
            }
            let next = hops.get(at + 1);
            let missed: BTreeSet<String> = places
                .iter()
                .filter(|p| {
                    // A place that sends the value supplies it, unless it only hands on what
                    // arrives under the next name.
                    let hands_on =
                        || next.is_some_and(|next| self.suppliers.has_name(&p.path, next));
                    let near = |line: usize| line.abs_diff(p.line) <= NEAR;
                    let named = answer.suppliers.iter().any(|s| {
                        let lines = s.at.lines();
                        s.at.path == p.path
                            && (lines.contains(&p.line)
                                || near(*lines.start())
                                || near(*lines.end()))
                    });
                    let passed = answer.not_suppliers.iter().any(|n| {
                        (!p.supplies || hands_on())
                            && n.path == p.path
                            && near(n.line)
                            && !n.why.trim().is_empty()
                    });
                    !named && !passed
                })
                .map(|p| format!("{} line {}", own_words(&p.path), p.line))
                .collect();
            if !missed.is_empty() {
                let missed: Vec<String> = missed.into_iter().collect();
                lacks.incomplete.push(format!(
                    "`{name}` also stands at {}; read each, and name it in `suppliers`, or in \
                     `not_suppliers` with the reason when it supplies nothing or only hands on what \
                     arrives under a later name of `reached_by`",
                    missed.join(", ")
                ));
            }
        }
    }

    /// Whether the lines of a place hold what is quoted from them.
    fn holds(&self, place: &Quoted) -> Result<(), String> {
        let at = shown(place);
        let found = crate::two_ends::out_of_room(self.code, &place.path)
            .and_then(|(repo, path)| repo.text_of(path));
        let Some(text) = found else {
            return Err(format!("{at}: there is no such file in this room"));
        };
        let quote = squeezed(&place.quote);
        if quote.chars().filter(|c| !c.is_whitespace()).count() < 4 {
            return Err(format!("{at}: `quote` is missing or too short to find"));
        }
        let lines = place.lines();
        let from = lines.start().saturating_sub(NEAR + 1);
        let count = (lines.end() + NEAR).saturating_sub(from);
        let there: Vec<&str> = text.lines().skip(from).take(count).collect();
        let code = without_comments(text);
        let code: Vec<&str> = code.into_iter().skip(from).take(count).collect();
        if squeezed(&code.join(" ")).contains(&quote) {
            Ok(())
        } else if squeezed(&there.join(" ")).contains(&quote) {
            Err(format!(
                "{at}: `quote` is a comment or has one in it, and a comment proves nothing; quote \
                 the code"
            ))
        } else {
            Err(format!("{at}: the quoted code does not stand there"))
        }
    }

    /// The line within a place that takes something out of a request, when one does.
    fn reads_a_request(&self, place: &Quoted) -> Option<usize> {
        static READS: OnceLock<Option<Regex>> = OnceLock::new();
        let reads = READS
            .get_or_init(|| {
                Regex::new(
                    r"(?i)\b(?:req|request|ctx|context|c\.req|event)\.(?:body|query|params|param\(|headers?\b|json\(|formData|form\b|args\b|get_json|data\b|files\b|nextUrl|url\b)|\bheaders\(\)|searchParams|\$_(?:GET|POST|REQUEST|COOKIE)\b|location\.(?:search|hash)",
                )
                .ok()
            })
            .as_ref()?;
        let (repo, path) = crate::two_ends::out_of_room(self.code, &place.path)?;
        let text = repo.text_of(path)?;
        let lines = place.lines();
        let there = text
            .lines()
            .enumerate()
            .skip(lines.start().saturating_sub(1));
        there
            .take_while(|(at, _)| at < lines.end())
            .find(|(_, line)| reads.is_match(line))
            .map(|(at, _)| at + 1)
    }

    /// Whether the row at `path` is about the value the answer followed: its file has the first
    /// name of the way back.
    pub fn is_about(&self, path: &str, hops: &[Hop]) -> bool {
        hops.first()
            .is_some_and(|first| self.suppliers.has_name(path, first))
    }
}

/// A question that nobody reported as a problem yet needs words for it, or the finding that has them.
fn as_a_finding(answer: &Answer, rows: &[&Row], lacks: &mut Lacks) {
    for row in rows.iter().filter(|row| row.is_lead) {
        match answer.same_as {
            Some(other) if !row.others.contains(&other) => lacks.fatal.push(format!(
                "`same_as` is {other}, and no other finding beside this question has that number"
            )),
            None if answer.title.as_deref().is_none_or(|t| t.trim().is_empty()) => {
                lacks.fatal.push(
                    "nobody reported this as a problem yet, so a fault needs a `title`, or \
                     `same_as` with the number of the finding that already reports it"
                        .to_string(),
                );
            }
            _ => {}
        }
    }
}

/// What a person has to check, with what each result means.
fn cannot_tell(answer: &Answer, rows: &[&Row], code: &[RepoCode], lacks: &mut Lacks) {
    let Some(check) = &answer.to_check else {
        let why =
            "`cannot_tell` needs `to_check`: what to check, where, and what each result means";
        lacks.fatal.push(why.to_string());
        return;
    };
    for word in check.place.split_whitespace() {
        let path = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != ']');
        let path = path.split(':').next().unwrap_or(path);
        let is_path = code.iter().any(|repo| {
            let own = path.strip_prefix(&repo.folder);
            own.is_some_and(|own| own.starts_with('/') && own.len() > 1)
        });
        let is_there = |(repo, own): (&RepoCode, &str)| {
            let folder = format!("{}/", own.trim_end_matches('/'));
            let mut files = repo.files.iter();
            files.any(|(path, _)| path == own || path.starts_with(&folder))
        };
        if is_path && !crate::two_ends::out_of_room(code, path).is_some_and(is_there) {
            let path = own_words(&crate::name_links::cut(path, 200));
            let why = format!("`to_check.where` names {path}, and there is no such file");
            lacks.fatal.push(why);
        }
    }
    if check.what.trim().is_empty() || check.place.trim().is_empty() {
        lacks
            .fatal
            .push("`to_check` needs `what` and `where`".to_string());
    }
    let is_known = |p: &Possible| p.severity.trim() == "none" || rank(&p.severity).is_some();
    let results: BTreeSet<String> = check
        .answers
        .iter()
        .map(|p| p.severity.trim().to_ascii_lowercase())
        .collect();
    let is_said = |p: &Possible| {
        !p.when.trim().is_empty() && (p.severity.trim() == "none" || !p.because.trim().is_empty())
    };
    if !(2..=3).contains(&check.answers.len())
        || !check.answers.iter().all(|p| is_known(p) && is_said(p))
        || results.len() != check.answers.len()
    {
        lacks.fatal.push(
            "`to_check.answers` needs two or three results, each with `when`, `because` and a \
             `severity` of its own (`critical`, `high`, `medium`, `low` or `none`)"
                .to_string(),
        );
        return;
    }
    let highest = check.answers.iter().filter_map(|p| rank(&p.severity)).max();
    let had = rows.iter().filter_map(|row| rank(&row.severity)).max();
    if highest < had {
        let had = rows.iter().max_by_key(|row| rank(&row.severity));
        lacks.incomplete.push(format!(
            "the finding is rated {}, and no result in `to_check.answers` is as severe: when the \
             code doesn't tell, the most severe result that is possible keeps its rating. Say when \
             it is so",
            had.map_or("", |row| row.severity.as_str())
        ));
    }
}

fn shown(place: &Quoted) -> String {
    format!(
        "{} line {}",
        own_words(&crate::name_links::cut(&place.path, 200)),
        place.line
    )
}

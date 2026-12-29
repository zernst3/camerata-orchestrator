//! What an answer is worth. The agent proposes, code decides: every place has to hold what is
//! quoted from it, the code's own search may find no supplier the answer leaves out, and "no fault"
//! needs more than a word for it.

use std::collections::BTreeSet;

use super::answers::{
    Answer, Asks, BarrierKind, By, From, Hop, Possible, Quoted, Supplier, Tie, Verdict, YesNo,
};
use super::columns;
use super::origin::Ends;
use super::second_says::Worst;
use super::source::{squeezed, Source};
use super::suppliers::{last_name, Place, Suppliers};
use crate::two_ends::{own_words, RepoCode};

/// The lines a place may be off by: an agent counts from the call or from the value in it.
pub(super) const NEAR: usize = 3;
/// The most names a value may pass on its way.
const MOST_HOPS: usize = 4;

/// An answer that holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    pub answer: Answer,
    /// Whether every supplier is known and named. Without that a severity is never lowered.
    pub complete: bool,
    /// Why the rating stays although the answer gives a lower one.
    pub keeps_rating: Option<String>,
    /// Whether the code's own search found nobody that supplies the value.
    pub nobody: bool,
    /// The code that ruled the finding out for the second reader, when one was asked.
    pub ruled_out: Vec<Quoted>,
    /// The worst that can still happen for the second reader, below the rating the row has.
    pub worst: Option<Worst>,
    /// How the place belongs to the answer when its own file does not have the name, with the path
    /// of that file.
    pub tie: Option<(String, Tie)>,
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
    pub line: usize,
    /// Its number among the places of the question.
    pub place: u32,
    pub severity: String,
    /// Nobody reported it as a problem yet: it is a place to look at.
    pub is_lead: bool,
    /// The numbers of the other findings the sheet shows beside it.
    pub others: Vec<u32>,
    /// What the finding says about its problem, and what it left open.
    pub said: String,
    pub open: String,
    /// The text of its rule, when the library has it.
    pub rule: Option<String>,
}

impl Row {
    /// Whether the headline of the finding has `words` in it.
    pub(super) fn headline_says(&self, words: &str) -> bool {
        let headline = self.said.split(crate::ai_audit::HEADLINE_SEP).next();
        let words = super::normal(words);
        !words.is_empty() && headline.is_some_and(|h| super::normal(h).contains(&words))
    }
}

/// What is wrong with an answer. `fatal` keeps it from being used at all; the rest only keeps it
/// from being complete.
#[derive(Debug, Default)]
struct Lacks {
    fatal: Vec<String>,
    incomplete: Vec<String>,
    /// Why a lower rating doesn't count. The fault itself does.
    rating: Vec<String>,
    /// What is worth asking and keeps nothing from being used.
    ask: Vec<String>,
}

impl Judge<'_> {
    /// What the answer still lacks, in words for the agent. Empty when nothing is to be asked again.
    pub fn lacking(&self, answer: &Answer, rows: &[&Row]) -> Vec<String> {
        let n = answer.n;
        let lacks = self.look(answer, rows);
        let all = lacks.fatal.into_iter().chain(lacks.incomplete);
        let all = all.chain(lacks.rating).chain(lacks.ask);
        let all = all.map(|lack| format!("question {n}: {lack}"));
        let of_rows = rows.iter().filter_map(|row| {
            let why = self.tied(answer, row).err()?;
            Some(format!("question {n}, place {}: {why}", row.place))
        });
        all.chain(of_rows).collect()
    }

    /// What the answer settles for one row, once nobody is asked again.
    pub fn settle(&self, answer: Option<&Answer>, row: &Row) -> Ended {
        let Some(answer) = answer else {
            return Ended::Open("the agent gave no answer that could be read".to_string());
        };
        let lacks = self.look(answer, &[row]);
        let complete = lacks.incomplete.is_empty();
        if let Some(why) = lacks.fatal.first() {
            return Ended::Open(why.clone());
        }
        let is_no_fault = answer.answer == Verdict::NoFault;
        match self.tied(answer, row) {
            Err(why) => Ended::Open(why),
            Ok(tie) => match lacks.incomplete.first().filter(|_| is_no_fault) {
                Some(why) => Ended::Open(why.clone()),
                None => Ended::Settled(Box::new(Settled {
                    answer: answer.clone(),
                    complete,
                    keeps_rating: lacks.rating.first().cloned(),
                    nobody: self.finds_nobody(answer),
                    ruled_out: Vec::new(),
                    worst: None,
                    tie: tie.map(|tie| (row.path.clone(), tie)),
                })),
            },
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
        for place in answer.quoted() {
            if let Err(why) = self.holds(place) {
                lacks.fatal.push(why);
            }
        }
        match answer.answer {
            Verdict::Fault => {
                self.fault(answer, rows, &mut lacks);
                as_a_finding(answer, rows, &mut lacks);
            }
            Verdict::NoFault => self.no_fault(answer, rows, &mut lacks),
            Verdict::CannotTell => cannot_tell(answer, rows, self.code, &mut lacks),
        }
        lacks
    }

    fn fault(&self, answer: &Answer, rows: &[&Row], lacks: &mut Lacks) {
        let shows_code = answer.asks == Asks::Code && !answer.shown_by.is_empty();
        if answer.suppliers.is_empty() && !shows_code {
            let why = "a fault needs at least one place in `suppliers` that puts the value in";
            lacks.fatal.push(why.to_string());
        }
        match answer.severity.as_deref().and_then(rank) {
            None => lacks.fatal.push(
                "a fault needs a `severity`: `critical`, `high`, `medium` or `low`".to_string(),
            ),
            Some(given) => {
                let is_lower = |row: &&Row| rank(&row.severity).is_some_and(|had| given < had);
                let lower: Vec<&Row> = rows.iter().copied().filter(|row| is_lower(row)).collect();
                if lower.is_empty() {
                    self.ask_for_the_rating(answer, rows, lacks);
                    return;
                }
                if answer.asks == Asks::Code {
                    lacks.incomplete.extend(self.not_defined(answer, rows));
                } else {
                    lacks.incomplete.extend(self.may_be_lower(answer, rows));
                    let columns = columns::lacking(self, answer, rows);
                    lacks.incomplete.extend(columns);
                    self.left_out(answer, rows, lacks);
                }
                // Nobody rated a lead by a rule.
                for row in lower.iter().filter(|row| !row.is_lead) {
                    let given = answer.severity.as_deref().unwrap_or_default().trim();
                    lacks
                        .rating
                        .extend(self.keeps_its_rating(answer, row, given));
                }
            }
        }
    }

    /// Every supplier is safe and the rating stays: that may be right, and may be overlooked.
    fn ask_for_the_rating(&self, answer: &Answer, rows: &[&Row], lacks: &mut Lacks) {
        let is_high = |row: &&&Row| !row.is_lead && rank(&row.severity) >= rank("high");
        let Some(row) = rows.iter().find(is_high) else {
            return;
        };
        if answer.rating.is_none() && self.all_are_safe(answer, rows) {
            lacks.ask.push(format!(
                "every supplier builds the value or stands behind something that limits it, and the \
                 finding stays {}. When that takes away the very effect the rating rests on, say so \
                 in `rating` and give the lower `severity`; when it does not, send the same answer \
                 again",
                row.severity
            ));
        }
    }

    fn no_fault(&self, answer: &Answer, rows: &[&Row], lacks: &mut Lacks) {
        if answer.asks == Asks::Code {
            lacks.fatal.extend(self.not_defined(answer, rows));
            return;
        }
        if answer.suppliers.is_empty() {
            let why =
                "no fault needs every place that supplies the value in `suppliers`; when the \
                       code shows none, the answer is `cannot_tell`";
            lacks.fatal.push(why.to_string());
        }
        for supplier in &answer.suppliers {
            let Err(why_not) = self.checked(answer, supplier, rows) else {
                continue;
            };
            let at = shown(&supplier.at);
            lacks.fatal.extend(why_not);
            if supplier.from != From::App {
                lacks.fatal.push(format!(
                    "{at} has the value {}, and nothing in `between` checks it or shows by a \
                     signature or a key who sent it; a login alone does not. Then it is no `no_fault`",
                    supplier.from.words()
                ));
            } else if let Some(why) = self.not_built(answer, supplier, rows) {
                lacks.fatal.push(why);
            }
        }
        for hop in &answer.reached_by {
            if hop.kind == By::Function && self.suppliers.is_an_action(last_name(&hop.name)) {
                if !self.checks_at_the_address(answer, hop, rows) {
                    lacks.fatal.push(format!(
                        "`{}` stands behind 'use server', so anybody may call it like an address \
                         and not only the pages of the app; name the check that it makes itself in \
                         `between` of every supplier, or answer `cannot_tell`",
                        own_words(&crate::name_links::cut(&hop.name, 100))
                    ));
                }
                continue;
            }
            if hop.kind != By::Address {
                continue;
            }
            if !self.checks_at_the_address(answer, hop, rows) {
                lacks.fatal.push(format!(
                    "the value arrives at the address `{}`, which anybody may call and not only \
                     the pages of the app; name the check or the signature that the code of the \
                     address itself makes in `between` of every supplier, or answer `cannot_tell`",
                    own_words(&crate::name_links::cut(&hop.name, 100))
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
            .extend(columns::lacking(self, answer, rows));
        self.left_out(answer, rows, lacks);
        for row in rows {
            lacks.incomplete.extend(self.not_followed(answer, row));
        }
    }

    /// Whether the code that answers the address `hop` checks what arrives, for every supplier. Who
    /// calls it doesn't matter then.
    fn checks_at_the_address(&self, answer: &Answer, hop: &Hop, rows: &[&Row]) -> bool {
        let answers = |path: &str| match hop.kind {
            By::Address => self.suppliers.answers(path, hop),
            By::Function => {
                let all = self.suppliers.definitions(last_name(&hop.name));
                all.iter().any(|one| one.path == path)
            }
            _ => false,
        };
        matches!(hop.kind, By::Address | By::Function)
            && !answer.suppliers.is_empty()
            && answer.suppliers.iter().all(|s| {
                s.between.iter().any(|b| {
                    matches!(b.kind, BarrierKind::Check | BarrierKind::Signature)
                        && answers(&b.at.path)
                        && self.counts(answer, s, b, rows).is_ok()
                })
            })
    }

    /// Why a value said to be from the app is not one it builds.
    pub(super) fn not_built(
        &self,
        answer: &Answer,
        supplier: &Supplier,
        rows: &[&Row],
    ) -> Option<String> {
        let left = self.not_from_the_app(answer, supplier, rows, Ends::default());
        let why = &left.first()?.why;
        Some(format!(
            "{} is said to be from the app itself, but {why}; name the check in `between`, or \
             follow it further",
            shown(&supplier.at)
        ))
    }

    /// The reported code receives something under a name the answer never looked at.
    pub(super) fn not_followed(&self, answer: &Answer, row: &Row) -> Option<String> {
        let received = self.suppliers.received_for(&row.path, row.line);
        let is_followed = |hop: &Hop| {
            answer
                .reached_by
                .iter()
                .any(|by| self.suppliers.same(hop, by))
        };
        if received.is_empty() || received.iter().any(is_followed) {
            return None;
        }
        let is_said = |hop: &&Hop| {
            let mut said = answer.not_through.iter();
            !said.any(|n| n.name.trim() == hop.name && !n.why.trim().is_empty())
        };
        let left: Vec<String> = received
            .iter()
            .filter(is_said)
            .map(|hop| {
                let name = own_words(&crate::name_links::cut(&hop.name, 100));
                format!("the {} `{name}`", hop.kind.word())
            })
            .collect();
        (!left.is_empty()).then(|| {
            format!(
                "the reported code receives {}, and `reached_by` has none of them; follow the value \
                 through it, or say in `not_through` why it does not come that way",
                left.join(" and ")
            )
        })
    }

    /// Hold the suppliers against the code's own search, name by name.
    fn left_out(&self, answer: &Answer, rows: &[&Row], lacks: &mut Lacks) {
        for row in rows {
            lacks.incomplete.extend(self.another_way(answer, row));
        }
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
            if columns::holds_for_all(self, answer, hop) {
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
            if places.is_empty()
                && hop.kind == By::Address
                && self.checks_at_the_address(answer, hop, rows)
            {
                continue;
            }
            if places.is_empty() {
                lacks.incomplete.push(format!(
                    "the code's own search finds no place that supplies `{name}`, so whoever does \
                     is not in these repositories; then the answer is `cannot_tell`"
                ));
                continue;
            }
            let missed = self.missed(answer, &places, hops.get(at + 1));
            if !missed.is_empty() {
                lacks.incomplete.push(format!(
                    "`{name}` also stands at {}; read each, and name each by itself in `suppliers`, or in \
                     `not_suppliers` with the reason when it supplies nothing or only hands on what \
                     arrives under a later name of `reached_by`",
                    missed.join(", ")
                ));
            }
        }
    }

    /// The places of the search that the answer has neither as a supplier nor passed over. Each entry
    /// of the answer stands for one place: a second sender beside the first is one of its own.
    fn missed(&self, answer: &Answer, places: &BTreeSet<Place>, next: Option<&Hop>) -> Vec<String> {
        let mut left: Vec<&Place> = places.iter().collect();
        // The same code quoted twice is one place.
        let mut counted: Vec<(&str, std::ops::Range<usize>)> = Vec::new();
        for supplier in &answer.suppliers {
            let Some((source, quote)) = self.stands(&supplier.at) else {
                continue;
            };
            let path = supplier.at.path.as_str();
            let is_counted = |(of, known): &(&str, std::ops::Range<usize>)| {
                *of == path && known.start < quote.end && quote.start < known.end
            };
            if counted.iter().any(is_counted) {
                continue;
            }
            counted.push((path, quote.clone()));
            let whole = source.statement(quote.start);
            let lines = |range: &std::ops::Range<usize>| {
                source.line(range.start)..=source.line(range.end.max(range.start + 1) - 1)
            };
            let (own, whole) = (lines(&quote), lines(&whole));
            let near = left.iter().enumerate().filter(|(_, p)| {
                p.path == supplier.at.path && (own.contains(&p.line) || whole.contains(&p.line))
            });
            let best =
                near.min_by_key(|(_, p)| (!own.contains(&p.line), own.start().abs_diff(p.line)));
            if let Some((at, _)) = best {
                left.remove(at);
            }
        }
        for passed in answer
            .not_suppliers
            .iter()
            .filter(|n| !n.why.trim().is_empty())
        {
            // A place that sends the value supplies it, unless it only hands on what arrives under
            // the next name.
            let hands_on =
                |p: &Place| next.is_some_and(|next| self.suppliers.has_name(&p.path, next));
            let near = left.iter().enumerate().filter(|(_, p)| {
                p.path == passed.path
                    && passed.line.abs_diff(p.line) <= NEAR
                    && !p.hands_on
                    && (!p.supplies || hands_on(p))
            });
            if let Some((at, _)) = near.min_by_key(|(_, p)| passed.line.abs_diff(p.line)) {
                left.remove(at);
            }
        }
        let left = left.iter();
        left.map(|p| {
            let more = match (p.hands_on, p.nth) {
                (true, _) => {
                    " (it hands the function itself on, so follow it from there)".to_string()
                }
                (_, 0) => String::new(),
                (_, nth) => format!(" (place {} on that line)", nth + 1),
            };
            format!("{} line {}{more}", own_words(&p.path), p.line)
        })
        .collect()
    }

    /// A file of the room, ready to be read by the checks.
    pub(super) fn source(&self, path: &str) -> Option<Source> {
        let (repo, own) = crate::two_ends::out_of_room(self.code, path)?;
        Some(Source::of(own, repo.text_of(own)?))
    }

    /// Where the code quoted from a place really stands.
    pub(super) fn stands(&self, place: &Quoted) -> Option<(Source, std::ops::Range<usize>)> {
        let source = self.source(&place.path)?;
        let (from, to) = place.lines().into_inner();
        let quote = source.find(&squeezed(&place.quote), from..to, NEAR + 1)?;
        Some((source, quote))
    }

    /// Whether the lines of a place hold what is quoted from them.
    pub(super) fn holds(&self, place: &Quoted) -> Result<(), String> {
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
        if let Some((source, there)) = self.stands(place) {
            let bare = &source.bare[there];
            let is_text = !bare.chars().any(|c| c.is_alphanumeric());
            return if is_text {
                Err(format!(
                    "{at}: `quote` is only a text, and a text proves nothing; quote the code"
                ))
            } else {
                Ok(())
            };
        }
        let lines = place.lines();
        let from = lines.start().saturating_sub(NEAR + 1);
        let count = (lines.end() + NEAR).saturating_sub(from);
        let there: Vec<&str> = text.lines().skip(from).take(count).collect();
        if squeezed(&there.join(" ")).contains(&quote) {
            Err(format!(
                "{at}: `quote` is a comment or has one in it, and a comment proves nothing; quote \
                 the code"
            ))
        } else {
            Err(format!("{at}: the quoted code does not stand there"))
        }
    }

    /// Whether the row at `path` is about the value the answer followed: its file has the first
    /// name of the way back.
    pub(super) fn is_about(&self, path: &str, hops: &[Hop]) -> bool {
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

pub(super) fn shown(place: &Quoted) -> String {
    format!(
        "{} line {}",
        own_words(&crate::name_links::cut(&place.path, 200)),
        place.line
    )
}

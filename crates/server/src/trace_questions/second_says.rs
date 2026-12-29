//! What the second reader wrote, over all its turns. A silence, a doubt and an objection that can't
//! be read all count against an answer: only a reader who says it plainly, gives a reason and shows
//! code confirms one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use super::answers::Quoted;
use super::judge::{rank, shown, Judge};
use super::proof::is_data;
use super::source::words;
use super::suppliers::runs;
use crate::ai_audit::agent_finder::AgentRun;
use crate::two_ends::own_words;

/// Fewer letters than this give no reason.
const SHORTEST_REASON: usize = 12;

/// What is asked about a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Task {
    /// Whether it can happen.
    CanHappen,
    /// What is the worst that can still happen. The text of its rule rates it, when there is one.
    Worst { rule: Option<String> },
    /// Whether the finding in this row reports the same problem.
    SameProblem { other: usize },
}

/// The word that confirms an answer to "can it happen", and to "is it the same problem".
const NEVER: &str = "cannot_happen";
const HAPPENS: &str = "can_happen";
const SAME: &str = "same_problem";
const OTHER: &str = "two_problems";
/// The word that rates what is left.
const WORST: &str = "worst";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct SecondAnswer {
    #[serde(default)]
    how: String,
    #[serde(default)]
    shown_by: Vec<Quoted>,
    /// Why the reported line alone is enough, when nothing else is quoted.
    #[serde(default)]
    only_line: String,
    #[serde(default)]
    rule_says: String,
}

/// One entry, as far as it can be read.
#[derive(Debug, Clone)]
struct Said {
    /// `answer`, in small letters. Empty when there is none.
    word: String,
    /// `severity`, in small letters.
    severity: String,
    how: String,
    /// The whole entry, or why it can't be read.
    read: Result<SecondAnswer, String>,
}

/// The worst that can still happen, for the second reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worst {
    /// `None` is nothing at all.
    pub severity: Option<String>,
    pub how: String,
    pub rule_says: String,
}

/// An answer that was confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Confirmed {
    pub shown: Vec<Quoted>,
    pub worst: Option<Worst>,
}

/// What a finding needs to be answered for.
pub(super) struct Asked<'a> {
    pub n: u32,
    pub task: &'a Task,
    /// The reported lines, by the path in the room.
    pub lines: &'a [(String, usize)],
    /// The highest rating of its rows.
    pub severity: &'a str,
}

/// Everything the second reader wrote, by the number of the finding, in the order it was written.
#[derive(Debug, Default)]
pub(super) struct Readings {
    of: BTreeMap<u32, Vec<Said>>,
    /// Entries that name no finding, and files that are no JSON: an objection in one of them may be
    /// about any finding.
    loose: Vec<Said>,
    /// What the last turn wrote that can't be read, in words for the reader.
    pub unusable: Vec<String>,
}

fn text_of(item: &Value, key: &str) -> String {
    let text = item.get(key).and_then(Value::as_str).unwrap_or_default();
    text.trim().to_ascii_lowercase().replace([' ', '-'], "_")
}

fn number_of(item: &Value) -> Option<u32> {
    let n = item.get("n")?;
    let number = n.as_u64().and_then(|n| u32::try_from(n).ok());
    number.or_else(|| n.as_str()?.trim().parse().ok())
}

/// A file that is no JSON, for the words in it that object to an answer.
fn broken(text: &str) -> Vec<Said> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let find = FIND.get_or_init(|| Regex::new(r#""(answer|severity)"\s*:\s*"([^"\n]{1,40})"#).ok());
    let hits = find.iter().flat_map(|find| find.captures_iter(text));
    hits.map(|hit| {
        let word = hit[2].trim().to_ascii_lowercase().replace([' ', '-'], "_");
        let is_answer = &hit[1] == "answer";
        Said {
            word: if is_answer {
                word.clone()
            } else {
                String::new()
            },
            severity: if is_answer { String::new() } else { word },
            how: String::new(),
            read: Err("it is not valid JSON".to_string()),
        }
    })
    .collect()
}

impl Readings {
    pub(super) fn of(runs: &[AgentRun]) -> Self {
        let mut out = Self::default();
        for run in runs {
            out.unusable.clear();
            for (path, text) in &run.outputs {
                let name = path.rsplit('/').next().unwrap_or(path);
                if name.starts_with("answers") && name.ends_with(".json") {
                    out.read(name, text);
                }
            }
        }
        out
    }

    fn read(&mut self, name: &str, text: &str) {
        let value: Value = match serde_json::from_str(text) {
            Ok(value) => value,
            Err(e) => {
                self.unusable.push(format!("{name} is not valid JSON: {e}"));
                self.loose.extend(broken(text));
                return;
            }
        };
        let Some(items) = value.get("answers").unwrap_or(&value).as_array() else {
            self.unusable
                .push(format!("{name} must hold a JSON array of answers"));
            self.loose.extend(broken(text));
            return;
        };
        for (at, item) in items.iter().enumerate() {
            let read = SecondAnswer::deserialize(item).map_err(|e| e.to_string());
            if let Err(why) = &read {
                self.unusable
                    .push(format!("answer {} of {name} cannot be used: {why}", at + 1));
            }
            let said = Said {
                word: text_of(item, "answer"),
                severity: text_of(item, "severity"),
                how: item["how"].as_str().unwrap_or_default().to_string(),
                read,
            };
            match number_of(item) {
                Some(n) => self.of.entry(n).or_default().push(said),
                None => {
                    let which = at + 1;
                    self.unusable
                        .push(format!("answer {which} of {name} has no number `n`"));
                    self.loose.push(said);
                }
            }
        }
    }

    /// What the answer to one finding still lacks, in words for the reader.
    pub(super) fn lacking(&self, judge: &Judge<'_>, asked: &Asked<'_>) -> Vec<String> {
        let n = asked.n;
        let all = self.of.get(&n).map(Vec::as_slice).unwrap_or_default();
        let Some(last) = all.last() else {
            return vec![format!("finding {n}: there is no answer")];
        };
        // What it can't tell stays open, and asking again only presses for an answer.
        let is_doubt = match asked.task {
            Task::CanHappen => last.word != NEVER && last.word != HAPPENS,
            Task::Worst { .. } => all.iter().any(Said::rates_nothing),
            Task::SameProblem { .. } => last.word != SAME,
        };
        let Ok(read) = &last.read else {
            // Named among what can't be read.
            return Vec::new();
        };
        if is_doubt {
            return Vec::new();
        }
        let lacks = last.lacks(read, judge, asked);
        lacks
            .into_iter()
            .map(|lack| format!("finding {n}: {lack}"))
            .collect()
    }

    /// Whether the reader confirms the answer that nobody showed it, or why the finding stays.
    pub(super) fn verdict(
        &self,
        judge: &Judge<'_>,
        asked: &Asked<'_>,
    ) -> Result<Confirmed, String> {
        let Some(all) = self.of.get(&asked.n).filter(|all| !all.is_empty()) else {
            return Err("a second reader gave no answer to it".to_string());
        };
        let heard = || all.iter().chain(&self.loose);
        match asked.task {
            Task::CanHappen => {
                if let Some(way) = heard().find(|said| said.word == HAPPENS) {
                    return Err(way.names_a_way());
                }
                if let Some(doubt) = all.iter().find(|said| said.word != NEVER) {
                    return Err(doubt.is_no_proof());
                }
            }
            Task::SameProblem { .. } => {
                if let Some(no) = heard().find(|said| said.word == OTHER) {
                    let how = no.reason();
                    return Err(format!("a second reader sees another problem here{how}"));
                }
                if let Some(doubt) = all.iter().find(|said| said.word != SAME) {
                    let how = doubt.reason();
                    return Err(format!(
                        "a second reader could not say that both findings are the same problem{how}"
                    ));
                }
            }
            Task::Worst { .. } => {
                if let Some(doubt) = all.iter().find(|said| said.rates_nothing()) {
                    return Err(doubt.is_no_proof());
                }
                // One without a number may be about this finding.
                let is_unread = |said: &&Said| !said.severity.is_empty() && !said.has_a_rating();
                if let Some(doubt) = self.loose.iter().find(is_unread) {
                    return Err(doubt.is_no_proof());
                }
            }
        }
        let last = &all[all.len() - 1];
        let Ok(read) = &last.read else {
            return Err("the answer of a second reader could not be read".to_string());
        };
        // The most severe word of all turns counts.
        let highest = heard()
            .filter(|said| rank(&said.severity).is_some())
            .max_by_key(|said| rank(&said.severity));
        let worst = matches!(asked.task, Task::Worst { .. }).then(|| Worst {
            severity: highest.map(|said| said.severity.clone()),
            how: highest.unwrap_or(last).how.clone(),
            rule_says: read.rule_says.clone(),
        });
        // A rating that stays needs no proof.
        let stays = highest.is_some_and(|said| rank(&said.severity) >= rank(asked.severity));
        if worst.is_none() || !stays {
            if let Some(lack) = last.lacks(read, judge, asked).first() {
                let how = last.is_no_proof();
                return Err(format!("{how} ({lack})"));
            }
        }
        Ok(Confirmed {
            shown: read.shown_by.clone(),
            worst,
        })
    }
}

impl Said {
    /// Whether its severity is one of the words that were asked for.
    fn has_a_rating(&self) -> bool {
        self.severity == "none" || rank(&self.severity).is_some()
    }

    /// Whether it says anything but how bad the worst is: "unsure", or "high, without a login".
    fn rates_nothing(&self) -> bool {
        self.word != WORST || !self.has_a_rating()
    }

    /// ": the upload route checks nothing", or nothing.
    fn reason(&self) -> String {
        let how = own_words(&crate::name_links::cut(&self.how, 300));
        match how.trim().trim_end_matches('.') {
            "" => String::new(),
            how => format!(": {how}"),
        }
    }

    fn names_a_way(&self) -> String {
        let how = self.reason();
        let at = self
            .read
            .as_ref()
            .ok()
            .and_then(|read| read.shown_by.first());
        let at = at.map_or_else(String::new, |at| format!(" ({})", shown(at)));
        format!(
            "a second reader, who saw no answer, names a way in which it can still happen{how}{at}"
        )
    }

    fn is_no_proof(&self) -> String {
        format!("a second reader could not rule it out{}", self.reason())
    }

    /// What keeps a readable entry from confirming anything.
    fn lacks(&self, read: &SecondAnswer, judge: &Judge<'_>, asked: &Asked<'_>) -> Vec<String> {
        let mut lacks = Vec::new();
        if letters(&read.how) < SHORTEST_REASON {
            lacks.push("`how` has to say why, in one sentence".to_string());
        }
        // Whether two texts mean the same problem is for the texts to show.
        if matches!(asked.task, Task::SameProblem { .. }) {
            return lacks;
        }
        let wrong = read
            .shown_by
            .iter()
            .filter_map(|at| shows_nothing(judge, at));
        lacks.extend(wrong);
        let shows = |at: &Quoted| shows_more(judge, at, asked.lines);
        if read.shown_by.is_empty() {
            lacks.push("`shown_by` needs the code that shows it, with its lines".to_string());
        } else if self.word != HAPPENS
            && !read.shown_by.iter().any(shows)
            && letters(&read.only_line) < SHORTEST_REASON
        {
            lacks.push(
                "`shown_by` has only the reported line or a word of code; quote the code that \
                 closes the way, or say in `only_line` why the reported line alone does"
                    .to_string(),
            );
        }
        if let Task::Worst { rule } = asked.task {
            let given = rank(&self.severity);
            if given.is_none() && self.severity != "none" {
                lacks.push(
                    "`severity` has to be `critical`, `high`, `medium`, `low` or `none`"
                        .to_string(),
                );
            } else if let (Some(rule), true) =
                (rule, given.is_some() && given < rank(asked.severity))
            {
                if let Err(why) = super::rating::rule_gives(rule, &read.rule_says, &self.severity) {
                    lacks.push(why.replace("`rating.rule_says`", "`rule_says`"));
                }
            }
        }
        lacks
    }
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// Why the code quoted at a place shows nothing, when it doesn't.
fn shows_nothing(judge: &Judge<'_>, at: &Quoted) -> Option<String> {
    judge.holds(at).err().or_else(|| {
        (!runs(&at.path) || is_data(&at.path))
            .then(|| format!("{} is a test, a document or a file with data", shown(at)))
    })
}

/// Words that stand in every line of code.
const EMPTY: &[&str] = &[
    "as",
    "async",
    "await",
    "class",
    "const",
    "def",
    "default",
    "else",
    "export",
    "extends",
    "fn",
    "for",
    "from",
    "func",
    "function",
    "if",
    "import",
    "in",
    "interface",
    "let",
    "new",
    "null",
    "of",
    "private",
    "pub",
    "public",
    "return",
    "static",
    "string",
    "this",
    "throw",
    "try",
    "type",
    "var",
    "void",
    "while",
];

/// Whether the quoted code has something of its own beside the reported lines.
fn shows_more(judge: &Judge<'_>, at: &Quoted, reported: &[(String, usize)]) -> bool {
    let Some((source, there)) = judge.stands(at) else {
        return false;
    };
    let last = source.line(there.end.max(there.start + 1) - 1);
    let mut own = BTreeSet::new();
    for line in source.line(there.start)..=last {
        if reported
            .iter()
            .any(|(path, n)| *path == at.path && *n == line)
        {
            continue;
        }
        let whole = source.line_range(line);
        let part = whole.start.max(there.start)..whole.end.min(there.end);
        let code = source.bare.get(part).unwrap_or_default();
        own.extend(
            words(code)
                .filter(|word| !EMPTY.contains(word))
                .map(str::to_string),
        );
    }
    own.len() > 1
}

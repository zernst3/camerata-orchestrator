//! The code's own search for the places that supply a value. The agent's answer is held against it,
//! so a sender that the agent overlooked, or was talked out of, is found.
//!
//! The search goes by the name the value arrives under: every place that sends the event or adds to
//! the queue ([`crate::name_links`]), and every line that has the name at all, also through a
//! constant. A name that is everywhere, and a kind that has no search, give [`NoSearch`]: nobody
//! may then say that every supplier was found.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use camerata_checks::extract::paths::is_test_path;
use camerata_checks::message_ends::Pattern;
use regex::Regex;

use super::answers::{By, Hop};
use crate::name_links::{self, Constants, Kind, NameLinks, Side, Word};
use crate::two_ends::RepoCode;

/// A name at more places than this is no name to search for.
const MOST_PLACES: usize = 60;

/// Why the code can't say who supplies a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoSearch(pub String);

/// A place that has the name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    /// The path in the agent's room.
    pub path: String,
    pub line: usize,
    /// Whether the code shows that it supplies the value: it sends the event or calls the
    /// function. Any other place may have the name for another reason.
    pub supplies: bool,
}

struct Repo<'a> {
    code: &'a RepoCode,
    links: NameLinks,
}

/// The code of all repositories, ready to search.
pub struct Suppliers<'a> {
    repos: Vec<Repo<'a>>,
    /// Of all repositories: a package of names is often one of its own.
    constants: Constants,
    unread: Vec<Unread>,
}

/// A file that may hold code and that the agent is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    /// Its path, repository and the reason, in words.
    pub shown: String,
    /// What stands in it, when code could read it.
    pub text: Option<String>,
}

impl<'a> Suppliers<'a> {
    pub fn new(code: &'a [RepoCode], unread: Vec<Unread>) -> Self {
        let constants = Constants::read(code.iter().flat_map(|code| &code.files));
        let repos = code.iter().map(|code| Repo {
            code,
            links: NameLinks::read_with(&code.files, &constants),
        });
        Self {
            repos: repos.collect(),
            constants,
            unread,
        }
    }

    /// The files nobody read that may supply what arrives under the name of `hop`: those that have
    /// the name, and those not even code could open.
    pub fn unread_with(&self, hop: &Hop) -> Vec<&str> {
        let Ok(name) = searched_name(hop) else {
            return Vec::new();
        };
        // An address is found by its longest word that is not filled in at run time.
        let word = match hop.kind {
            By::Address => name
                .split('/')
                .filter(|part| !part.contains(['{', ':', '[', '$', '*', '.']))
                .max_by_key(|part| part.len())
                .unwrap_or(name),
            _ => name,
        };
        let mut words = vec![word];
        words.extend(self.constants.words_of(name).iter().map(|word| word.text));
        let has = |text: &String| words.iter().any(|word| text.contains(word));
        let files = self.unread.iter();
        files
            .filter(|file| file.text.as_ref().is_none_or(has))
            .map(|file| file.shown.as_str())
            .collect()
    }

    /// The names that the file at `path` receives something under, for the sheet.
    pub fn received_in(&self, path: &str) -> Vec<Hop> {
        let mut found: Vec<Hop> = Vec::new();
        for repo in &self.repos {
            let ends = repo
                .links
                .ends()
                .filter(|end| end.side == Side::Receives && repo.code.in_room(&end.path) == path);
            for end in ends {
                let Some(name) = end.name.plain() else {
                    continue;
                };
                let kind = match end.kind {
                    Kind::Event => By::Event,
                    Kind::Queue => By::Queue,
                    Kind::Job => By::Job,
                    Kind::Address => By::Address,
                };
                let hop = Hop {
                    kind,
                    name: name.to_string(),
                };
                if !found.contains(&hop) {
                    found.push(hop);
                }
            }
        }
        found
    }

    /// Every place that may supply what arrives under the name of `hop`.
    pub fn of(&self, hop: &Hop) -> Result<BTreeSet<Place>, NoSearch> {
        let name = searched_name(hop)?;
        let mut found = BTreeSet::new();
        for repo in &self.repos {
            match hop.kind {
                By::Event | By::Queue | By::Job => {
                    repo.messages(name, &self.constants, &mut found)?
                }
                By::Function => repo.calls(name, &mut found)?,
                By::Address => repo.addresses(name, &mut found)?,
                By::Table => repo.writes(name, &mut found)?,
                By::Other => {}
            }
        }
        if found.len() > MOST_PLACES {
            return Err(NoSearch(format!(
                "the name `{name}` stands at {} places, too many to hold each against the answer",
                found.len()
            )));
        }
        Ok(found)
    }

    /// Whether the file at `path` of the room answers the address `hop`.
    pub fn answers(&self, path: &str, hop: &Hop) -> bool {
        searched_name(hop).is_ok_and(|name| {
            let mut repos = self.repos.iter();
            repos.any(|repo| {
                repo.own_path(path)
                    .is_some_and(|own| repo.answers(own, name))
            })
        })
    }

    /// Whether the file at `path` of the room has the name of `hop`.
    pub fn has_name(&self, path: &str, hop: &Hop) -> bool {
        let Ok(name) = searched_name(hop) else {
            return false;
        };
        self.repos.iter().any(|repo| {
            let Some(own) = repo.own_path(path) else {
                return false;
            };
            if hop.kind == By::Address && repo.answers(own, name) {
                return true;
            }
            let Some(text) = repo.code.text_of(own) else {
                return false;
            };
            let words = self.constants.words_of(name);
            has_word(text, last_word(hop.kind, name)) || words.iter().any(|w| uses(text, *w))
        })
    }
}

/// The last word of `Class.method`; every other name as it is.
fn last_word(kind: By, name: &str) -> &str {
    match kind {
        By::Function => name.rsplit(['.', ':', '#']).next().unwrap_or(name),
        _ => name,
    }
}

fn searched_name(hop: &Hop) -> Result<&str, NoSearch> {
    if hop.kind == By::Other {
        return Err(NoSearch(
            "the code has no search for the way the value arrives".to_string(),
        ));
    }
    let name = hop.name.trim().trim_end_matches("()");
    let name = last_word(hop.kind, name);
    if name.chars().filter(|c| c.is_alphanumeric()).count() < 3 || name.len() > 200 {
        return Err(NoSearch(
            "the name the value arrives under is too short to search for".to_string(),
        ));
    }
    Ok(name)
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Where `word` stands in `text` by itself. With a sign in the word (`file/uploaded`) the letters
/// beside it may not go on with the same kind of name.
fn words_at<'t>(text: &'t str, word: &'t str) -> impl Iterator<Item = usize> + 't {
    let is_plain = word.chars().all(in_word);
    text.match_indices(word)
        .map(|(at, _)| at)
        .filter(move |at| {
            let goes_on = |c: char| in_word(c) || (!is_plain && matches!(c, '/' | '-'));
            let before = text[..*at].chars().next_back();
            let after = text[at + word.len()..].chars().next();
            !before.is_some_and(goes_on) && !after.is_some_and(goes_on)
        })
}

pub(super) fn has_word(text: &str, word: &str) -> bool {
    words_at(text, word).next().is_some()
}

/// Where a constant is used in `text`. The key of an object is used behind a dot or in quotes: the
/// same word by itself is another name.
fn uses_at<'t>(text: &'t str, word: Word<'t>) -> impl Iterator<Item = usize> + 't {
    words_at(text, word.text)
        .filter(move |at| !word.of_an_object || text[..*at].ends_with(['.', '\'', '"']))
}

fn uses(text: &str, word: Word<'_>) -> bool {
    uses_at(text, word).next().is_some()
}

/// The lines of the imports of a file: they name what they bring in and pass nothing on.
fn import_lines(text: &str, lines: &name_links::Lines) -> BTreeSet<usize> {
    static FIND: OnceLock<Option<Regex>> = OnceLock::new();
    let find = FIND.get_or_init(|| {
        Regex::new(
            r"(?m)^\s*(?:import\b[^;=()]*?\bfrom\b|export\s*(?:type\s*)?\{[^}]*\}|import\s+\{?|from\s+\S+\s+import\s*(?:\([^)]*\))?|use\s+[\w:]+)[^\n]*",
        )
        .ok()
    });
    let hits = find.iter().flat_map(|find| find.find_iter(text));
    hits.flat_map(|hit| lines.line(hit.start())..=lines.line(hit.end().saturating_sub(1)))
        .collect()
}

/// Files that run: no test and no document.
fn runs(path: &str) -> bool {
    !is_test_path(path) && !name_links::is_text(path)
}

impl Repo<'_> {
    fn own_path<'p>(&self, in_room: &'p str) -> Option<&'p str> {
        in_room.strip_prefix(&self.code.folder)?.strip_prefix('/')
    }

    /// The lines of each file that have `name` or one of `words`, without comments, imports and
    /// `skip`.
    fn lines_with(
        &self,
        name: &str,
        words: &BTreeSet<Word<'_>>,
        skip: &BTreeSet<(&str, usize)>,
        mut each: impl FnMut(&str, usize, &str),
    ) -> Result<(), NoSearch> {
        let mut places = 0;
        for (path, text) in self.code.files.iter().filter(|(path, _)| runs(path)) {
            let constants = words.iter().flat_map(|word| uses_at(text, *word));
            let mut at: Vec<usize> = words_at(text, name).chain(constants).collect();
            if at.is_empty() {
                continue;
            }
            at.sort_unstable();
            let lines = name_links::Lines::of(text);
            let imports = import_lines(text, &lines);
            let mut numbers: Vec<usize> = at.into_iter().map(|at| lines.line(at)).collect();
            numbers.dedup();
            for line in numbers {
                let written = lines.text(text, line);
                let is_none = name_links::is_comment(written)
                    || imports.contains(&line)
                    || skip.contains(&(path.as_str(), line));
                if !is_none {
                    places += 1;
                    if places > 10 * MOST_PLACES {
                        return Err(NoSearch(
                            "the name stands at too many places to look at each".to_string(),
                        ));
                    }
                    each(path, line, written);
                }
            }
        }
        Ok(())
    }

    /// Who sends the event, adds to the queue or starts the job `name`.
    fn messages(
        &self,
        name: &str,
        constants: &Constants,
        found: &mut BTreeSet<Place>,
    ) -> Result<(), NoSearch> {
        let wanted = Pattern::text(name);
        let mut received = BTreeSet::new();
        let mut sent = BTreeSet::new();
        for end in self.links.ends().filter(|end| end.kind != Kind::Address) {
            if !end.name.overlaps(&wanted) {
                continue;
            }
            if end.side == Side::Receives {
                received.insert((end.path.as_str(), end.line));
                continue;
            }
            // A sender whose name is put together at run time may send this one.
            sent.insert((end.path.as_str(), end.line));
            found.insert(Place {
                path: self.code.in_room(&end.path),
                line: end.line,
                supplies: end.name.plain() == Some(name),
            });
        }
        let words = constants.words_of(name);
        let skip = received.union(&sent).copied().collect();
        self.lines_with(name, &words, &skip, |path, line, written| {
            // The line that gives the constant its text, and does nothing else.
            let defines = has_word(written, name)
                && !written.contains('(')
                && words.iter().any(|word| has_word(written, word.text));
            if !defines {
                found.insert(Place {
                    path: self.code.in_room(path),
                    line,
                    supplies: false,
                });
            }
        })
    }

    /// Who calls the function `name`, or hands it on.
    fn calls(&self, name: &str, found: &mut BTreeSet<Place>) -> Result<(), NoSearch> {
        let escaped = regex::escape(name);
        let defines = Regex::new(&format!(
            r"\b(?:function\*?|def|fn|func|class|interface|type)\s+{escaped}\b|\b(?:const|let|var)\s+{escaped}\s*[:=]|^\s*(?:(?:export|default|public|private|protected|static|async|override)\s+)*{escaped}\s*(?:<[^>]*>)?\([^)]*\)\s*(?::\s*[^{{]+)?\{{|^\s*{escaped}\s*[:=]\s*(?:async\s*)?(?:\(|function)"
        ));
        let calls = Regex::new(&format!(r"\b{escaped}\s*(?:<[^>()]*>)?\??\.?\("));
        let (Ok(defines), Ok(calls)) = (defines, calls) else {
            return Err(NoSearch("the name can't be searched for".to_string()));
        };
        self.lines_with(
            name,
            &BTreeSet::new(),
            &BTreeSet::new(),
            |path, line, written| {
                if !defines.is_match(written) {
                    found.insert(Place {
                        path: self.code.in_room(path),
                        line,
                        supplies: calls.is_match(written),
                    });
                }
            },
        )
    }

    /// Whether the file at `path` answers the address `name`.
    fn answers(&self, path: &str, name: &str) -> bool {
        let wanted = Pattern::text(name);
        self.links.ends().any(|end| {
            end.path == path
                && end.side == Side::Receives
                && end.kind == Kind::Address
                && name_links::addresses_meet(&end.name, &wanted)
        })
    }

    /// Who calls the address `name`, and which setting of a gateway leads there.
    fn addresses(&self, name: &str, found: &mut BTreeSet<Place>) -> Result<(), NoSearch> {
        static PATHS: OnceLock<Option<Regex>> = OnceLock::new();
        let paths = PATHS.get_or_init(|| {
            Regex::new(r"(?:https?://)?[\w.$\{}:-]*(?:/[\w.:\{}$\[\]()*-]+)+").ok()
        });
        let wanted = Pattern::text(name);
        let answered: BTreeSet<(&str, usize)> = self
            .links
            .ends()
            .filter(|end| end.kind == Kind::Address && end.side == Side::Receives)
            .map(|end| (end.path.as_str(), end.line))
            .collect();
        for end in self.links.ends() {
            if end.kind == Kind::Address
                && end.side == Side::Sends
                && name_links::addresses_meet(&end.name, &wanted)
            {
                found.insert(Place {
                    path: self.code.in_room(&end.path),
                    line: end.line,
                    supplies: false,
                });
            }
        }
        let files = self.code.files.iter();
        for (path, text) in files.filter(|(path, _)| runs(path)) {
            let lines = name_links::Lines::of(text);
            let imports = import_lines(text, &lines);
            for hit in paths.iter().flat_map(|paths| paths.find_iter(text)) {
                if !name_links::addresses_meet(&Pattern::text(hit.as_str()), &wanted) {
                    continue;
                }
                let line = lines.line(hit.start());
                let is_none = answered.contains(&(path.as_str(), line))
                    || imports.contains(&line)
                    || name_links::is_comment(lines.text(text, line));
                if !is_none {
                    found.insert(Place {
                        path: self.code.in_room(path),
                        line,
                        supplies: false,
                    });
                }
            }
        }
        Ok(())
    }

    /// Who writes to the table `name`.
    fn writes(&self, name: &str, found: &mut BTreeSet<Place>) -> Result<(), NoSearch> {
        static WRITES: OnceLock<Option<Regex>> = OnceLock::new();
        let writes = WRITES.get_or_init(|| {
            Regex::new(r"(?i)\b(?:insert|update|upsert|create|save|merge|copy|into|set)\w*\b").ok()
        });
        static SQL: OnceLock<Option<Regex>> = OnceLock::new();
        // In a file of SQL most statements are about the table and not about what is in it.
        let sql = SQL.get_or_init(|| {
            Regex::new(r"(?i)\b(?:insert\s+into|update|upsert|merge\s+into|copy|set)\b").ok()
        });
        /// A query may stand on more lines than the one with the name.
        const LINES: usize = 6;
        let mut hits = Vec::new();
        self.lines_with(name, &BTreeSet::new(), &BTreeSet::new(), |path, line, _| {
            hits.push((path.to_string(), line));
        })?;
        for (path, line) in hits {
            let text = self.code.text_of(&path).unwrap_or_default();
            let around: Vec<&str> = text
                .lines()
                .skip(line.saturating_sub(3))
                .take(LINES + 2)
                .collect();
            let around = around.join("\n");
            let writes = if path.ends_with(".sql") { sql } else { writes };
            if writes
                .as_ref()
                .is_none_or(|writes| writes.is_match(&around))
            {
                found.insert(Place {
                    path: self.code.in_room(&path),
                    line,
                    supplies: false,
                });
            }
        }
        Ok(())
    }
}

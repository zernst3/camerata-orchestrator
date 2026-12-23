//! The questions the reviewer is given: the code at both places and what to find out. What the
//! lists say about it is left out, so the reviewer has to read for itself.

use std::ops::RangeInclusive;

use camerata_api_types::app_server::{Comparison, Difference, Entry, Place, Saved, What};

use super::spelling::Spelling;
use super::{Lists, RepoCode};
use crate::app_server::rows::about::is_about;
use crate::app_server::servers::servers;

/// Where the reviewer finds the questions.
pub const SHEET_PATH: &str = "_camerata/compare/questions.md";

/// How many lines are shown before and after the lines of a place.
const AROUND: usize = 8;

/// The most lines shown of one place. The rest is read in the file.
const MOST_LINES: usize = 90;

/// A problem the review already reported that may be the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    /// Its number for the reviewer.
    pub n: u32,
    pub repo: String,
    pub path: String,
    pub line: usize,
    pub title: String,
    /// Everything it says, to see whether it names what differs.
    pub text: String,
}

/// One difference as a question.
#[derive(Debug, Clone)]
pub struct Question {
    pub n: u32,
    /// Its place in [`Comparison::differences`].
    pub difference: usize,
    pub what: What,
    /// The lines of the call in the room.
    pub call: (String, RangeInclusive<usize>),
    /// The lines of the address of the server it was compared with.
    pub server: Option<(String, RangeInclusive<usize>)>,
    /// Whether the call names a full host, so that it may be somebody else's server.
    pub names_a_host: bool,
    /// Set when the names of the two sides differ only in their spelling.
    pub spelling: Option<Spelling>,
    /// The problems it was offered.
    pub offered: Vec<u32>,
}

/// Lines of a file that stand on the sheet.
#[derive(Debug, Clone)]
pub struct Excerpt {
    pub path: String,
    pub lines: RangeInclusive<usize>,
    /// The line of the sheet that shows the first of them.
    pub at: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub text: String,
    pub questions: Vec<Question>,
    pub excerpts: Vec<Excerpt>,
}

impl Sheet {
    /// The questions for the differences at `these` places of `first`.
    pub fn of(these: &[usize], first: &Comparison, lists: &Lists<'_>, known: &[Reported]) -> Self {
        let mut sheet = Sheet::default();
        sheet.line("# Where an app and its server may not agree");
        sheet.line("");
        sheet.line("The servers:");
        for server in servers(lists.repos) {
            if let Some(code) = lists.code_of(server.repo) {
                sheet.line(&format!("- {}/", code.folder));
            }
        }
        for (n, at) in (1u32..).zip(these) {
            let difference = &first.differences[*at];
            let (Some(app), Some(server)) = (
                lists.code_of(&difference.repo),
                lists.code_of(&difference.server),
            ) else {
                continue;
            };
            sheet.question(n, *at, difference, app, server, lists, known);
        }
        sheet
    }

    fn line(&mut self, text: &str) {
        self.text.push_str(text);
        self.text.push('\n');
    }

    #[allow(clippy::too_many_arguments)]
    fn question(
        &mut self,
        n: u32,
        at: usize,
        difference: &Difference,
        app: &RepoCode,
        server: &RepoCode,
        lists: &Lists<'_>,
        known: &[Reported],
    ) {
        self.line("");
        self.line(&format!("## Question {n}"));
        self.line("");
        self.line(match difference.what {
            What::MissingAddress | What::WrongMethod => {
                "Does a server answer this call, with its address and its method?"
            }
            What::NotSent => {
                "Does this call send every name the server refuses a request without? Write \
                 `sends` for the call and `needs` for the server."
            }
            What::NotGiven => {
                "Does the server's answer hold every name the app reads from it? Write `reads` for \
                 the call and `gives` for the server."
            }
        });
        let host = lists.host_of(difference);
        self.line(&match &host {
            None => format!("The call goes to the server in {}/.", server.folder),
            Some(host) => format!(
                "The call goes to {host}. Is that the server in {}/ at all, or somebody else's? \
                 Write `host` for the call.",
                server.folder
            ),
        });
        if shares_its_lines(difference, lists) {
            let method = difference.method.as_deref().unwrap_or("");
            self.line(&format!(
                "More than one call stands on these lines. Meant is the one to {method} {}.",
                difference.address
            ));
        }
        self.line("");
        self.line("The call:");
        let call = self.code(app, &difference.place);
        let there = difference.compared_with.as_ref().map(|to| {
            self.line("");
            self.line(match difference.what {
                What::MissingAddress => "The address of that server that comes closest:",
                _ => "The address of that server:",
            });
            self.code(server, &to.place)
        });
        let same_place = |r: &&Reported| {
            let within = |repo: &str, place: &Place| {
                r.repo == repo
                    && r.path == place.path
                    && (place.line..=place.end_line).contains(&r.line)
            };
            within(&difference.repo, &difference.place)
                || difference
                    .compared_with
                    .as_ref()
                    .is_some_and(|to| within(&difference.server, &to.place))
        };
        // A name is often read or put together in another file than the call.
        let same_thing = |r: &&Reported| {
            [&difference.repo, &difference.server].contains(&&r.repo)
                && is_about(r, difference, lists.repos)
        };
        let offered: Vec<&Reported> = known
            .iter()
            .filter(|r| same_place(r) || same_thing(r))
            .collect();
        if !offered.is_empty() {
            self.line("");
            self.line("Already reported, and maybe the same:");
            for r in &offered {
                self.line(&format!("- problem {}: {}", r.n, r.title));
            }
        }
        let spelling =
            (!difference.other_spelling.is_empty()).then(|| self.spelling(difference, app, server));
        self.questions.push(Question {
            n,
            difference: at,
            what: difference.what,
            call,
            server: there,
            names_a_host: host.is_some(),
            spelling,
            offered: offered.iter().map(|r| r.n).collect(),
        });
    }

    /// Say that only the spelling differs, and ask for the places that show whether something in
    /// between changes it.
    fn spelling(&mut self, d: &Difference, app: &RepoCode, server: &RepoCode) -> Spelling {
        let spelling = Spelling::of(app, server);
        let pairs: Vec<String> = (d.names.iter().zip(&d.other_spelling))
            .map(|(one, other)| format!("`{one}` and `{other}`"))
            .collect();
        self.line("");
        self.line(&format!(
            "These names differ only in their spelling: {}. A setting, an alias, a serializer or \
             a helper around the requests may change one into the other. Find out whether one \
             does, and write `spelling` for this question.",
            pairs.join(", ")
        ));
        if !spelling.signs.is_empty() {
            self.line("Read these lines first, because they may do it:");
            for (path, line) in &spelling.signs {
                self.line(&format!("- {path}, line {line}"));
            }
        }
        spelling
    }

    /// Show the lines of a place, and what stands around them.
    fn code(&mut self, repo: &RepoCode, place: &Place) -> (String, RangeInclusive<usize>) {
        let path = repo.in_room(&place.path);
        let own = place.line..=place.end_line;
        let file = repo.files.iter().find(|(p, _)| *p == place.path);
        let lines: Vec<&str> = file.map_or_else(Vec::new, |(_, text)| text.lines().collect());
        let from = place.line.saturating_sub(AROUND).max(1);
        let to = (place.end_line + AROUND)
            .min(lines.len())
            .min(from + MOST_LINES - 1);
        self.line(&format!(
            "{path}, lines {} to {}",
            place.line, place.end_line
        ));
        self.line("```");
        let at = self.text.lines().count() + 1;
        for n in from..=to {
            self.line(&format!("{n:>5}  {}", lines[n - 1]));
        }
        self.line("```");
        if to < place.end_line {
            self.line(&format!("The rest is in the file, from line {}.", to + 1));
        }
        self.excerpts.push(Excerpt {
            path: path.clone(),
            lines: from..=to,
            at,
        });
        (path, own)
    }
}

/// Whether another call of the app's list stands on lines of this one.
fn shares_its_lines(difference: &Difference, lists: &Lists<'_>) -> bool {
    let Some(entries) = lists.repos.get(&difference.repo).and_then(Saved::read) else {
        return false;
    };
    let own = &difference.place;
    let mut there = entries.entries.iter().filter(|e| {
        let p = e.place();
        matches!(e, Entry::Call(_))
            && p.path == own.path
            && p.line <= own.end_line
            && own.line <= p.end_line
    });
    there.nth(1).is_some()
}

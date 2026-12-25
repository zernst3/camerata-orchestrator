//! The questions the reviewer is given: the code at both places and what to find out. What the
//! lists say about it is left out, so the reviewer has to read for itself.

use std::ops::RangeInclusive;

use camerata_api_types::app_server::{Comparison, Difference, Entry, Saved, What};

use super::{Lists, RepoCode};
use crate::app_server::rows::about::may_be;
use crate::app_server::servers::servers;
pub use crate::two_ends::sheet::{Reported, SHEET_PATH};
use crate::two_ends::spelling::Spelling;

/// The questions about an app and its server.
pub type Sheet = crate::two_ends::sheet::Sheet<Question>;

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
        let maybe = known.iter();
        let maybe = maybe.filter(|r| may_be(r, difference, lists.repos));
        let offered = self.offer(maybe.collect());
        let spelling = (!difference.other_spelling.is_empty()).then(|| {
            let spelling = super::spelling::of(difference, app, server);
            let names = difference.names.iter().map(String::as_str);
            let others = difference.other_spelling.iter().map(String::as_str);
            self.spelling(&names.zip(others).collect::<Vec<_>>(), &spelling);
            spelling
        });
        self.questions.push(Question {
            n,
            difference: at,
            what: difference.what,
            call,
            server: there,
            names_a_host: host.is_some(),
            spelling,
            offered,
        });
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

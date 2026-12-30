//! The one form of both ends. It names no framework and no host.

use crate::client_server::address::decoded;
use crate::client_server::server::pattern::{Part, Pattern};
use crate::client_server::server::{BasePath, Methods};
use crate::client_server::Place;
use crate::ends_notes::{pairs, Note};

use super::starts::{Start, Starts, Time};

/// A written address: its path alone. The query and the fragment may hold a key, so they are
/// dropped while reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub segments: Vec<String>,
    pub trailing_slash: bool,
}

impl Address {
    /// `None` when `path` is no plain path of an app or holds a secret.
    pub fn read(path: &str) -> Option<Self> {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        if !path.starts_with('/') || path.starts_with("//") {
            return None;
        }
        let path = decoded(path)?;
        if !camerata_secrets::detect_client_secrets(&path).is_empty() {
            return None;
        }
        let segments: Vec<String> = path
            .split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        Some(Address {
            trailing_slash: path.ends_with('/') && !segments.is_empty(),
            segments,
        })
    }

    pub fn shown(&self) -> String {
        let slash = if self.trailing_slash { "/" } else { "" };
        format!("/{}{slash}", self.segments.join("/"))
    }

    /// `/feed.xml`: may be a file, which no route shows.
    pub(crate) fn names_a_file(&self) -> bool {
        self.segments.last().is_some_and(|s| s.contains('.'))
            || self.segments.first().is_some_and(|s| s == ".well-known")
    }
}

/// Where a call goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The app in this folder, empty for the top of the repository.
    App(String),
    /// An address behind a host, or behind a setting that holds one. It is the only app of the
    /// repository when a route has the address or one almost like it.
    Perhaps { is_written: bool },
    /// A host or a setting that nothing ties to an app of the repository.
    NotProven,
}

/// One address that a schedule calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// `None` when the file does not show it.
    pub method: Option<String>,
    /// `None` when the file does not show it, or it holds a secret.
    pub address: Option<Address>,
    pub target: Target,
    /// When it calls, as the file writes it.
    pub when: Option<String>,
    /// `None` when nothing shows it.
    pub follows_redirects: Option<bool>,
    pub place: Place,
}

/// One address an app answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub methods: Methods,
    pub pattern: Pattern,
    pub place: Place,
    /// Another route has the same address, and this one answers only who asks for HTML.
    pub only_html: bool,
}

/// What a rule does with the addresses it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// It answers with another address, and the caller has to ask again.
    Redirect,
    /// It hands the request on to another address, and the caller sees nothing of it.
    HandOn,
    /// One of the two; the file does not show which.
    NotShown,
}

/// A rule in front of the routes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub from: Pattern,
    /// False when `from` is only the known start of what the rule takes.
    pub exact: bool,
    /// It holds for some requests only.
    pub conditional: bool,
    pub does: Does,
    /// Where it sends an address, as `source` and `destination` say it, when that is in the app.
    pub way: Option<(String, String)>,
    pub place: Place,
}

/// How an app wants an address to end. The other form is redirected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// Both forms are answered.
    Either,
    WithSlash(Option<Place>),
    WithoutSlash(Option<Place>),
    /// An address without a slash is answered; what one with a slash does is not shown.
    WithSlashNotShown,
    NotShown,
}

/// A part of an app that may answer more than its routes say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub below: Pattern,
    /// Starts of addresses, without the first slash, that are left out.
    pub except: Vec<String>,
    pub why: Why,
    pub place: Option<Place>,
}

/// Which addresses reach the code in front of the routes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    /// It may take more than what it gets, never less.
    pub from: Pattern,
    /// Starts of addresses, without the first slash, that are left out.
    pub except: Vec<String>,
}

/// Code that sees a request before a route does and may answer it by itself, such as a check that
/// sends whoever isn't signed in to the login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Front {
    pub gates: Vec<Gate>,
    pub place: Place,
}

/// One app that is deployed by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub folder: String,
    pub routes: Vec<Route>,
    pub rules: Vec<Rule>,
    pub opens: Vec<Open>,
    pub fronts: Vec<Front>,
    /// What every address of the app starts with.
    pub prefix: BasePath,
    pub ending: Ending,
    /// `/Orders` and `/orders` are one address.
    pub any_case: bool,
}

/// A file that may name schedules and is not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotRead {
    pub place: Place,
    pub why: Why,
}

/// Both ends of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ends {
    pub calls: Vec<Call>,
    pub apps: Vec<App>,
    /// Rules that the host applies in front of the app in a folder.
    pub host_rules: Vec<(String, Rule)>,
    /// The ending that the host asks for in front of the app in a folder.
    pub host_endings: Vec<(String, Ending)>,
    pub not_read: Vec<NotRead>,
    /// What schedules start by a name.
    pub starts: Vec<Start>,
    /// The times that could be read.
    pub times: Vec<Time>,
}

/// Why something is not compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    AddressNotShown,
    TargetNotProven,
    NoServer,
    NoRoute,
    FileDamaged,
    AnotherForm,
    FormNotRead,
    WrittenInCode,
    ListCutOff,
    PartNotRead,
    MayBeRewritten,
    OtherServer,
    PrefixNotShown,
    OutsidePrefix,
    EndingNotShown,
    MayBeAFile,
    OnlyCatchAll,
    MethodNotShown,
    CallMethodNotShown,
    RedirectMayBeFollowed,
    MayAnswerFirst,
    CalledTwice,
    FrameworkNotRead,
    MadeInBuild,
    PageAnswersToo,
    MoreThanOneFits,
    NameNotShown,
    MadeWhileItRuns,
    NotLookedAt,
    MayBeOfAPackage,
    MayBeRegistered,
    OtherProgram,
}

impl Why {
    /// The reason in words. Always a fixed text, so nothing of a file can get out through it.
    pub fn words(self) -> &'static str {
        match self {
            Why::AddressNotShown => "the file doesn't show the address",
            Why::TargetNotProven => "nothing shows that the address belongs to this repo",
            Why::NoServer => "the folder of the schedule holds no server that can be read",
            Why::NoRoute => "no route of the server could be read",
            Why::FileDamaged => "the file could not be read",
            Why::AnotherForm => "the list of schedules has a form that is not read",
            Why::FormNotRead => "schedules stand there in a form that is not read yet",
            Why::WrittenInCode => "the schedules are written in code that is not read",
            Why::ListCutOff => "not every file of the repo was looked at",
            Why::PartNotRead => "a part of the server that may answer the address is not read",
            Why::MayBeRewritten => "a rule may send the address somewhere else",
            Why::OtherServer => "the app holds another server that is not read",
            Why::PrefixNotShown => "the code doesn't show what every address starts with",
            Why::OutsidePrefix => "the address lies outside the app's own part",
            Why::EndingNotShown => "the code doesn't show whether an address ends with a slash",
            Why::MayBeAFile => "the address may name a file",
            Why::OnlyCatchAll => "only a route that takes every address answers it",
            Why::MethodNotShown => "the route doesn't show which methods it takes",
            Why::CallMethodNotShown => "the file doesn't show which method the schedule uses",
            Why::RedirectMayBeFollowed => {
                "the address is redirected, and nothing shows whether the schedule follows that"
            }
            Why::CalledTwice => "another schedule calls the same address at the same time",
            Why::FrameworkNotRead => "the framework is set up in a way that is not read",
            Why::MadeInBuild => {
                "the answer may be made when the app is built, so a schedule starts nothing"
            }
            Why::PageAnswersToo => "a page at the same address answers whoever asks for HTML",
            Why::MoreThanOneFits => {
                "more than one route fits the address, and one of them doesn't take the method"
            }
            Why::NameNotShown => "the file doesn't show the name of what the schedule starts",
            Why::MadeWhileItRuns => "what the schedule starts may be made while it runs",
            Why::NotLookedAt => "tests and built files are not among the files that are looked at",
            Why::MayBeOfAPackage => "an installed package may bring the command",
            Why::MayBeRegistered => "the code may give tasks a name in a way that is not followed",
            Why::OtherProgram => "the task may belong to a program outside this repo",
            Why::MayAnswerFirst => "code in front of the routes may answer the address first",
        }
    }
}

/// What makes the caller ask again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again {
    /// The app wants a slash at the end, and the address has none.
    SlashMissing,
    /// The app wants no slash at the end, and the address has one.
    SlashTooMany,
    /// A redirect rule takes the address.
    Rule,
}

/// How a call and the routes differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// No route has the address. The other place is the nearest one.
    NoRoute,
    /// The route does not take the method.
    Method { taken: Vec<String> },
    /// The address is redirected, and a schedule does not follow that.
    Redirected(Again),
    /// The address fits a route once the app's prefix is put in front. Whether the host does that
    /// itself is not shown, so this is a question and no certain fault.
    PrefixLeftOut { prefix: String },
    /// A page and a server file share the address, and only the page would answer the method. It
    /// answers whoever asks for HTML, and nothing shows how a schedule asks.
    OnlyPage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub kind: Kind,
    pub address: String,
    pub method: Option<String>,
    /// The schedule.
    pub at: Place,
    /// The other end. `None` when no line stands for it, such as a missing route with no other
    /// near it.
    pub other: Option<Place>,
}

impl Difference {
    /// Whether a person has to look, because the files alone do not decide it.
    pub fn is_held(&self) -> bool {
        matches!(self.kind, Kind::PrefixLeftOut { .. } | Kind::OnlyPage)
    }

    /// The difference in words. Always a fixed text.
    pub fn words(&self) -> &'static str {
        match &self.kind {
            Kind::NoRoute => "no route has the address of the schedule",
            Kind::Method { .. } => "the route doesn't take the method of the schedule",
            Kind::Redirected(_) => {
                "the address is redirected, and the schedule doesn't follow that"
            }
            Kind::PrefixLeftOut { .. } => {
                "the address fits a route only behind the prefix of the app, and nothing shows \
                 whether the host puts it in front"
            }
            Kind::OnlyPage => {
                "the server file at the address doesn't take the method of the schedule, and the \
                 page beside it answers only who asks for HTML; nothing shows whether the \
                 schedule does"
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCompared {
    pub address: Option<String>,
    pub why: Why,
    pub at: Place,
    /// The code that is the reason.
    pub because_of: Option<Place>,
}

/// The result for one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Comparison {
    pub calls: usize,
    pub agree: usize,
    pub differences: Vec<Difference>,
    pub not_compared: Vec<NotCompared>,
    /// What a person should know about calls that agree: code in front that may refuse them, or a
    /// page that may answer instead.
    pub beside: Vec<NotCompared>,
    pub not_read: Vec<NotRead>,
    /// What schedules start by a name, and the times.
    pub starts: Starts,
}

impl Comparison {
    /// What could not be said, one line for each cause.
    pub fn notes(&self) -> Vec<Note> {
        let calls = self.not_compared.iter().chain(&self.beside);
        let calls = calls.chain(&self.starts.not_compared);
        // The schedule itself, and what it can't be judged for.
        let calls = calls.map(|n| {
            let others = n.because_of.iter().cloned().collect();
            (n.why.words(), n.at.clone(), others)
        });
        let files = self.not_read.iter();
        let files = files.map(|n| (n.why.words(), n.place.clone(), Vec::new()));
        pairs(calls.chain(files))
    }
}

/// Whether `pattern` takes the written `segments`.
pub(crate) fn takes(pattern: &Pattern, segments: &[String], any_case: bool) -> bool {
    // `reach[i]`: the parts so far may have taken the first `i` segments.
    let mut reach = vec![false; segments.len() + 1];
    reach[0] = true;
    for part in &pattern.0 {
        let mut next = vec![false; segments.len() + 1];
        for from in (0..=segments.len()).filter(|i| reach[*i]) {
            let one = segments.get(from);
            match part {
                Part::Text(text) => {
                    let same = one
                        .is_some_and(|s| s == text || (any_case && s.eq_ignore_ascii_case(text)));
                    if same {
                        next[from + 1] = true;
                    }
                }
                Part::One if one.is_some() => next[from + 1] = true,
                Part::One => {}
                Part::Optional => {
                    next[from] = true;
                    if one.is_some() {
                        next[from + 1] = true;
                    }
                }
                Part::Many => next[from + 1..].fill(true),
                Part::ManyOrNone => next[from..].fill(true),
            }
        }
        reach = next;
    }
    reach.last().copied().unwrap_or_default()
}

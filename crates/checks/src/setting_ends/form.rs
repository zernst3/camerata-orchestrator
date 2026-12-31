//! The one form of both ends. It names no framework and holds no value.

use std::collections::{BTreeMap, BTreeSet};

use crate::client_server::Place;
use crate::ends_notes::{pairs, Note};

/// Why a name that only the example has is worth a note, and no more than that.
const UNUSED: &str = "an example file names it, and no file we read uses it";
/// The same for a name that a script, an example or a workflow uses.
const ONLY_BESIDE: &str =
    "an example file names it, and only code for tools, examples or workflows uses it";

/// The same for a name that the code has as a word, so it may still mean it.
const ONLY_WRITTEN: &str =
    "an example file names it, and the code writes the name, and no line we read asks for it";

/// The same for a name that may be made of parts.
const MAYBE_MADE: &str =
    "a file names it, and the code asks for it only if it puts that name together while it runs";

/// The same for a name that a program of the app is given.
const UNUSED_AT_START: &str = "a file that starts the app names it, and no file we read uses it";

/// The same for a name that a program gets which nothing shows to be the app.
const LIKE_ONE_OF_THE_APP: &str = "a program that may not be the app gets it, and the code reads \
    a name that is like it";

/// The same for a name that stands in one line of the repository.
const ODD_AT_START: &str =
    "a program gets it, no other line of the repo has this name, and one that \
    is nearly the same is known";

/// The same for a name that the code asks for and can do without.
const OWN_VALUE: &str =
    "the code has a value of its own for it, and no file names the setting, so a \
    wrong name would show nowhere";

/// The same for a name in the list of a page.
const UNUSED_ON_PAGE: &str = "a page lists it, and no file we read uses it";

/// The longest name that is taken for one.
const MAX_NAME: usize = 80;

/// The name of a setting: capitals, digits and underscores. Anything else is not kept, because a
/// line of a key can stand where a name is expected.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SettingName(String);

impl SettingName {
    pub fn read(text: &str) -> Option<Self> {
        let is_name = text.len() <= MAX_NAME
            && text.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
            && text.chars().any(|c| c.is_ascii_uppercase())
            && text
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            && camerata_secrets::detect_client_secrets(text).is_empty();
        is_name.then(|| SettingName(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the code does when a setting is missing, as far as one place shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    /// A tool sets it by itself.
    Given,
    /// It takes another value, or the setting only switches something.
    CanDoWithout,
    /// It uses the setting as it is. What happens without it is not shown.
    Needed,
    /// It stops without the setting, somewhere on its way.
    Must,
    /// It doesn't start without the setting.
    ToStart,
}

/// How near two names are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Near {
    /// One letter is wrong, or the words are parted another way. Nobody means a second setting.
    Slip,
    /// Two spellings of one name: the same words in another order, `URL` and `URI`.
    Spelling,
    /// One has a word or two more, a plural, or a word cut short. It may be a setting of its own,
    /// as `AWS_REGION` is beside `AWS_S3_REGION`.
    Similar,
    /// The first and the last word are the same: `SHOP_API_KEY` and `SHOP_SECRET_KEY`.
    SameEnds,
    /// Only their first words are the same, and on each side this is the one name left over.
    LeftOver,
}

/// One place where the code reads a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub name: SettingName,
    pub need: Need,
    /// The folder of the package that reads it, empty for the top of the repository.
    pub unit: String,
    pub place: Place,
}

/// What sets a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A file that shows a person what to set.
    Example,
    /// A line of such a file that is commented out: it names the setting, and asks for nothing.
    ExampleComment,
    /// A committed file with values, in a package without an example.
    EnvFile,
    /// The list of a README, in a package without an example.
    Page,
    /// A file that runs the app and gives it a value.
    Deployment,
    /// A file that runs one of several programs of the app. The setting may not be there for all.
    Started,
    /// The same, and the right name stands beside it.
    StartedToo,
    /// A line of a README that has no list of settings.
    PageLine,
    /// A workflow, for the code of the repository that it runs.
    Workflow,
    /// The code itself, for itself or for a program it starts.
    Code,
}

/// One place that sets a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    pub name: SettingName,
    pub kind: Kind,
    pub unit: String,
    pub place: Place,
}

/// Something that may read or set any name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotRead {
    pub place: Place,
    pub why: Why,
}

/// Both ends of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ends {
    pub reads: Vec<Read>,
    pub sets: Vec<Set>,
    pub not_read: Vec<NotRead>,
    /// Packages with a file that would name their settings: an example, a compose or a deploy file.
    pub described: BTreeSet<String>,
    /// The lines that give a setting to a program of somebody else: the password of a database.
    pub of_others: BTreeSet<(String, u32)>,
    /// Names of the system that files set, and no code of the app reads.
    pub of_the_system: Vec<Set>,
    /// The folders of images of other programs, such as a database.
    pub stores: Vec<String>,
    /// Names that only one file has, which reads them, each with a setting of other files that is nearly
    /// the same.
    pub lone: BTreeSet<(SettingName, SettingName)>,
    /// `A: ${B}` in a file that starts something: the name that gets a value, and the one it is taken
    /// from.
    pub handed_on: BTreeSet<(SettingName, SettingName)>,
    /// What a program stops without and a comment of the same file tells to set.
    pub told_in_code: BTreeSet<SettingName>,
    /// Names that only the code has which asks for them, each with the one name of an example that nothing
    /// uses and that differs in one word.
    pub but_one_word: BTreeSet<(SettingName, SettingName)>,
    /// What each program gets that a file starts or builds, whoever reads it.
    pub started: Vec<Vec<(SettingName, Place)>>,
    /// Those of them that stand nowhere else, and are nearly another name that the repository or an
    /// image everybody knows has.
    pub odd_starts: Vec<(SettingName, Place)>,
    /// What programs get that nothing shows to be the app, or another one.
    pub given: Vec<Set>,
    /// Names that stand as a word in a file that may set them and that no reader knows.
    pub elsewhere: BTreeSet<SettingName>,
    /// Those of them that get a value there. A line that only hands a name on, `A: ${A}`, or lists
    /// it for a person to set gives none.
    pub valued: BTreeSet<SettingName>,
    /// Where each of them stands, with a value if a place has one.
    pub set_in: BTreeMap<SettingName, Place>,
    /// Lines that give a program of the app a setting. `A: ${A}` there doesn't use the name.
    pub handed: BTreeSet<(String, u32)>,
    /// Files that start a program, each with the top folders of the code that reads what they give.
    pub starts: BTreeSet<(String, String)>,
    /// Lines that give a setting to a program that is surely built from the repository, each with the
    /// files and folders whose code the program has. None of them, when the image may hold another one.
    pub own_starts: BTreeMap<(String, u32), Vec<String>>,
    /// Names that stand as a word in any code or any other file that may use them.
    pub used: BTreeSet<SettingName>,
    /// Those of them that code only writes: as a key, in a text, as a word of its own. No line may take
    /// the value there.
    pub only_written: BTreeSet<SettingName>,
    /// Names that only a tool beside the app, a workflow or an example uses.
    pub used_beside: BTreeSet<SettingName>,
    /// Names that only test code uses.
    pub used_by_tests: BTreeSet<SettingName>,
    /// Those of them that a test asks for, and that no test sets.
    pub asked_by_tests: BTreeSet<SettingName>,
    /// Names that some code may put together out of parts: `f"MAIL_{key}"`.
    pub put_together: BTreeSet<SettingName>,
    /// Those of them whose other part stands in no file, so only a value from outside makes them.
    pub from_outside: BTreeSet<SettingName>,
    /// The names that any page lists or shows with a value.
    pub on_pages: BTreeSet<SettingName>,
    /// Names of an example file that something else than the code may read.
    pub may_read: BTreeMap<SettingName, Reader>,
    /// The names of the project, in small letters and without signs.
    pub projects: BTreeSet<String>,
    /// Names that the code reads and nothing sets, each with a word that stands nowhere else, one
    /// letter off a name in the example.
    pub odd: BTreeSet<SettingName>,
    /// Names of [`Self::may_read`] that a page only tells to set, and names of nobody else who reads
    /// them.
    pub documented: BTreeSet<SettingName>,
    /// Names that the code reads and a page has, when there is any name like that.
    pub in_text: BTreeSet<SettingName>,
    /// Pairs of a name that the code reads and one that a file sets, which differ in one letter of a
    /// short word, when the repository has both words.
    pub two_words: BTreeSet<(SettingName, SettingName)>,
    /// Names that nothing uses and that are like one the code writes as a word.
    pub like_a_word: BTreeSet<SettingName>,
    /// Longer names that a file with settings may use for a setting, each with the setting.
    pub also: BTreeMap<SettingName, SettingName>,
    /// Code whose names stand nowhere as a word may use any.
    pub any_name: bool,
    /// Files that are loaded only when somebody wants what is in them.
    pub on_demand: BTreeSet<String>,
}

/// Why something is not compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    NameNotShown,
    WritesNotShown,
    HandedOnWhole,
    FileNotRead,
    FormNotRead,
    ValueNotClosed,
    NothingSetsIt,
    StopsSomewhere,
    OnlyElsewhere,
    SetElsewhere,
    SimilarName,
    StandsOnce,
    BothWritten,
    NamesHidden,
    ListCutOff,
}

impl Why {
    /// The reason in words. Always a fixed text, so nothing of a file can get out through it.
    pub fn words(self) -> &'static str {
        match self {
            Why::NameNotShown => "the code puts the name together while it runs",
            Why::WritesNotShown => "the code sets settings without showing their names",
            Why::HandedOnWhole => "all settings are handed to code that is not followed",
            Why::FileNotRead => "a file, or a part of it, could not be read",
            Why::FormNotRead => "settings are read in a form that is not read yet",
            Why::ValueNotClosed => "a value in the example file has no end",
            Why::NothingSetsIt => "nothing in the files sets it, and a host may",
            Why::StopsSomewhere => {
                "a part of the code stops without it, and the example file doesn't name it"
            }
            Why::OnlyElsewhere => "only an example file of another part of the repo names it",
            Why::SetElsewhere => "the code or another file may set it",
            Why::SimilarName => {
                "another place names a similar setting, and no file we read uses it"
            }
            Why::StandsOnce => {
                "only the code that asks for it has the name, and other files have nearly the same one"
            }
            Why::BothWritten => {
                "another place names a similar setting, and the code writes both names"
            }
            Why::NamesHidden => "a part that is not read may use or set the name",
            Why::ListCutOff => "not every file of the repo was looked at",
        }
    }
}

/// The example file names another spelling of what the code reads, and no file
/// that is read uses that one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherName {
    pub read: SettingName,
    pub at: Vec<Place>,
    pub set: SettingName,
    pub set_at: Place,
    pub kind: Kind,
    pub near: Near,
    /// The code stops somewhere without the setting.
    pub stops: bool,
    /// The code has the name in the example too.
    pub is_written: bool,
    /// Only a tool beside the app uses the name in the example.
    pub is_of_a_tool: bool,
    /// What else may read the name in the example file.
    pub may_read: Option<MayRead>,
}

impl OtherName {
    /// Whether a person has to decide.
    pub fn is_held(&self) -> bool {
        self.may_read.is_some()
    }

    pub fn words(&self) -> String {
        if self.kind == Kind::Code {
            return "other code sets another spelling of it, and no file we read uses that one"
                .to_string();
        }
        let how = match self.near {
            Near::Slip | Near::Spelling => "another spelling",
            Near::Similar => "a similar setting",
            Near::SameEnds => "a setting that begins and ends the same",
            Near::LeftOver => return self.words_of_two(),
        };
        let what = match self.kind {
            Kind::Page => "the list on the page",
            Kind::PageLine => "the page",
            Kind::EnvFile => "the file with the settings",
            Kind::Deployment | Kind::Started | Kind::StartedToo => "the file that runs the app",
            Kind::Workflow => "the workflow",
            Kind::Example | Kind::ExampleComment | Kind::Code => "the example file",
        };
        let may = self.may_read.map_or("", MayRead::words);
        let who = match (self.is_written, self.is_of_a_tool) {
            (_, true) => "only code for tools, examples or workflows uses it",
            (true, _) => "nothing we read sets this one",
            _ => "no file we read uses it",
        };
        format!("{what} names {how}, and {who}{may}")
    }

    /// That one name is left over on each side doesn't show that both are one, so each half is said by
    /// itself. The words are true in both cases.
    fn words_of_two(&self) -> String {
        let first = match self.stops {
            true => "the code stops without the first, and no file sets it",
            false => "no file sets the first",
        };
        let may = self.may_read.map_or("", MayRead::words);
        format!("{first}; no file we read uses the second, so it may be another name for the first{may}")
    }
}

/// What may read a setting though no code of the app names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MayRead {
    /// An installed package.
    Package,
    /// A program in an image that gets the whole file of settings.
    Image,
    /// A page has a sentence about the setting.
    Page,
    /// The code itself, beside the name that is like it.
    Code,
}

/// See [`Ends::may_read`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reader {
    pub by: MayRead,
    /// This very name is known to be read. Otherwise only its first word points there, and nothing
    /// reads such a name with a mistake in it.
    pub is_known: bool,
}

impl MayRead {
    fn words(self) -> &'static str {
        match self {
            MayRead::Package => "; an installed package may read it by itself",
            MayRead::Image => "; an image that gets the whole file may read it by itself",
            MayRead::Page => "; a page of the repo has a sentence about it",
            MayRead::Code => "; the code reads both names, and they may be two settings",
        }
    }
}

/// A setting that the code can't do without, that no file sets and the example file of its package
/// doesn't name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub name: SettingName,
    pub at: Vec<Place>,
    /// The program doesn't start without it. Otherwise the example file names nearly all others.
    pub to_start: bool,
}

impl Missing {
    pub fn words(&self) -> &'static str {
        match self.to_start {
            true => "the program stops without it as soon as this file is loaded, and no file sets it or \
                 names it in an example",
            false => "the code stops there without it, no file sets it, and the example file, which names \
                 nearly every other setting, doesn't name it",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCompared {
    pub name: SettingName,
    pub why: Why,
    pub at: Vec<Place>,
    /// The name in the example file that is like this one.
    pub similar: Option<Set>,
    /// What may set it.
    pub set_in: Option<Place>,
}

/// The result for one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Comparison {
    /// Different names each package reads.
    pub names: usize,
    pub agree: usize,
    /// Names that a tool sets by itself.
    pub given: usize,
    /// Names nothing sets and the code can do without.
    pub not_needed: usize,
    pub other_names: Vec<OtherName>,
    pub missing: Vec<Missing>,
    pub not_compared: Vec<NotCompared>,
    /// Names the example file leaves out, and nothing shows that the code stops without them. That
    /// is known, and seldom a fault: most example files name only what a person has to set.
    pub left_out: Vec<NotCompared>,
    /// Names of a package without a file that would name its settings: nothing is said of them.
    pub not_stated: usize,
    /// What an example file names and no file that is read uses. No fault by itself: a framework
    /// or a package may read it, as `next start` reads `PORT`.
    pub set_and_not_used: Vec<Set>,
    /// What an example file names, and the code only writes.
    pub only_written: Vec<Set>,
    /// What a file names, and code that puts names together may ask for.
    pub maybe_made: Vec<Set>,
    /// What an example names and only a tool beside the app uses.
    pub only_beside: Vec<Set>,
    /// What a program gets that may not be the app, like a name that the code reads.
    pub like_one_of_the_app: Vec<Set>,
    /// Those of them that a file could name, because the package has one that names its settings.
    pub with_own_value: Vec<Place>,
    /// What a program gets under a name that stands once and is nearly another one.
    pub odd_starts: Vec<Place>,
    pub not_read: Vec<NotRead>,
}

impl Comparison {
    /// What could not be said, one line for each cause.
    pub fn notes(&self) -> Vec<Note> {
        let open = self
            .not_compared
            .iter()
            .chain(&self.left_out)
            .filter_map(|n| {
                let others = n.similar.iter().map(|s| &s.place).chain(&n.set_in);
                Some((
                    n.why.words(),
                    n.at.first()?.clone(),
                    others.cloned().collect(),
                ))
            });
        let not_read = self
            .not_read
            .iter()
            .map(|n| (n.why.words(), n.place.clone(), Vec::new()));
        // The other half of a pair that is held stands beside it.
        let is_in_pair = |s: &&Set| self.other_names.iter().any(|o| o.set_at == s.place);
        let unused = self.set_and_not_used.iter().filter(|s| !is_in_pair(s));
        let unused = unused.map(|s| {
            let words = match s.kind {
                Kind::Started | Kind::StartedToo => UNUSED_AT_START,
                Kind::Page | Kind::PageLine => UNUSED_ON_PAGE,
                _ => UNUSED,
            };
            (words, s.place.clone(), Vec::new())
        });
        // A pair of names says more.
        let is_similar = |s: &&Set| {
            let mut pairs = self.not_compared.iter().filter_map(|n| n.similar.as_ref());
            pairs.any(|o| o.name == s.name)
        };
        let written = self.only_written.iter();
        let written = written.filter(|s| !is_in_pair(s) && !is_similar(s));
        let written = written.map(|s| (ONLY_WRITTEN, s.place.clone(), Vec::new()));
        let is_said = |s: &&Set| self.set_and_not_used.iter().any(|o| o.place == s.place);
        let made = self.maybe_made.iter();
        let made = made.filter(|s| !is_in_pair(s) && !is_similar(s) && !is_said(s));
        let made = made.map(|s| (MAYBE_MADE, s.place.clone(), Vec::new()));
        let beside = self.only_beside.iter();
        let beside = beside.filter(|s| !is_in_pair(s) && !is_similar(s));
        let beside = beside.map(|s| (ONLY_BESIDE, s.place.clone(), Vec::new()));
        let like = self.like_one_of_the_app.iter();
        let like = like.filter(|s| !is_in_pair(s) && !is_said(s));
        let like = like.map(|s| (LIKE_ONE_OF_THE_APP, s.place.clone(), Vec::new()));
        let is_said = |at: &&Place| {
            let mut unused = self.set_and_not_used.iter();
            let mut like = self.like_one_of_the_app.iter();
            let mut pairs = self.other_names.iter().map(|o| &o.set_at);
            let open = self.not_compared.iter().chain(&self.left_out);
            let mut open = open.filter_map(|n| n.similar.as_ref());
            unused.any(|s| s.place == **at)
                || like.any(|s| s.place == **at)
                || pairs.any(|o| o == *at)
                || open.any(|s| s.place == **at)
        };
        let odd = self.odd_starts.iter().filter(|at| !is_said(at));
        let odd = odd.map(|at| (ODD_AT_START, at.clone(), Vec::new()));
        let own_value = self.with_own_value.iter();
        let own_value = own_value.map(|at| (OWN_VALUE, at.clone(), Vec::new()));
        pairs(
            open.chain(not_read)
                .chain(unused)
                .chain(written)
                .chain(made)
                .chain(beside)
                .chain(like)
                .chain(odd)
                .chain(own_value),
        )
    }
}

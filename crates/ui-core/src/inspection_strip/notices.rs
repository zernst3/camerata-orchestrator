//! The notice line under the strip: which notice it shows and how many more there are.

use camerata_api_types::features::SWITCHED_OFF_SENTENCE;

use super::{count, money, Completeness, Run};

/// What the run itself has to say. Only [`in_order`] and [`notice_line`] make one, from the
/// [`Run`], so a paused, failed, stopped or incomplete run never comes without its notice.
#[derive(Clone, Debug, PartialEq)]
pub struct RunNotice(About);

#[derive(Clone, Debug, PartialEq)]
enum About {
    /// It waits at its spend limit and goes on only when a person says so.
    Paused { limit_usd: Option<f64> },
    /// It ended without a result.
    Failed { reason: String },
    /// It ended before every part ran. What was finished is kept.
    Stopped { can_resume: bool },
    /// Something of it did not run. 0 when what is missing is not counted in parts.
    Incomplete { missing_parts: usize },
}

/// Opens Status, where the button that spends money stands with what it costs and what holds it
/// ([`resume_holds`](super::resume_holds)).
const RUN_WHAT_REMAINS: &str = "Run what remains";

impl RunNotice {
    fn of(run: &Run) -> Option<Self> {
        let about = match run {
            Run::Paused { limit_usd, .. } => About::Paused {
                limit_usd: *limit_usd,
            },
            Run::Failed { reason, .. } => About::Failed {
                reason: reason.clone(),
            },
            Run::Stopped { can_resume, .. } => About::Stopped {
                can_resume: *can_resume,
            },
            Run::Finished {
                completeness: Completeness::Incomplete { missing_parts, .. },
                ..
            } => About::Incomplete {
                missing_parts: *missing_parts,
            },
            Run::NotRun
            | Run::Running { .. }
            | Run::Finished {
                completeness: Completeness::Complete,
                ..
            } => return None,
        };
        Some(Self(about))
    }

    fn text(&self) -> String {
        match &self.0 {
            About::Paused { limit_usd: None } => {
                "The inspection is paused at the spend limit.".to_string()
            }
            About::Paused {
                limit_usd: Some(usd),
            } => format!(
                "The inspection is paused at the spend limit of {}.",
                money(*usd)
            ),
            About::Failed { reason } => because("The inspection failed", reason),
            About::Stopped { .. } => {
                "The inspection stopped before it finished. What was finished is kept.".to_string()
            }
            About::Incomplete { missing_parts: 0 } => "The inspection is incomplete.".to_string(),
            About::Incomplete { missing_parts } => format!(
                "The inspection is incomplete: {} did not finish.",
                count(*missing_parts, "part", "parts")
            ),
        }
    }

    fn button(&self) -> Option<&'static str> {
        match self.0 {
            About::Paused { .. } => Some("Decide"),
            About::Failed { .. } => None,
            About::Stopped { can_resume } => can_resume.then_some(RUN_WHAT_REMAINS),
            About::Incomplete { .. } => Some("Show what is missing"),
        }
    }
}

/// Something a person must not miss on the Inspection screen, the most serious first.
///
/// A `reason` is the text the server or the disk gave. It ends the notice's sentence.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// The run is paused, failed, stopped or incomplete.
    OfRun(RunNotice),
    /// The review by AI did not run.
    ReviewDidNotRun { reason: String },
    /// The saved review could not be read, so nothing is saved over it.
    SavedReviewUnreadable,
    /// The saved draft has not been read yet, so nothing is saved.
    DraftNotRead { reason: String },
    /// The decision store could not be read, so what is on screen may lack decisions.
    DecisionsNotRead,
    /// The last decisions are not stored yet, because the server does not answer.
    DecisionsNotSent,
    /// The store refused a change, or the change gave way to a newer one: its own sentence.
    ChangeNotSaved { sentence: String },
    /// The draft of the rules could not be saved.
    DraftNotSaved { reason: String },
    /// The run has given no answer for this many minutes.
    NoAnswer { minutes: u64 },
    /// The model provider asks the run to wait.
    ProviderAsksToWait,
    /// An earlier inspection is open. It cannot be changed.
    ReadOnly,
    /// Repositories of the project are not linked to a folder on this machine.
    NotLinked { repos: usize },
    /// The source of a repository is gone, so it cannot be inspected.
    SourceBlocked { sentence: String },
    /// Proposing the rules failed.
    ProposeFailed { reason: String },
    /// Rules whose rows are in more than one view, so their counts cannot be trusted.
    CountsNotCertain { rules: usize },
    /// Rules that contradict each other between repositories.
    RulesContradict { rules: usize },
    /// A message or a compliance warning of the inspection: its own sentence.
    FromInspection { sentence: String },
    /// Another saved inspection of this project than the one on screen never finished.
    UnfinishedInspection {
        /// Whether this app can go on with it.
        can_resume: bool,
    },
    /// The screen asked for belongs to a part that is switched off.
    ScreenSwitchedOff,
}

impl Notice {
    /// Its place in the order: lower is more serious. First what waits for a person or has no
    /// result, then work that may be lost, then a run that hangs, then everything else. A stopped run
    /// stands behind what has to be put right before the rest of it can run.
    fn rank(&self) -> u8 {
        match self {
            Self::OfRun(RunNotice(About::Stopped { .. })) => 13,
            Self::OfRun(_) => 0,
            Self::ReviewDidNotRun { .. } => 1,
            Self::SavedReviewUnreadable => 2,
            Self::DraftNotRead { .. } => 3,
            Self::DecisionsNotRead => 4,
            Self::DecisionsNotSent => 5,
            Self::ChangeNotSaved { .. } => 6,
            Self::DraftNotSaved { .. } => 7,
            Self::NoAnswer { .. } => 8,
            Self::ProviderAsksToWait => 9,
            Self::ReadOnly => 10,
            Self::NotLinked { .. } => 11,
            Self::SourceBlocked { .. } => 12,
            Self::ProposeFailed { .. } => 14,
            Self::CountsNotCertain { .. } => 15,
            Self::RulesContradict { .. } => 16,
            Self::FromInspection { .. } => 17,
            Self::UnfinishedInspection { .. } => 18,
            Self::ScreenSwitchedOff => 19,
        }
    }

    /// What it says, on one line.
    pub fn text(&self) -> String {
        match self {
            Self::OfRun(notice) => notice.text(),
            Self::ReviewDidNotRun { reason } => because("The AI review did not run", reason),
            Self::SavedReviewUnreadable => {
                "Your saved review could not be read, so this review is not being saved."
                    .to_string()
            }
            Self::DraftNotRead { reason } => because(
                "Nothing is saved until your saved draft has been read",
                reason,
            ),
            Self::DecisionsNotRead => {
                "Your saved decisions could not be read, so some may be missing here.".to_string()
            }
            Self::DecisionsNotSent => {
                "Your last decisions are not stored yet. Keep the app open.".to_string()
            }
            Self::DraftNotSaved { reason } => because("The draft was not saved", reason),
            Self::NoAnswer { minutes } => format!(
                "The inspection has given no answer for {}.",
                count(
                    usize::try_from(*minutes).unwrap_or(usize::MAX),
                    "minute",
                    "minutes"
                )
            ),
            Self::ProviderAsksToWait => {
                "The model provider asks to wait. The inspection goes on by itself.".to_string()
            }
            Self::ReadOnly => "This is an earlier inspection. It is read only.".to_string(),
            Self::NotLinked { repos } => format!(
                "{} not linked to a folder on this machine.",
                if *repos == 1 {
                    "1 repository is".to_string()
                } else {
                    format!("{} are", count(*repos, "repository", "repositories"))
                }
            ),
            Self::ProposeFailed { reason } => because("No rules could be proposed", reason),
            Self::CountsNotCertain { rules } => format!(
                "{} in more than one view, so the counts are not certain.",
                rules_are(*rules)
            ),
            Self::RulesContradict { rules } => format!(
                "{} set differently in different repositories.",
                rules_are(*rules)
            ),
            Self::ChangeNotSaved { sentence }
            | Self::SourceBlocked { sentence }
            | Self::FromInspection { sentence } => one_line(sentence),
            Self::UnfinishedInspection { .. } => {
                "An earlier inspection of this project did not finish.".to_string()
            }
            Self::ScreenSwitchedOff => SWITCHED_OFF_SENTENCE.to_string(),
        }
    }

    /// The button it carries, or `None` when there is nothing to press.
    pub fn button(&self) -> Option<&'static str> {
        match self {
            Self::OfRun(notice) => notice.button(),
            Self::ReviewDidNotRun { .. } => Some("Show what is missing"),
            Self::DecisionsNotRead | Self::ProposeFailed { .. } => Some("Retry"),
            Self::ReadOnly => Some("Open latest"),
            Self::NotLinked { .. } => Some("Link repo"),
            Self::UnfinishedInspection { can_resume } => can_resume.then_some(RUN_WHAT_REMAINS),
            Self::SavedReviewUnreadable
            | Self::DraftNotRead { .. }
            | Self::DecisionsNotSent
            | Self::ChangeNotSaved { .. }
            | Self::DraftNotSaved { .. }
            | Self::NoAnswer { .. }
            | Self::ProviderAsksToWait
            | Self::SourceBlocked { .. }
            | Self::CountsNotCertain { .. }
            | Self::RulesContradict { .. }
            | Self::FromInspection { .. }
            | Self::ScreenSwitchedOff => None,
        }
    }
}

/// The line under the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeLine {
    /// The most serious notice.
    pub text: String,
    /// The button of that notice.
    pub button: Option<&'static str>,
    /// "and 2 more", when there are more.
    pub more: Option<String>,
}

/// What the run has to say and the `others`, the most serious first. Two of the same kind keep the
/// order they came in.
pub fn in_order(run: &Run, others: &[Notice]) -> Vec<Notice> {
    let mut sorted: Vec<Notice> = RunNotice::of(run)
        .map(Notice::OfRun)
        .into_iter()
        // One handed back from an earlier call may be about a run that has gone on since.
        .chain(
            others
                .iter()
                .filter(|n| !matches!(n, Notice::OfRun(_)))
                .cloned(),
        )
        .collect();
    sorted.sort_by_key(Notice::rank);
    sorted
}

/// The line, or `None` when there is nothing to say and no line is drawn.
pub fn notice_line(run: &Run, others: &[Notice]) -> Option<NoticeLine> {
    let notices = in_order(run, others);
    let (first, more) = notices.split_first()?;
    Some(NoticeLine {
        text: first.text(),
        button: first.button(),
        more: (!more.is_empty()).then(|| format!("and {} more", more.len())),
    })
}

/// "1 rule is" or "3 rules are".
fn rules_are(n: usize) -> String {
    let verb = if n == 1 { "is" } else { "are" };
    format!("{} {verb}", count(n, "rule", "rules"))
}

/// `what: reason.`, or `what.` when no reason came. A reason that ends in a mark of its own gets no
/// second one.
fn because(what: &str, reason: &str) -> String {
    let reason = one_line(reason);
    match reason.trim_end_matches('.') {
        "" => format!("{what}."),
        why if why.ends_with(['?', '!', '\u{2026}']) => format!("{what}: {why}"),
        why => format!("{what}: {why}."),
    }
}

/// The text without line breaks, so the notice stays one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

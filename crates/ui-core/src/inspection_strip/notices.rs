//! The notice line under the strip: which notice it shows and how many more there are.

use camerata_api_types::features::SWITCHED_OFF_SENTENCE;

use super::{count, money};

/// Something a person must not miss on the Inspection screen, the most serious first.
///
/// A `reason` is the text the server or the disk gave. It ends the notice's sentence.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// The run waits at its spend limit and goes on only when a person says so.
    PausedAtLimit { limit_usd: Option<f64> },
    /// The inspection ended without a result.
    Failed { reason: String },
    /// Parts of the inspection did not finish. 0 when what is missing is not counted in parts.
    Incomplete { missing_parts: usize },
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
    /// A saved inspection of this project never finished.
    UnfinishedInspection,
    /// The screen asked for belongs to a part that is switched off.
    ScreenSwitchedOff,
}

impl Notice {
    /// Its place in the order: lower is more serious. First what waits for a person or has no
    /// result, then work that may be lost, then a run that hangs, then everything else.
    fn rank(&self) -> u8 {
        match self {
            Self::PausedAtLimit { .. } => 0,
            Self::Failed { .. } => 1,
            Self::Incomplete { .. } => 2,
            Self::ReviewDidNotRun { .. } => 3,
            Self::SavedReviewUnreadable => 4,
            Self::DraftNotRead { .. } => 5,
            Self::DecisionsNotRead => 6,
            Self::DecisionsNotSent => 7,
            Self::ChangeNotSaved { .. } => 8,
            Self::DraftNotSaved { .. } => 9,
            Self::NoAnswer { .. } => 10,
            Self::ProviderAsksToWait => 11,
            Self::ReadOnly => 12,
            Self::NotLinked { .. } => 13,
            Self::SourceBlocked { .. } => 14,
            Self::ProposeFailed { .. } => 15,
            Self::CountsNotCertain { .. } => 16,
            Self::RulesContradict { .. } => 17,
            Self::FromInspection { .. } => 18,
            Self::UnfinishedInspection => 19,
            Self::ScreenSwitchedOff => 20,
        }
    }

    /// What it says, on one line.
    pub fn text(&self) -> String {
        match self {
            Self::PausedAtLimit { limit_usd: None } => {
                "The inspection is paused at the spend limit.".to_string()
            }
            Self::PausedAtLimit {
                limit_usd: Some(usd),
            } => format!(
                "The inspection is paused at the spend limit of {}.",
                money(*usd)
            ),
            Self::Failed { reason } => because("The inspection failed", reason),
            Self::Incomplete { missing_parts: 0 } => "The inspection is incomplete.".to_string(),
            Self::Incomplete { missing_parts } => format!(
                "The inspection is incomplete: {} did not finish.",
                count(*missing_parts, "part", "parts")
            ),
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
            Self::UnfinishedInspection => {
                "An earlier inspection of this project did not finish.".to_string()
            }
            Self::ScreenSwitchedOff => SWITCHED_OFF_SENTENCE.to_string(),
        }
    }

    /// The button it carries, or `None` when there is nothing to press.
    pub fn button(&self) -> Option<&'static str> {
        match self {
            Self::PausedAtLimit { .. } => Some("Decide"),
            Self::Incomplete { .. } | Self::ReviewDidNotRun { .. } => Some("Show what is missing"),
            Self::DecisionsNotRead | Self::ProposeFailed { .. } => Some("Retry"),
            Self::ReadOnly => Some("Open latest"),
            Self::NotLinked { .. } => Some("Link repo"),
            Self::Failed { .. }
            | Self::SavedReviewUnreadable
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
            | Self::UnfinishedInspection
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

/// Every notice, the most serious first. Two of the same kind keep the order they came in.
pub fn in_order(notices: &[Notice]) -> Vec<&Notice> {
    let mut sorted: Vec<&Notice> = notices.iter().collect();
    sorted.sort_by_key(|notice| notice.rank());
    sorted
}

/// The line, or `None` when there is nothing to say and no line is drawn.
pub fn notice_line(notices: &[Notice]) -> Option<NoticeLine> {
    let first = notices.iter().min_by_key(|notice| notice.rank())?;
    let others = notices.len() - 1;
    Some(NoticeLine {
        text: first.text(),
        button: first.button(),
        more: (others > 0).then(|| format!("and {others} more")),
    })
}

/// "1 rule is" or "3 rules are".
fn rules_are(n: usize) -> String {
    let verb = if n == 1 { "is" } else { "are" };
    format!("{} {verb}", count(n, "rule", "rules"))
}

/// `what: reason.`, or `what.` when no reason came. The reason brings its own full stop or none.
fn because(what: &str, reason: &str) -> String {
    let reason = one_line(reason);
    match reason.trim_end_matches('.') {
        "" => format!("{what}."),
        why => format!("{what}: {why}."),
    }
}

/// The text without line breaks, so the notice stays one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

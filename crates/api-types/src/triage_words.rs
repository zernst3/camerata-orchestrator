//! What each word of the triage table means and what to do about it: one plain sentence a word.
//!
//! This is the ONE list. The table's hover texts, the table of words in the user guide
//! (`docs/USER_GUIDE.md`, "Every word of the table", which a test compares with [`all_words`]) and
//! the words the chat assistant is given for a row ([`words_on_row`]) all read it. The matches are
//! exhaustive, so a new reason, marker or hold does not compile without a sentence, and the tests
//! walk every closed list.
//!
//! These are app texts only. The meanings the group reviewer's prompt gives the same reasons
//! (`camerata_server::ai_audit::group_review`) and the reasons' names in the client files are
//! texts of their own and are not read from here.
//!
//! Style: plain English for a tired reader, one sentence, no dash and no comma before the last
//! "and" of a list. "You" is the person at the table. The two AI reviewers are always called the
//! first and the second AI reviewer, never "the reviewer" alone. A sentence is true for every row
//! that shows its word: it names a reviewer only where nothing but that reviewer sets the word.

use crate::audit::{FindingKind, UNSPECIFIED_KIND_TAG};
use crate::flag_words::flag_words;
use crate::review::{EscalationReason, EscalationState, OutlierReason, PossibleFalsePositive};
use crate::review_view::{HoldReason, Marker, SamePlaceView, SiteRow};

/// The part of the table a word belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WordPlace {
    Column,
    Stage1,
    Effort,
    Confidence,
    Kind,
    Escalation,
    Outlier,
    /// A Stage 2 cell with nothing in it.
    Stage2Empty,
    Marker,
    Hold,
    Flag,
}

impl WordPlace {
    /// Every part, in the order the guide lists them.
    pub const ALL: [WordPlace; 11] = [
        Self::Column,
        Self::Stage1,
        Self::Effort,
        Self::Confidence,
        Self::Kind,
        Self::Escalation,
        Self::Outlier,
        Self::Stage2Empty,
        Self::Marker,
        Self::Hold,
        Self::Flag,
    ];

    /// Where a person sees the word.
    pub fn title(self) -> &'static str {
        match self {
            Self::Column => "Column head",
            Self::Stage1 => "Stage 1, first part",
            Self::Effort => "Stage 1, second part",
            Self::Confidence => "Confidence",
            Self::Kind => "Kind",
            Self::Escalation => "Stage 2, why to look at it",
            Self::Outlier => "Stage 2, differs from its group",
            Self::Stage2Empty => "Stage 2, empty cell",
            Self::Marker => "Marker",
            Self::Hold => "Why a row is held",
            Self::Flag => "Flag on a text",
        }
    }
}

/// One word and its sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub place: WordPlace,
    /// The word as the screen shows it.
    pub word: String,
    pub sentence: &'static str,
}

impl Word {
    fn new(place: WordPlace, word: impl Into<String>, sentence: &'static str) -> Self {
        Self {
            place,
            word: word.into(),
            sentence,
        }
    }
}

// ── The column heads ──────────────────────────────────────────────────────────────────────

/// A column whose head has a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnWord {
    Kind,
    Stage1,
    Stage2,
    /// Not a column of the one table: the value is part of the Stage 1 hover and the detail.
    Confidence,
}

impl ColumnWord {
    pub const ALL: [ColumnWord; 4] = [Self::Kind, Self::Stage1, Self::Stage2, Self::Confidence];

    /// The head as the screen shows it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Kind => "Kind",
            Self::Stage1 => "Stage 1",
            Self::Stage2 => "Stage 2",
            Self::Confidence => "Confidence",
        }
    }

    pub fn sentence(self) -> &'static str {
        match self {
            Self::Kind => {
                "What sort of row this is, for example a fault (Defect) or a place that departs \
                 from the standard used for its rule (Deviation)."
            }
            Self::Stage1 => {
                "What the first AI reviewer said about this place alone: if the problem is real (Y \
                 yes, N no, ? not sure) and then how much work the fix is."
            }
            Self::Stage2 => {
                "Why a person should look at this row or how it differs from its group, as the \
                 second AI reviewer or the engine saw it."
            }
            Self::Confidence => {
                "How sure the first AI reviewer or the engine is that the problem is real, which \
                 you see when you point at Stage 1."
            }
        }
    }
}

// ── Stage 1 ───────────────────────────────────────────────────────────────────────────────

/// What Stage 1 said about a place: is the problem real.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage1Answer {
    Yes,
    No,
    Unclear,
    Unread,
}

impl Stage1Answer {
    pub const ALL: [Stage1Answer; 4] = [Self::Yes, Self::No, Self::Unclear, Self::Unread];

    /// The answer of [`crate::review_view::Stage1View::real`].
    pub fn of(real: &str) -> Self {
        match real {
            "yes" => Self::Yes,
            "no" => Self::No,
            "unclear" => Self::Unclear,
            _ => Self::Unread,
        }
    }

    /// The answer as the Stage 1 column shows it.
    pub fn mark(self) -> &'static str {
        match self {
            Self::Yes => "Y",
            Self::No => "N",
            Self::Unclear => "?",
            Self::Unread => "unread",
        }
    }

    pub fn sentence(self) -> &'static str {
        match self {
            Self::Yes => {
                "The first AI reviewer says the problem is real, so decide what to do about it."
            }
            Self::No => {
                "The first AI reviewer says this is not a real problem, so read its reason and \
                 rule the row out if you agree."
            }
            Self::Unclear => {
                "The first AI reviewer is not sure the problem is real, so read the code before \
                 you decide."
            }
            Self::Unread => {
                "The first AI reviewer did not read this row, so judge it from the code yourself."
            }
        }
    }

    /// The confidence that says no more than the answer itself.
    fn usual_confidence(self) -> Option<&'static str> {
        match self {
            Self::Yes => Some("high"),
            Self::No => Some("disputed"),
            Self::Unclear => Some("needs-review"),
            Self::Unread => None,
        }
    }
}

/// The three sizes of a fix.
pub const EFFORTS: [&str; 3] = ["low", "medium", "high"];

/// What the size of the fix means. It is the word an operator takes for the severity.
pub fn effort_sentence(effort: &str) -> Option<&'static str> {
    Some(match effort {
        "low" => "Low is the work and not the severity, so expect a small fix.",
        "medium" => "Medium is the work and not the severity, so plan some time for the fix.",
        "high" => "High is the work and not the severity, so plan the fix as a task of its own.",
        _ => return None,
    })
}

/// The confidence values a row can have.
pub const CONFIDENCES: [&str; 3] = ["high", "needs-review", "disputed"];

pub fn confidence_sentence(confidence: &str) -> Option<&'static str> {
    Some(match confidence {
        "high" => "The review found no doubt that the problem is real, so start from that.",
        "needs-review" => {
            "Something about this row is uncertain, for example because it is test code, so look \
             at the code yourself."
        }
        "disputed" => {
            "The row was reported but the first AI reviewer does not believe it, so check it \
             before you confirm it."
        }
        _ => return None,
    })
}

// ── Kind ──────────────────────────────────────────────────────────────────────────────────

/// The kinds of a row by tag ([`FindingKind::tag_or_unspecified`]).
pub const KINDS: [&str; 6] = [
    "defect",
    "deviation",
    "convention_observed",
    "no_convention",
    "not_assessed",
    UNSPECIFIED_KIND_TAG,
];

/// The screen's label and the sentence of a kind tag. A tag of no known kind reads as unspecified.
pub fn kind_word(tag: &str) -> (&'static str, &'static str) {
    match tag {
        "defect" => (
            "Defect",
            "This row reports a fault and not a matter of style, so decide if and when it is fixed.",
        ),
        "deviation" => (
            "Deviation",
            "This place departs from the standard this inspection used for the rule, so decide if \
             it should follow.",
        ),
        "convention_observed" => (
            "Convention observed",
            "This tells what the codebase does and reports no fault, so there is nothing to fix \
             here.",
        ),
        "no_convention" => (
            "No convention",
            "No single standard is set for this rule here, so choose one if it matters.",
        ),
        "not_assessed" => (
            "Not assessed",
            "This check gave no answer, so do not read it as a clean result.",
        ),
        _ => (
            "Unspecified",
            "The engine did not say what sort of row this is, so judge it by its text.",
        ),
    }
}

// ── Stage 2 ───────────────────────────────────────────────────────────────────────────────

/// What an empty Stage 2 cell means. The cell is also empty when the second reviewer never read the
/// row (no group review, a rule it failed for, a row added by hand), so it is no clean result.
pub const STAGE2_EMPTY: &str =
    "The second AI reviewer left no remark in this column or did not read the row, so judge it by \
     the rest of the row and the code.";

/// What an empty Stage 2 cell means when the second reviewer rated the severity one step off, which
/// puts the row on no list. The detail shows both ratings.
pub const STAGE2_OTHER_SEVERITY: &str =
    "The second AI reviewer gave another severity than the first AI reviewer, so open the row and \
     compare the two ratings.";

/// Why the row is on the list of rows to look at. The engine puts rows there too: a severity a
/// floor raised (`ConflictingVerdicts`), a quote that was not found (`EvidenceUnverified`) and a
/// row whose problem another rule covers (`RuleMisfit`). Those three name no reviewer.
pub fn escalation_sentence(reason: EscalationReason) -> &'static str {
    match reason {
        EscalationReason::UnauthenticatedReach => {
            "Someone who is not signed in can reach this, so decide it first."
        }
        EscalationReason::SecretExposure => {
            "A password, a key or another secret is exposed, so decide it early and have the \
             secret replaced."
        }
        EscalationReason::DataLoss => {
            "This can delete or damage data, so decide it before the smaller problems."
        }
        EscalationReason::CrossTenant => {
            "One customer can reach the data of another, so decide it before the smaller problems."
        }
        EscalationReason::AuthorizationBypass => {
            "Someone can do more than their role allows, so look for the permission check that is \
             missing."
        }
        EscalationReason::Injection => {
            "Text from outside can run as a command or a query, so check where that text comes \
             from."
        }
        EscalationReason::ConflictingVerdicts => {
            "Two judgments of this row do not agree, for example on its severity, so read the \
             reason and decide which one is right."
        }
        EscalationReason::LikelyFalseAlarmAtHighSeverity => {
            "It sounds serious but may be a false alarm, so check that it is real before you \
             confirm it."
        }
        EscalationReason::OutlierInGroup => {
            "It differs from its group in a way a person should judge, so decide this row on its \
             own."
        }
        EscalationReason::RuleMisfit => {
            "The rule does not suit what was found here, so rule this row out unless it shows a \
             problem that no other row has."
        }
        EscalationReason::EvidenceUnverified => {
            "The quoted code was not found in the file, so open the file before you decide."
        }
        EscalationReason::NeedsMoreCode => {
            "The answer lies in code the AI reviewers did not see, so open that code before you \
             decide."
        }
    }
}

pub fn outlier_sentence(reason: OutlierReason) -> &'static str {
    match reason {
        OutlierReason::SeverityRaiseHeld => {
            "The first AI reviewer wanted a higher severity but the old one was kept, so check \
             which one is right."
        }
        OutlierReason::DifferentObject => {
            "It is about another thing than the rest of its group, for example another table or \
             page, so decide it on its own."
        }
        OutlierReason::DifferentConstruct => {
            "The code is written another way than in the rest of its group, so check that the \
             same fix works here."
        }
        OutlierReason::OnlySiteInFile => {
            "It is the only row of its group in this file, so look at the file before you decide \
             it with the group."
        }
        OutlierReason::Stage2Outlier => {
            "It does not belong with its group for a reason not on this list, so read the \
             reviewer's own words and decide it alone."
        }
        OutlierReason::PreconditionAdded => {
            "The explanation adds a condition that the code does not show, so check if that \
             condition is true."
        }
        OutlierReason::UnverifiedName => {
            "The names in the explanation and in the code do not match, so check them before you \
             trust the text."
        }
        OutlierReason::FixUngrounded => FIX_UNGROUNDED,
        OutlierReason::Contradiction => CONTRADICTION,
        OutlierReason::EvidenceUnverified => {
            "The quoted code was not found in the file, so check this row before you decide its \
             group."
        }
        OutlierReason::InTestCode => {
            "It is in test code and not in the app itself, so decide if it matters at all."
        }
        OutlierReason::CouldBeIntentional => {
            "Someone may have written it this way on purpose, so find out before you confirm it."
        }
        OutlierReason::MethodologyLeak => {
            "The text tells how the problem was found and not what is wrong, so reword it before \
             a client reads it."
        }
    }
}

// ── Markers and holds ─────────────────────────────────────────────────────────────────────

/// The marker as its chip starts. A chip can add a date, a line or a rule.
pub fn marker_label(marker: Marker) -> &'static str {
    match marker {
        Marker::Held => "held",
        Marker::CheckOpen => "Check open",
        Marker::PossibleFalsePositive => PossibleFalsePositive::TERM,
        Marker::Escalated => "ESC",
        Marker::Candidate => "candidate",
        Marker::OverBudget => "over",
        Marker::Outlier => "outlier",
        Marker::NewSinceDecision => "new since",
        Marker::Stale => "stale",
        Marker::Moved => "moved",
        Marker::PossibleDuplicate => SamePlaceView::TERM,
        Marker::Carried => "carried",
        Marker::Edited => "edited",
    }
}

/// What the marker says and what to do. The engine sets most markers without a reviewer, so none
/// of these sentences says who set it.
pub fn marker_sentence(marker: Marker) -> &'static str {
    match marker {
        Marker::Held => "This row stops the export, so decide it before you make the package.",
        Marker::CheckOpen => {
            "How severe this row is depends on a check nobody has made yet, so make it and write \
             the answer here."
        }
        Marker::PossibleFalsePositive => {
            "There is a reason to doubt this row, so check that it is real before you confirm it."
        }
        Marker::Escalated => {
            "This row is on the list of rows a person should look at, so decide the rows with \
             this mark first."
        }
        Marker::Candidate => {
            "This row is worth a look but the list of rows to look at was full without it, so \
             take it after those."
        }
        Marker::OverBudget => {
            "The list of rows to look at was full but this place may not be left out, so decide \
             it with the others on the list."
        }
        Marker::Outlier => {
            "Something sets this row apart from its group and a group decision can leave it out, \
             so decide it on its own."
        }
        Marker::NewSinceDecision => {
            "This row came after you decided its group, so it needs a decision of its own."
        }
        Marker::Stale => {
            "An earlier decision or edit no longer fits this row, so apply it again, discard it \
             or decide anew."
        }
        Marker::Moved => {
            "The code of this row changed place since the earlier inspection, so check that it \
             still shows the problem."
        }
        Marker::PossibleDuplicate => {
            "It may be the same problem as another row, so compare the two before you decide both."
        }
        Marker::Carried => {
            "Another row at this place covers this rule, so decide it there unless you want to \
             decide this rule alone."
        }
        Marker::Edited => {
            "Someone changed a text or a value of this row by hand, so open it to see what \
             changed."
        }
    }
}

/// The two chips that are no [`Marker`].
pub const ALSO_MATCH_LABEL: &str = "also match";
pub const ALSO_MATCH: &str =
    "Other rules found something at this place too, so a decision here can cover them as well.";
pub const ADDED_LABEL: &str = "added";
pub const ADDED: &str =
    "Someone added this row by hand because the engine did not report it, so decide it like any \
     other row.";

pub fn hold_sentence(reason: HoldReason) -> &'static str {
    match reason {
        HoldReason::JunkContent => {
            "The text of this row is broken or empty, so correct it or rule the row out."
        }
        HoldReason::EvidenceUnverified => {
            "The quoted code was not found near this line, so open the file and decide if the \
             problem is there."
        }
        HoldReason::RestoredWithoutDecision => {
            "You put this row back after the engine threw it out, so now decide it."
        }
        HoldReason::SplitOutWithoutDecision => {
            "This row was split from a problem you ruled out, so it needs a decision of its own."
        }
        HoldReason::CheckUnfinished => {
            "The check of this row was saved or taken back only in part, so open the row and \
             finish it."
        }
        HoldReason::MergedWithoutDecision => {
            "This row is merged into another but nobody gave a reason, so confirm the merge or \
             undo it."
        }
        HoldReason::EngineCheckNoWithoutCorrection => {
            "You said No to this row in the Engine Check, so correct it or decide it."
        }
        HoldReason::CriticalWithoutDecision => {
            "This row is critical and has no decision yet, so decide it before you export."
        }
        HoldReason::HighWithoutDecision => {
            "This row is rated high and has no decision yet, so decide it before you export."
        }
        HoldReason::UnsureWithoutDecision => {
            "Something about this row is uncertain, for example because it is test code, so read \
             the code and decide."
        }
    }
}

// ── Flags ─────────────────────────────────────────────────────────────────────────────────

const FIX_UNGROUNDED: &str =
    "The fix names something that is not in the code, so correct the fix before a client reads it.";
const CONTRADICTION: &str =
    "The fix asks for something the explanation says is already done, so correct one of the two.";
const FIELD_METHODOLOGY: &str =
    "This text tells how the problem was found, so reword it or the client package leaves it out.";
const FIELD_JUNK: &str =
    "This text is broken or empty, so write it anew or the client package leaves it out.";

/// The sentence of a flag this build does not know.
pub const UNKNOWN_FLAG: &str =
    "A check found something odd in this text, so read it before a client does.";

/// Every flag that is a name of its own, with its sentence.
const FLAGS: [(&str, &str); 10] = [
    (
        "summary_omits_member",
        "The place named here differs from its group and the summary does not say so, so open \
         that row and decide it on its own.",
    ),
    (
        "summary_count_mismatch",
        "The number in the summary is not the number of rows, so trust the rows and correct the \
         summary.",
    ),
    (
        "read_in_part",
        "Part of the second AI reviewer's answer was lost, so read the rows of this rule \
         yourself.",
    ),
    (
        "precondition_added",
        "The explanation adds a condition that the finding does not have, so check the code and \
         correct the explanation.",
    ),
    (
        "unverified_name",
        "The finding names something that the explanation leaves out, so check that both are \
         about the same code.",
    ),
    ("fix_ungrounded", FIX_UNGROUNDED),
    ("contradiction", CONTRADICTION),
    (
        "methodology_leak",
        "The fix tells how the problem was found, so write what to change in its place.",
    ),
    (
        "placeholder_wording",
        "The text looks unfinished, so read it and rewrite it if something is missing.",
    ),
    (
        "placeholder_finding_phrase",
        "The explanation calls this row a stand-in, so check that there is a real problem.",
    ),
];

/// The texts of a group a flag can be about, and the two checks on them.
const FIELDS: [&str; 5] = ["label", "cause", "summary", "why_business", "why_technical"];
const FIELD_CHECKS: [(&str, &str); 2] = [
    ("methodology_leak", FIELD_METHODOLOGY),
    ("junk_text", FIELD_JUNK),
];

/// The sentence of a flag by its stored name (`summary_omits_member:<key>`); `None` for a flag
/// this build does not know.
pub fn flag_sentence(flag: &str) -> Option<&'static str> {
    let mut parts = flag.splitn(3, ':').map(str::trim);
    let name = parts.next().unwrap_or_default();
    if FIELDS.contains(&name) {
        let check = parts.next().unwrap_or_default();
        return find(&FIELD_CHECKS, check);
    }
    find(&FLAGS, name)
}

fn find(list: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    list.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// The sentence of a flag the server already put into words ([`flag_words`]): the review views
/// send words and no names. A flag in words starts with the words its bare name has, except the
/// two whose words change with their argument.
pub fn flag_sentence_of_words(words: &str) -> &'static str {
    if words.contains(", but the inspection has ") {
        return flag_sentence("summary_count_mismatch").unwrap_or(UNKNOWN_FLAG);
    }
    if words.starts_with("The group review of this rule could be read only in part") {
        return flag_sentence("read_in_part").unwrap_or(UNKNOWN_FLAG);
    }
    let of_a_field = FIELDS.iter().flat_map(|field| {
        FIELD_CHECKS
            .iter()
            .map(move |(c, s)| (format!("{field}:{c}"), *s))
    });
    FLAGS
        .iter()
        .map(|(name, s)| (name.to_string(), *s))
        .chain(of_a_field)
        .find(|(flag, _)| words.starts_with(&flag_words(flag)))
        .map_or(UNKNOWN_FLAG, |(_, s)| s)
}

/// A flag in words with its sentence, for a hover: the sentence first, then the flag itself.
pub fn flag_hover(words: &str) -> String {
    format!("{}\n{words}", flag_sentence_of_words(words))
}

// ── The whole list, and the words on one row ──────────────────────────────────────────────

/// A phrase as a cell shows it, with a capital.
pub fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Every word of the table with its sentence, in the order the guide lists them.
pub fn all_words() -> Vec<Word> {
    use WordPlace as P;
    let mut all: Vec<Word> = Vec::new();
    all.extend(ColumnWord::ALL.map(|c| Word::new(P::Column, c.label(), c.sentence())));
    all.extend(Stage1Answer::ALL.map(|a| Word::new(P::Stage1, a.mark(), a.sentence())));
    all.extend(EFFORTS.iter().filter_map(|e| effort_word(e)));
    all.extend(CONFIDENCES.iter().filter_map(|c| confidence_word(c)));
    all.extend(KINDS.map(kind_entry));
    all.extend(EscalationReason::ALL.map(escalation_word));
    all.extend(OutlierReason::ALL.map(outlier_word));
    all.push(Word::new(P::Stage2Empty, "(empty)", STAGE2_EMPTY));
    all.push(Word::new(
        P::Stage2Empty,
        "(empty, another severity in the detail)",
        STAGE2_OTHER_SEVERITY,
    ));
    all.extend(Marker::PRECEDENCE.map(marker_word));
    all.push(Word::new(P::Marker, ALSO_MATCH_LABEL, ALSO_MATCH));
    all.push(Word::new(P::Marker, ADDED_LABEL, ADDED));
    all.extend(HoldReason::ALL.map(hold_word));
    all.extend(
        FLAGS
            .iter()
            .map(|(n, s)| Word::new(P::Flag, flag_words(n), s)),
    );
    all.push(Word::new(
        P::Flag,
        "The summary (or another text) says how the problem was found",
        FIELD_METHODOLOGY,
    ));
    all.push(Word::new(
        P::Flag,
        "The summary (or another text) cannot be shown to a client",
        FIELD_JUNK,
    ));
    all
}

fn effort_word(effort: &str) -> Option<Word> {
    effort_sentence(effort).map(|s| Word::new(WordPlace::Effort, effort, s))
}

fn confidence_word(confidence: &str) -> Option<Word> {
    confidence_sentence(confidence).map(|s| Word::new(WordPlace::Confidence, confidence, s))
}

fn kind_entry(tag: &str) -> Word {
    let (label, sentence) = kind_word(tag);
    Word::new(WordPlace::Kind, label, sentence)
}

fn escalation_word(r: EscalationReason) -> Word {
    Word::new(
        WordPlace::Escalation,
        capitalised(r.phrase()),
        escalation_sentence(r),
    )
}

fn outlier_word(r: OutlierReason) -> Word {
    Word::new(
        WordPlace::Outlier,
        capitalised(r.phrase()),
        outlier_sentence(r),
    )
}

fn marker_word(m: Marker) -> Word {
    Word::new(WordPlace::Marker, marker_label(m), marker_sentence(m))
}

fn hold_word(h: HoldReason) -> Word {
    Word::new(WordPlace::Hold, h.phrase(), hold_sentence(h))
}

/// The words of the Stage 1 cell of `row`: the answer, the effort and the confidence when it says
/// more than the answer (a row in test code is unsure whatever the answer was).
pub fn stage1_words(row: &SiteRow) -> Vec<Word> {
    let answer = Stage1Answer::of(&row.stage1.real);
    let mut words = vec![Word::new(
        WordPlace::Stage1,
        answer.mark(),
        answer.sentence(),
    )];
    if answer == Stage1Answer::Unread {
        return words;
    }
    words.extend(row.stage1.effort.as_deref().and_then(effort_word));
    words.extend(
        row.stage1
            .confidence
            .as_deref()
            .filter(|c| answer.usual_confidence() != Some(c))
            .and_then(confidence_word),
    );
    words
}

/// The words of the Stage 2 cell of `row`: the escalation reason, else the outlier reason, as the
/// cell shows one of the two. Empty when the cell is empty.
pub fn stage2_word(row: &SiteRow) -> Option<Word> {
    escalation_of(row)
        .map(escalation_word)
        .or_else(|| outlier_of(row).map(outlier_word))
}

/// The escalation reason the screens show for `row`: none when it is no candidate.
pub fn escalation_of(row: &SiteRow) -> Option<EscalationReason> {
    row.stage2
        .as_ref()
        .filter(|s| s.state != EscalationState::NotACandidate)
        .and_then(|s| s.reason)
}

fn outlier_of(row: &SiteRow) -> Option<OutlierReason> {
    row.stage2.as_ref().and_then(|s| s.outlier_reason)
}

/// Every word on `row` and nothing else, in the order the table shows them: what the assistant is
/// told when it is asked about the row.
pub fn words_on_row(row: &SiteRow) -> Vec<Word> {
    let mut words = vec![kind_entry(FindingKind::tag_or_unspecified(
        row.kind.as_ref(),
    ))];
    words.extend(stage1_words(row));
    words.extend(escalation_of(row).map(escalation_word));
    words.extend(outlier_of(row).map(outlier_word));
    words.extend(row.markers.iter().map(|m| marker_word(*m)));
    if !row.carries.is_empty() {
        words.push(Word::new(WordPlace::Marker, ALSO_MATCH_LABEL, ALSO_MATCH));
    }
    if row.added_by_reviewer {
        words.push(Word::new(WordPlace::Marker, ADDED_LABEL, ADDED));
    }
    words.extend(row.held.map(hold_word));
    words.extend(
        row.review_flags
            .iter()
            .map(|f| Word::new(WordPlace::Flag, f.clone(), flag_sentence_of_words(f))),
    );
    words
}

#[cfg(test)]
mod tests;

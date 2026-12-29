//! The one vocabulary of the client package: every name a human reads in the workbook, and the
//! names the PDF shares with it.
//!
//! One name per thing, across the PDF, the workbook and every human-facing text. A word is
//! defined here, once, and the Glossary sheet prints the definition; no other file spells the
//! name for itself.
//!
//! Machine-facing files keep their own field names (`csv/`, `json/`, `json/inspection.json`,
//! `tickets.csv`'s headers and the wire values such as `do_now` or `kind`). Those are for tools,
//! not people, and renaming them would break whatever reads them. Everything a person reads is
//! named from this module.

use camerata_api_types::package_paths::{workbook_name, DS_ALL_FINDINGS, DS_FALSE_POSITIVES};
use camerata_api_types::review::FpReason;

// ── The Task: the one place its name is written (#690) ─────────────────────────────────

/// The name of the top level of the client package: one thing a developer needs to do, covering
/// one or more Fixes, and one ticket in `csv/tickets.csv`. The word is written ONCE, in
/// `camerata_api_types::pkg_task_word` (with its plural, `pkg_tasks_word`), so the export panel can
/// name it too. Every header, sheet name, sentence and Glossary entry below is built from these
/// two macros, so a rename is those two lines and a search of the docs.
macro_rules! task_word {
    () => {
        camerata_api_types::pkg_task_word!()
    };
}
/// The plural of [`task_word`].
macro_rules! tasks_word {
    () => {
        camerata_api_types::pkg_tasks_word!()
    };
}
/// One thing a developer needs to do. It covers one or more Fixes: one ticket.
pub const TASK: &str = task_word!();
/// The plural, and the name of the sheet that lists every Task.
pub const TASKS: &str = tasks_word!();

/// Excel refuses a sheet name over this many characters.
pub const SHEET_NAME_MAX_CHARS: usize = 31;

// ── The sheets, in reading order ────────────────────────────────────────────────────────

pub const START_HERE: &str = "Start here";
pub const GLOSSARY: &str = "Glossary";
pub const FIX_PLAN: &str = "Fix plan";
pub const ALL_PROBLEMS: &str = "All problems";
pub const NEEDS_A_DECISION: &str = "Needs a decision";
pub const YOUR_CONVENTIONS: &str = "Your conventions";
pub const DEPARTURES: &str = "Departures";
pub const DEPENDENCIES: &str = "Dependencies";
pub const RULES_CHECKED: &str = "Rules checked";
/// #490: the package by framework item, only in a package that shows framework references.
pub const FRAMEWORK_ITEMS: &str = "Framework items";
pub const PATTERNS_ACROSS_SERVICES: &str = "Patterns across services";
pub const RULED_OUT: &str = camerata_api_types::RULED_OUT_SHEET;
pub const NOT_CHECKED: &str = "Not checked";
/// Excel caps a sheet name at 31 characters, so "(complete record)" is said by the sheet's own
/// first lines and by the Start here list, not by the tab.
pub const ALL_SOURCE_ROWS: &str = "All source rows";
pub const REVIEWER_DECISIONS: &str = "Reviewer decisions";
pub const HOW_PROBLEMS_WERE_GROUPED: &str = "How problems were grouped";

/// Where a sheet sits in the reading order, which sets its tab colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetGroup {
    /// Dark tabs.
    Start,
    /// Red tabs.
    WhatToFix,
    /// Gray tabs.
    WhatWeChecked,
    /// Light tabs, last.
    ForReviewers,
}

impl SheetGroup {
    /// The heading the Start here list prints over this group.
    pub fn heading(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::WhatToFix => "What to fix",
            Self::WhatWeChecked => "What we checked",
            Self::ForReviewers => "For reviewers",
        }
    }

    /// The tab colour.
    pub fn tab_color(self) -> &'static str {
        match self {
            Self::Start => "#111827",
            Self::WhatToFix => "#B91C1C",
            Self::WhatWeChecked => "#6B7280",
            Self::ForReviewers => "#D1D5DB",
        }
    }
}

/// One sheet of the workbook: its name, its group and the one line that says what it is.
#[derive(Debug, Clone, Copy)]
pub struct SheetInfo {
    pub name: &'static str,
    pub group: SheetGroup,
    pub purpose: &'static str,
}

/// Every sheet a client workbook can hold, in reading order. The Patterns across services
/// sheet exists only for a project of several repos.
pub const SHEETS: [SheetInfo; 17] = [
    SheetInfo {
        name: START_HERE,
        group: SheetGroup::Start,
        purpose: "What this file is, where everything is and the counts.",
    },
    SheetInfo {
        name: GLOSSARY,
        group: SheetGroup::Start,
        purpose: "What every word and column in this file means.",
    },
    SheetInfo {
        name: TASKS,
        group: SheetGroup::WhatToFix,
        purpose: concat!(
            "One row per ",
            task_word!(),
            ": one thing a developer needs to do, with the fixes it covers. One ticket each."
        ),
    },
    SheetInfo {
        name: FIX_PLAN,
        group: SheetGroup::WhatToFix,
        purpose: "One row per fix, in the order to do them.",
    },
    SheetInfo {
        name: ALL_PROBLEMS,
        group: SheetGroup::WhatToFix,
        purpose: "Every problem, once, with the place it was seen and what to do there.",
    },
    SheetInfo {
        name: NEEDS_A_DECISION,
        group: SheetGroup::WhatToFix,
        purpose: "Problems a reviewer must rule on before you act on them.",
    },
    SheetInfo {
        name: YOUR_CONVENTIONS,
        group: SheetGroup::WhatToFix,
        purpose: "What your code already does consistently, and where it has no single habit.",
    },
    SheetInfo {
        name: DEPARTURES,
        group: SheetGroup::WhatToFix,
        purpose: "Where your code departs from a convention it mostly follows.",
    },
    SheetInfo {
        name: DEPENDENCIES,
        group: SheetGroup::WhatToFix,
        purpose: "Known vulnerabilities in the packages you depend on.",
    },
    SheetInfo {
        name: RULES_CHECKED,
        group: SheetGroup::WhatWeChecked,
        purpose: "Every rule we set out to check and what came of it.",
    },
    SheetInfo {
        name: FRAMEWORK_ITEMS,
        group: SheetGroup::WhatWeChecked,
        purpose: "Each framework item a problem relates to, with the problems that relate to it.",
    },
    SheetInfo {
        name: PATTERNS_ACROSS_SERVICES,
        group: SheetGroup::WhatWeChecked,
        purpose: "How each service follows each rule: the patterns and the differences.",
    },
    SheetInfo {
        name: RULED_OUT,
        group: SheetGroup::WhatWeChecked,
        purpose: "Looked at and not a problem, with the reason.",
    },
    SheetInfo {
        name: NOT_CHECKED,
        group: SheetGroup::WhatWeChecked,
        purpose: "What we could not or did not check.",
    },
    SheetInfo {
        name: ALL_SOURCE_ROWS,
        group: SheetGroup::ForReviewers,
        purpose: "Raw record (complete record): every row the engine produced. A problem can be \
                  listed several times here.",
    },
    SheetInfo {
        name: REVIEWER_DECISIONS,
        group: SheetGroup::ForReviewers,
        purpose: "Every decision a reviewer recorded.",
    },
    SheetInfo {
        name: HOW_PROBLEMS_WERE_GROUPED,
        group: SheetGroup::ForReviewers,
        purpose: "How problems were grouped into areas, rules and fixes.",
    },
];

/// The sheet's entry in [`SHEETS`], or `None` for a name that is not one of the client sheets.
pub fn sheet_info(name: &str) -> Option<&'static SheetInfo> {
    SHEETS.iter().find(|s| s.name == name)
}

/// The tab colour of a sheet by name; the reviewers' light tab for a name this module does not
/// know.
pub fn tab_color_of(name: &str) -> &'static str {
    sheet_info(name).map_or(SheetGroup::ForReviewers.tab_color(), |s| {
        s.group.tab_color()
    })
}

/// The questions the PDF's "Where the details are" section answers, each with the exact sheet
/// that answers it. The PDF prints these pairs; the workbook's tab names are the same constants,
/// so a name cannot differ between the two.
pub const DETAIL_MAP: [(&str, &str); 8] = [
    ("What do we fix, and in what order?", FIX_PLAN),
    ("Where exactly is each problem?", ALL_PROBLEMS),
    ("What must a reviewer rule on first?", NEEDS_A_DECISION),
    (
        "What does our code already do consistently?",
        YOUR_CONVENTIONS,
    ),
    (
        "Where does our code depart from its own habits?",
        DEPARTURES,
    ),
    ("Which packages are vulnerable?", DEPENDENCIES),
    (
        "What did we check, and what came back clean?",
        RULES_CHECKED,
    ),
    ("What did we not check?", NOT_CHECKED),
];

// ── The PDF: its sixteen sections ───────────────────────────────────────────────────────

/// The PDF's sections, in order, as the PDF outline names them. The template reads these from
/// its data, so the outline and this list cannot differ.
pub const PDF_SECTIONS: [&str; 16] = [
    "Cover",
    "Contents",
    "Executive summary",
    KEY_TERMS,
    "If you only do three things this week",
    "Area scorecard",
    "Severity by effort matrix",
    "The most serious problems",
    TASKS,
    "Your conventions",
    "What is healthy",
    "Dependencies",
    "Next steps",
    "Where the details are",
    "How this was done and its limits",
    "Disclaimer",
];

// ── Fix order: the one priority vocabulary ──────────────────────────────────────────────

pub const FIX_ORDER_FIRST: &str = "First";
pub const FIX_ORDER_NEXT: &str = "Next";
pub const FIX_ORDER_LATER: &str = "Later";
/// What a Fix or a place with nothing to act on prints in place of an order.
pub const FIX_CLASS_NEEDS_DECISION: &str = NEEDS_A_DECISION;
pub const FIX_CLASS_INFORMATION_ONLY: &str = "Information only";
pub const FIX_CLASS_ACCEPTED: &str = "Accepted risk";

/// The word a Fix prints in the Fix order column and in the PDF: its order, or its class when no
/// place of it is for action.
pub fn fix_class_label(class: crate::review_tree::FixClass) -> &'static str {
    use crate::review_tree::{FixClass, FixOrder};
    match class {
        FixClass::Order(FixOrder::First) => FIX_ORDER_FIRST,
        FixClass::Order(FixOrder::Next) => FIX_ORDER_NEXT,
        FixClass::Order(FixOrder::Later) => FIX_ORDER_LATER,
        FixClass::NeedsDecision => FIX_CLASS_NEEDS_DECISION,
        FixClass::InformationOnly => FIX_CLASS_INFORMATION_ONLY,
        FixClass::AcceptedRisk => FIX_CLASS_ACCEPTED,
    }
}

/// The word a place prints in the Fix order column: its own class.
pub fn place_class_label(class: crate::review_tree::FixClass) -> &'static str {
    fix_class_label(class)
}

// ── Column headers ──────────────────────────────────────────────────────────────────────

pub const H_ORDER: &str = "Order";
pub const H_FIX_ORDER: &str = "Fix order";
pub const H_FIX: &str = "Fix";
/// The column that says what a Fix covers: [`fix_covers`].
pub const H_COVERS: &str = "Covers";
pub const H_WHAT_IS_WRONG: &str = "What is wrong";
pub const H_WHY_BUSINESS: &str = "Why it matters to the business";
pub const H_WHY_TECHNICAL: &str = "Why it matters technically";
pub const H_WHAT_TO_DO: &str = "What to do";
pub const H_WHAT_TO_DO_HERE: &str = "What to do here";
pub const H_GENERAL_ADVICE: &str = "General advice";
/// The General advice cell of a Fix whose "What to do" is that advice.
pub const GENERAL_IS_WHAT_TO_DO: &str =
    "What to do holds the general advice: no fix was written for this code.";
/// The General advice cell of a Fix whose rule has no advice beside the fix written for this code.
pub const NO_GENERAL_ADVICE: &str = "None beside What to do.";
pub const H_SEVERITY: &str = "Severity";
pub const H_EFFORT: &str = "Effort";
/// The Tasks sheet's and the ticket file's column: the estimate of every Fix of the Task, once each.
pub const H_ESTIMATE: &str = "Estimate";
pub const H_ESTIMATED_HOURS: &str = "Estimated hours of the fix";
pub const H_CONFIDENCE: &str = "Confidence";
pub const H_PLACES: &str = "Places";
/// The ticket file's list of the places a ticket names (`csv/tickets.csv`), one per line. The
/// count of places is [`H_PLACES`], as everywhere else.
pub const H_PLACE_LIST: &str = "Place list";
pub const H_AREA: &str = "Area";
/// The state of an area on Start here, in the word the PDF's scorecard prints.
pub const H_AREA_STATUS: &str = "Status";
/// Start here, the headline block: what is counted, and the label of its one row (#626).
pub const FIXES_BY_SEVERITY: &str = "Fixes by severity";
pub const FIXES_ROW: &str = "Fixes";
/// The note under the Fixes row.
pub const FIXES_BY_SEVERITY_NOTE: &str = "A Fix is one change. It counts once, at the severity of the highest problem or advisory it covers, however many it covers; the Covers column of the Fix plan says how many. These are the Fixes on the Fix plan. The scorecard below counts problems by area; known vulnerable packages are under Security.";
/// The Start here row that states the Fixes the headline leaves out, in words.
pub const FIXES_NOT_COUNTED: &str = "Fixes with nothing left to do";
pub const H_AREAS: &str = "Areas";
/// The column that names the Task a Fix belongs to, and the Task's own name on the Tasks sheet.
pub const H_TASK: &str = TASK;
/// How many Fixes a Task covers.
pub const H_FIXES: &str = FIXES_ROW;
/// The Fixes a Task covers, one to a line.
pub const H_FIX_LIST: &str = "Fix list";
/// Start here, the headline block: the Tasks by severity, and the label of its first row.
pub const TASKS_BY_SEVERITY: &str = concat!(tasks_word!(), " by severity");
pub const TASKS_ROW: &str = TASKS;
/// The note under the headline block.
pub const TASKS_BY_SEVERITY_NOTE: &str = concat!(
    "A ",
    task_word!(),
    " is one thing a developer needs to do. It covers one or more Fixes and counts once, at its highest severity. Its Fixes can be in several repos. The ",
    tasks_word!(),
    " sheet opens each one to its Fixes. A Fix is one change and counts once, at the severity of the highest problem or advisory it covers; the Covers column of the Fix plan says how many. These are the Fixes on the Fix plan. The scorecard below counts problems by area; known vulnerable packages are under Security."
);
pub const H_RULE: &str = "Rule";
pub const H_RULES: &str = "Rules";
pub const H_FOLDERS: &str = "Folders";
pub const H_REVIEWED_BY: &str = "Reviewed by";
pub const H_GO_TO_PLACES: &str = "Go to places";
pub const H_PROBLEM: &str = "Problem";
pub const H_FILE: &str = "File";
pub const H_LINE: &str = "Line";
pub const H_REPO: &str = "Repo";
pub const H_REVIEWED_IN_PERSON: &str = "Reviewed in person";
pub const H_NEEDS_A_DECISION: &str = "Needs a decision";
pub const H_DECISION_SO_FAR: &str = "Decision so far";
pub const H_WHY_IT_IS_WAITING: &str = "Why it is waiting";
pub const H_SOURCE: &str = "Source";
pub const H_STANDARD_CITED: &str = "Standard cited";
/// #488: the framework items a problem's rule relates to, one label per line. On All problems and
/// Fix plan, only in a package where a finding has a framework reference.
pub const H_FRAMEWORK_REFERENCES: &str = "Framework references";
/// #490: the Framework items sheet's columns. A problem is a row of All problems, named by its Row
/// id; "finding" is not a word of the workbook (it is retired for "Problem").
pub const H_FRAMEWORK: &str = "Framework";
pub const H_REFERENCE: &str = "Reference";
pub const H_TITLE: &str = "Title";
pub const H_RELATION: &str = "Relation";
pub const H_PROBLEMS: &str = "Problems";
pub const H_ROW_IDS: &str = "Row ids";
pub const H_CODE_SEEN: &str = "Code seen";
pub const H_FIX_TYPE: &str = "Fix type";
pub const H_ALSO_FOUND_AT: &str = "Also found at";
/// The Fix plan column that names the Fixes split from the same Fix: the same change in another
/// repository (#612).
pub const H_SAME_CHANGE_IN: &str = "Same change in";

/// The Fix plan column that names the other fixes a fix shares a place with.
pub const H_SHARES_PLACES_WITH: &str = "Shares places with";
pub const H_SEVERITY_NOTE: &str = "Why the severity changed";
/// The Dependencies column that says whether a package ships to production.
pub const H_DEPENDENCY_SCOPE: &str = "Dependency scope";
pub const H_WHAT_WE_CHECKED: &str = "What we checked";
pub const H_WHAT_YOUR_CODE_DOES: &str = "What your code does";
pub const H_HOW_CONSISTENTLY: &str = "How consistently";
pub const H_PLACES_LOOKED_AT: &str = "Places looked at";
pub const H_MORE_DETAIL: &str = "More detail";
pub const H_CONVENTION: &str = "Convention";
pub const H_CONVENTION_SOURCE: &str = "Where the convention came from";
pub const H_PLACES_DEPARTING: &str = "Places departing";
pub const H_PLACES_CHECKED: &str = "Places checked";
pub const H_WORST_SEVERITY: &str = "Worst severity";
pub const H_WHERE: &str = "Where";
pub const H_PACKAGE: &str = "Package";
pub const H_ADVISORY: &str = "Advisory";
pub const H_FIXED_IN: &str = "Fixed in";
pub const H_RESULT: &str = "Result";
pub const H_HOW_WE_CHECKED: &str = "How we checked";
pub const H_ALTERNATIVE_APPLIED: &str = "Alternative applied";
pub const H_EVIDENCE: &str = "Evidence for it";
pub const H_GO_TO_FIX: &str = "Go to fix";
pub const H_RULED_OUT_BY: &str = "Ruled out by";
pub const H_REASON: &str = "Reason";
pub const H_GAP: &str = "Kind of gap";
pub const H_WHAT: &str = "What";
pub const H_WHY: &str = "Why";
pub const H_FOUND_HOW_MANY_WAYS: &str = "Found how many ways";
pub const H_REPRESENTED_BY: &str = "Represented by";
pub const H_ROW_ROLE: &str = "Row role";
pub const H_SHOWN_ON: &str = "Shown on";
pub const H_DECISION_ID: &str = "Decision id";
pub const H_SCOPE: &str = "Scope";
pub const H_STATE: &str = "State";
pub const H_MERGED_INTO: &str = "Merged into";
pub const H_ROWS_COVERED: &str = "Rows covered";
pub const H_INHERITED_FROM: &str = "Inherited from";
pub const H_REASON_RECORDED: &str = "Reason recorded";
pub const H_REVOKED: &str = "Revoked";
pub const H_RULING_SCOPE: &str = "Ruling scope";
pub const H_CARRIER: &str = "Carrier";

/// What a closing ruling's scope reads in the workbook: only the rule it names.
pub const RULING_SCOPE_THIS_RULE: &str = "This rule";
/// What a closing ruling's scope reads in the workbook: nothing is wrong at the place.
pub const RULING_SCOPE_WHOLE_PLACE: &str = "Whole place";
pub const H_GROUP: &str = "Group";
pub const H_WITHIN: &str = "Within";
pub const H_UNDER: &str = "Under";
pub const H_LABEL: &str = "Label";
pub const H_CAUSE: &str = "Cause";
pub const H_SUMMARY: &str = "Summary";
pub const H_RULED_OUT_COUNT: &str = "Ruled out";
pub const H_REVIEWED_WITH_OTHERS: &str = "Reviewed with others like it";
pub const H_ENGINE_VERIFIED: &str = "Engine verified";
pub const H_BACK_TO_START: &str = "Back to Start here";

// Technical band (ids for tooling).
/// The id of one row: one rule at one place (#614: it was named Place id, but it names a row, and
/// two rules broken on one line have two).
pub const H_ROW_ID: &str = "Row id";
pub const H_FIX_ID: &str = "Fix id";
/// The id of a Task: a ticket's key, and a technical column of the Tasks and Fix plan sheets.
pub const H_TASK_ID: &str = concat!(task_word!(), " id");
/// The Fix id of every Fix a Task covers, one to a line.
pub const H_FIX_IDS: &str = "Fix ids";
pub const H_RULE_ID: &str = "Rule id";
pub const H_RULE_IDS: &str = "Rule ids";
pub const H_KIND: &str = "Kind";
pub const H_STATUS: &str = "Status";
pub const H_CARRIED_FROM: &str = "Carried from";
pub const H_REVIEW_LEVEL: &str = "Review level";

/// A review level in words. The machine files keep its own name (`engine_verified`), with the rule
/// group a row was reviewed with.
pub fn review_level_words(wire: &str) -> &'static str {
    use camerata_api_types::review::{
        ENGINE_VERIFIED, PERSONALLY_REVIEWED, REVIEWED_AS_PATTERN_PREFIX,
    };
    if wire == PERSONALLY_REVIEWED {
        "Reviewed in person"
    } else if wire.starts_with(REVIEWED_AS_PATTERN_PREFIX) {
        "Reviewed with others like it"
    } else if wire == ENGINE_VERIFIED {
        "Engine verified"
    } else {
        ""
    }
}

pub const H_REVIEWER_EDITED: &str = "Reviewer edited";
pub const H_EDIT_IDS: &str = "Edit ids";
pub const H_CITATION_LINKS: &str = "Standard links";
pub const H_GROUP_ID: &str = "Group id";
pub const H_PARENT_ID: &str = "Parent group id";
/// The note on the first technical header of every sheet.
pub const TECHNICAL_BAND_NOTE: &str = "Technical (ids for tooling)";

// Columns only an internal export writes (the engine's own triage; never in a client file).
pub const H_REVIEW_FLAGS: &str = "Review flags";
pub const H_HELD: &str = "Held";
pub const H_ESCALATED: &str = "Escalated";
/// The flag on a row the engine itself has reasons to doubt, and the internal column that lists
/// its reasons. Reviewers only: a flagged row stays a problem until a reviewer rules it out.
pub const POSSIBLE_FALSE_POSITIVE: &str = camerata_api_types::review::PossibleFalsePositive::TERM;

/// The internal column's cell: the short name of each reason, in the row's order. Empty for a
/// row with none.
pub fn possible_false_positive_cell(
    flag: Option<&camerata_api_types::review::PossibleFalsePositive>,
) -> String {
    flag.map(|p| {
        p.reasons
            .iter()
            .map(|r| match p.specifics.get(r) {
                Some(own) => format!("{}: {own}", r.label()),
                None => r.label().to_string(),
            })
            .collect::<Vec<_>>()
            .join("; ")
    })
    .unwrap_or_default()
}

/// The internal Start here count: how many rows the engine flagged and how many of those a
/// reviewer has decided (confirmed, ruled out or any other decision).
pub fn possible_false_positive_count_line(flagged: usize, decided: usize) -> String {
    if flagged == 1 {
        format!("1 row flagged as a possible false positive, {decided} decided")
    } else {
        format!("{flagged} rows flagged as possible false positives, {decided} decided")
    }
}

/// The hint on a row whose place another fix also has a problem at, and the internal column that
/// lists those fixes. Reviewers only: a hinted row stays a problem until a reviewer rules on it.
pub const POSSIBLE_DUPLICATE: &str = camerata_api_types::review_view::SamePlaceView::TERM;
/// The internal column's header: the other fixes at the same place, each by name and id.
pub const POSSIBLE_DUPLICATE_OF: &str = "Possible duplicate of";

/// The internal column's cell: the other fixes, in the row's order. Empty for a row with none.
pub fn possible_duplicate_cell(fixes: &[String]) -> String {
    fixes.join("; ")
}

/// The internal Start here count: how many fixes may duplicate another and how many of those are
/// decided (every hinted problem of the fix confirmed, ruled out or given any decision).
pub fn possible_duplicate_count_line(hinted: usize, decided: usize) -> String {
    if hinted == 1 {
        format!("1 fix may duplicate another, {decided} decided")
    } else {
        format!("{hinted} fixes may duplicate another, {decided} decided")
    }
}

// The Glossary and Start here tables.
pub const H_TERM: &str = "Term";
pub const H_PLAIN_MEANING: &str = "Plain meaning";
pub const H_WHERE_YOU_MEET_IT: &str = "Where you meet it";
pub const H_SHEET: &str = "Sheet";
pub const H_WHAT_IT_IS: &str = "What it is";
pub const H_ROWS: &str = "Rows";

// Values.
pub const YES: &str = "Yes";
/// The state of anything nobody decided: a problem, a dependency advisory or a convention. The one
/// wording of it in every file of the package.
pub const NOT_INDIVIDUALLY_REVIEWED: &str = "Reported by the inspection, not individually reviewed";
/// The one sentence that explains [`NOT_INDIVIDUALLY_REVIEWED`]: in the PDF, on Start here, in the
/// Glossary and in `json/inspection.json`.
pub const NOT_INDIVIDUALLY_REVIEWED_MEANING: &str = "The inspection reported it, and no reviewer \
     has confirmed it, ruled it out or decided it in any other way.";
/// The state of a row the reviewer edited and did not decide. A person read it, so
/// [`NOT_INDIVIDUALLY_REVIEWED`] would be untrue; an edit is still no decision.
pub const EDITED_NOT_DECIDED: &str = "Reviewed and edited by the reviewer, no decision made";
/// The one sentence that explains [`EDITED_NOT_DECIDED`], where the other one stands.
pub const EDITED_NOT_DECIDED_MEANING: &str = "A reviewer read it and changed its text or another \
     detail of it, but has not confirmed it, ruled it out or decided it in any other way.";
/// The state of a row the reviewer proposes to accept as a risk before the client has confirmed it.
/// Only the client can take a risk, so the row is open until then.
pub const NEEDS_CLIENT_CONFIRMATION: &str = "Needs client confirmation";
/// The one sentence that explains [`NEEDS_CLIENT_CONFIRMATION`], where the other ones stand.
pub const NEEDS_CLIENT_CONFIRMATION_MEANING: &str = "The reviewer proposes to accept the risk. \
     Until the client confirms that, it stays open: it counts as open and stays in its fix and its \
     ticket.";
/// Whether a row's decision text says that it waits for the client's confirmation.
pub fn waits_for_the_client(decision: &str) -> bool {
    decision.starts_with(NEEDS_CLIENT_CONFIRMATION)
}
/// The line of a ticket whose Fix has `waiting` of its `of` problems waiting for the client.
pub fn waits_for_the_client_line(waiting: usize, of: usize) -> String {
    let which = match (waiting, of) {
        (1, 1) => "this risk".to_string(),
        (w, o) if w == o => format!("this risk in all {o} problems"),
        (w, o) => format!("this risk in {w} of {o} problems"),
    };
    format!(
        "{NEEDS_CLIENT_CONFIRMATION}: the reviewer proposes to accept {which}. Until you confirm \
         that, the work stays open."
    )
}
/// Whether a row's decision text says that nobody decided it, edited or not. The counts, the
/// workbook and the release gate's own recount all read this one text.
pub fn is_undecided(decision: &str) -> bool {
    decision.starts_with(NOT_INDIVIDUALLY_REVIEWED) || is_edited_not_decided(decision)
}
/// Whether a row's decision text says that the reviewer edited it and decided nothing.
pub fn is_edited_not_decided(decision: &str) -> bool {
    decision.starts_with(EDITED_NOT_DECIDED)
}
/// What a problem reads as when the reviewer wrote it and recorded no other decision on it.
pub const ADDED_BY_REVIEWER: &str = "Added by the reviewer";
/// Why the severity of a row is not the inspection's, when the reviewer changed it and gave no
/// reason.
pub const SEVERITY_CHANGED_BY_REVIEWER: &str = "Changed by the reviewer";
/// The decision state of a fix whose rules were decided differently.
pub const MIXED_SEE_RULES: &str = "Mixed, see rules";
/// The word for a fix some of whose rules were decided differently, in [`partly_decided`].
pub const DECIDED: &str = "decided";
/// The label before the reason a rule waits for a reviewer, on a Fix's decision cell.
pub const WAITING: &str = "Waiting";
/// What a confirmed problem reads as in a Decision so far cell.
pub const CONFIRMED_BY_REVIEWER: &str = "Confirmed by the reviewer";
/// What a problem reads as in a Decision so far cell when the reviewer decided it by changing its
/// severity themselves.
pub const SEVERITY_SET_BY_REVIEWER: &str = "Severity set by the reviewer";
/// What a kind of group is on How problems were grouped.
pub const LEVEL_AREA: &str = "Area";
pub const LEVEL_RULE: &str = "Rule";
pub const LEVEL_RULE_GROUP: &str = "Rule group";
pub const LEVEL_FIX: &str = "Fix";
/// What the manifest says the tickets file is.
pub const TICKETS_FILE_PURPOSE: &str = concat!(
    "One ticket for each ",
    task_word!(),
    ", for a Jira, Linear or GitHub Issues importer."
);
/// The line of a ticket that introduces the rules it closes.
pub const TICKET_CLOSES: &str = "This ticket closes these rules:";
pub const WHOLE_FILE: &str = "whole file";
pub const ENGINE: &str = "Engine";
pub const REVIEWER: &str = "Reviewer";

/// The label for each source of a row: Camerata's own check, an outside tool's, or a model's.
pub const SOURCE_DETERMINISTIC: &str = "Deterministic";
pub const SOURCE_MODEL_REVIEWED: &str = "Model-reviewed";
/// `Tool: <name>` for a row an outside tool produced.
pub const SOURCE_TOOL_PREFIX: &str = "Tool: ";
pub const SOURCE_TOOL: &str = "Tool";
/// "How we checked" of a rule nothing ran for.
pub const HOW_NOT_CHECKED: &str = "Not checked";
/// The same column for a report saved before the run recorded its rules.
pub const HOW_NOT_RECORDED: &str = "Not recorded";

/// The Row role values of the All source rows sheet.
pub const ROLE_PRIMARY: &str = "Primary";
pub const ROLE_COLLAPSED: &str = "Collapsed source";
pub const ROLE_ALSO_FOUND: &str = "Also found";
pub const ROLE_ALSO_AFFECTED: &str = "Also affected";
pub const ROLE_ALSO_FLAGGED: &str = "Also flagged here";
/// The term for a rule another row at the same place carries (D2): the review's "+N also match"
/// chip and "Also matches at this place" heading, and the human label of the findings field
/// `also_matches`. "Also flagged here" stays the same-rule collapse concept.
pub const TERM_ALSO_MATCHES: &str = "Also matches";

/// The Not checked sheet's Kind of gap values.
pub const GAP_RULE_COULD_NOT_COMPLETE: &str = "Rule could not be completed";
pub const GAP_RULE_NOT_RUN: &str = "Rule not run";
pub const GAP_RULE_PART_OF_FILES: &str = "Rule checked part of the files";
/// A model worked on the rule and the rest of its check did not run or did not finish.
pub const GAP_RULE_IN_PART: &str = "Rule checked in part";
/// The kinds of gap of the rules every "not fully checked" number counts.
pub const GAPS_COUNTED: [&str; 3] = [GAP_RULE_NOT_RUN, GAP_RULE_PART_OF_FILES, GAP_RULE_IN_PART];
/// A rule with nothing to look at in this code. Listed, and never counted as not fully checked.
pub const GAP_NOTHING_TO_CHECK: &str = "Nothing to check here";
/// A rule that read every file it is written for, which is not every file.
pub const GAP_RULE_SCOPE: &str = "Rule checked the files in its scope";
pub const GAP_FILE_NOT_READ: &str = "File not read";
pub const GAP_TOOL_NOTE: &str = "Tool did not run";
/// The tools ran, and the row says which places they left out.
pub const GAP_PLACES_LEFT_OUT: &str = "Tools ran, places left out";
/// What a check covers or could not tell, with no tool that failed.
pub const GAP_TOOL_COVERAGE: &str = "What the tools covered";
/// A tool that ran, with a check that did not finish on a file or a file it could not read whole.
pub const GAP_CHECK_NOT_FINISHED: &str = "Check did not finish on every file";
pub const GAP_DEPENDENCY: &str = "Dependency check";
pub const GAP_REVIEW_PASS: &str = "Review pass or scope";
pub const GAP_LEFT_TO_CI: &str = "Rule left out of this inspection";
/// #855: the Area of the Rules checked row that names the areas whose rules ran on a repo. Not a
/// gap: it never appears on Not checked.
pub const RULES_APPLIED_AREA: &str = "Rules applied";
/// #855: a detected language or framework with no rule group of its own.
pub const GAP_GENERAL_RULES_ONLY: &str = "Read under the general rules only";
/// #1787: selected rules of a language whose rules were not applied in this inspection.
pub const GAP_SELECTED_NOT_APPLIED: &str = "Selected rules not applied";

// ── Provenance labels (the PDF cover's words) ───────────────────────────────────────────

pub const P_REPOS_INSPECTED: &str = "Repos inspected";
pub const P_FILES_SCANNED: &str = "Files inspected";
pub const P_FILE_TYPES: &str = "File types inspected";
pub const P_CODE_VOLUME: &str = "Code volume";
/// The Index row with the inspection date (#780): the day the inspection started, labelled as the
/// PDF cover labels it, never "Generated" (the workbook is written at export time).
pub const P_GENERATED: &str = "Inspected on";
/// The Start here row with the day this package was made, at export time.
pub const P_PACKAGE_MADE_ON: &str = "Package made on";
/// The Start here line over the model stages, one row per stage below it (#584). The PDF's
/// "How this was done" prints the same heading.
pub const P_MODELS_BY_STAGE: &str = "Inspection models by stage";
pub const P_WHAT_WE_CHECKED: &str = "What we checked";
/// Set only on an inspection finished by a recheck of its saved run: which build did what.
pub const P_HOW_THIS_WAS_DONE: &str = "How this was done";
/// The internal Start here line's label for the possible duplicate count.
pub const P_POSSIBLE_DUPLICATES: &str = "Possible duplicates";
/// The internal Start here line's label for the possible false positive count.
pub const P_POSSIBLE_FALSE_POSITIVES: &str = "Possible false positives";
pub const P_PREPARED_BY: &str = "Prepared by";
pub const P_PREPARED_FOR: &str = "Prepared for";
/// The workbook's title line.
pub const WORKBOOK_TITLE: &str = "Codebase Inspection: the details behind your report";

// ── Phrases built from the terms above ──────────────────────────────────────────────────

/// "place" or "places" for a count.
pub fn places_word(n: usize) -> &'static str {
    if n == 1 {
        "place"
    } else {
        "places"
    }
}

/// What a person read in this inspection and the review budget that bounds it, in one line the
/// PDF and the workbook's Start here both print (so a blank "Reviewed in person" cell is
/// explained, not hidden). The sentence about every place with a major problem (critical or high)
/// and every place the engine was unsure of is printed only when the release gate guarantees it
/// ([`crate::release_gate::needs_decision`]).
pub fn review_line(c: &crate::report_export::ReviewCounts) -> String {
    let n = c.reviewed_in_person;
    let mut out = if n == 0 {
        format!("No place was reviewed in person among those on the {ALL_PROBLEMS} sheet.")
    } else {
        format!(
            "{n} {} {} reviewed in person.",
            places_word(n),
            if n == 1 { "was" } else { "were" }
        )
    };
    if let Some(budget) = c.review_budget {
        out.push_str(&format!(
            " The review budget for this inspection is {budget} {}.",
            places_word(budget)
        ));
    }
    if n > 0 && c.every_major_and_unsure_decided {
        out.push_str(
            " Every place with a major problem and every place the review marked unsure was also \
             shown to the reviewer and decided, on its own or together with the other places of \
             its fix, whatever the budget.",
        );
    }
    let waiting = c.waiting_for_a_decision;
    if waiting > 0 {
        out.push_str(&format!(
            " {waiting} {} still {} for a reviewer's decision, listed on the {NEEDS_A_DECISION} \
             sheet.",
            places_word(waiting),
            if waiting == 1 { "waits" } else { "wait" }
        ));
    }
    let unread = if n == 0 {
        "Those places"
    } else {
        "The other places"
    };
    out.push_str(&format!(
        " {unread} were checked by the engine against the code where they quote a line \
         of it, so their {H_REVIEWED_IN_PERSON} cell is blank."
    ));
    for sentence in [
        &c.waiting_for_the_client,
        &c.edited_not_decided,
        &c.not_individually_reviewed,
    ]
    .into_iter()
    .filter_map(undecided_line)
    {
        out.push(' ');
        out.push_str(&sentence);
    }
    out
}

/// How many things of the package are in one undecided state, with the one sentence that says what
/// that means. `None` when none is.
pub fn undecided_line(c: &crate::report_export::UndecidedCounts) -> Option<String> {
    use crate::report_export::counts_prose::noun;
    let parts: Vec<String> = [
        (c.problems, "problem", "problems"),
        (
            c.dependencies,
            "dependency advisory",
            "dependency advisories",
        ),
        (c.conventions, "convention", "conventions"),
    ]
    .into_iter()
    .filter(|(n, ..)| *n > 0)
    .map(|(n, one, many)| noun(n, one, many))
    .collect();
    let (last, first) = parts.split_last()?;
    let counted = if first.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", first.join(", "))
    };
    Some(format!("{}: {counted}. {}", c.state, c.meaning))
}

/// A place's position as the PDF and the sheets say it: "line 12", or "whole file" for a problem
/// in a whole file (the report records that as line 0, and no reader ever sees "line 0").
pub fn place_label(line: usize) -> String {
    if line == 0 {
        WHOLE_FILE.to_string()
    } else {
        format!("line {line}")
    }
}

/// What stands where a problem has no fix text at all: no problem is ever printed with nothing
/// under "What to do" (#1772).
pub const NO_FIX_WRITTEN: &str = "No fix was written for this place in this inspection. Start \
     from the explanation of the problem on the All problems sheet.";

/// A place as one string for the PDF: `repo / path, line 12` or `repo / path, whole file`.
pub fn place_text(repo: &str, path: &str, line: usize) -> String {
    if repo.is_empty() {
        format!("{path}, {}", place_label(line))
    } else {
        format!("{repo} / {path}, {}", place_label(line))
    }
}

/// "3 places", "1 place".
pub fn places_count(n: usize) -> String {
    format!("{n} {}", places_word(n))
}

/// What one Fix covers, in plain words (#626): "One package upgrade, covers 2,500 advisories in 9
/// places" for a dependency Fix, "One change, covers 3 places" for any other. The counts are the
/// ones still to fix, the same as the Places cell. The workbook's Fix plan and the PDF's Fix lines
/// print it as it is; a Fix counts once in every headline however much it covers.
pub fn fix_covers(is_dependency: bool, advisories: usize, places: usize) -> String {
    use crate::report_export::counts_prose::noun;
    let places = noun(places, "place", "places");
    if is_dependency {
        format!(
            "One package upgrade, covers {} in {places}",
            noun(advisories, "advisory", "advisories")
        )
    } else {
        format!("One change, covers {places}")
    }
}

/// One dependency upgrade as the PDF prints it (#1609): "acme/api: Upgrade lodash from 3.10.1 to
/// >= 4.17.21. This upgrade closes 2 advisories." with no repository for a one-repo project.
pub fn upgrade_line(repo: &str, label: &str, note: &str) -> String {
    let repo = if repo.is_empty() {
        String::new()
    } else {
        format!("{repo}: ")
    };
    format!("{repo}{label}. {note}")
}

/// Why a Fix waits for a decision, or the one sentence that stands in when no reason is recorded.
fn decision_why(why: &str) -> &str {
    if why.is_empty() {
        "a reviewer has not ruled on it yet"
    } else {
        why
    }
}

/// The words that open the lead line of a ticket for each Fix that waits for a decision. The
/// release gate finds the lead lines by them.
pub const NEEDS_A_DECISION_LEAD: &str = "Needs a decision before work starts: ";

/// The first line of the ticket of a Fix that waits for a decision.
pub fn needs_a_decision_line(why: &str) -> String {
    format!("{NEEDS_A_DECISION_LEAD}{}", decision_why(why))
}

/// The lead line of a Fix that waits for a decision, on the ticket of a Task of several Fixes: the
/// same words as [`needs_a_decision_line`], naming the Fix.
pub fn needs_a_decision_fix_line(label: &str, fix_id: &str, why: &str) -> String {
    needs_a_decision_line(&format!("{label} ({fix_id}): {}", decision_why(why)))
}

/// The same facts as a ticket line: "Covers: 2 places in one change." or "Covers: 2 advisories in
/// 1 place (one package upgrade)."
pub fn ticket_covers_line(is_dependency: bool, advisories: usize, places: usize) -> String {
    use crate::report_export::counts_prose::noun;
    let places = noun(places, "place", "places");
    if is_dependency {
        format!(
            "{H_COVERS}: {} in {places} (one package upgrade).",
            noun(advisories, "advisory", "advisories")
        )
    } else {
        format!("{H_COVERS}: {places} in one change.")
    }
}

// ── The Task: every sentence that names it ──────────────────────────────────────────────

/// The note under the PDF's area scorecard: what it counts, and what the cover counts. `areas` is
/// the sum of all areas and `total` the problems with the known vulnerabilities, each once.
pub fn scorecard_footnote(areas: usize, total: usize) -> String {
    let twice = match areas_add_up_line(areas, total) {
        line if line.is_empty() => String::new(),
        line => format!(" {line}"),
    };
    format!(
        "Each count is the number of problems in that area. A problem with rules from several \
         areas is counted in each.{twice} Security also counts every known vulnerability in a \
         package you use. The cover counts {TASKS}: one thing to do, however many places it covers."
    )
}

/// Why the areas of the scorecard add up to more than its total. Empty when they don't. The PDF
/// prints it under the scorecard and the workbook under the Total row.
pub fn areas_add_up_line(areas: usize, total: usize) -> String {
    if areas <= total {
        return String::new();
    }
    format!(
        "The areas add up to {} and the total is {}, because a problem in several areas counts \
         once in the total.",
        super::sheets::thousands(areas),
        super::sheets::thousands(total),
    )
}

/// "9 Tasks", "1 Task".
pub fn tasks_count(n: usize) -> String {
    crate::report_export::counts_prose::noun(n, TASK, TASKS)
}

/// What a Task is, in one sentence, where a headline states Tasks.
pub fn task_definition() -> String {
    format!(
        "A {TASK} is one thing a developer needs to do. It covers one or more Fixes and counts \
         once, at its highest severity."
    )
}

/// The sentence that ties the Tasks to the Fixes: "The 9 Tasks cover the 14 Fixes of the Fix plan
/// sheet. Each Task is one ticket in csv/tickets.csv."
pub fn tasks_cover_fixes(tasks: usize, fixes: usize) -> String {
    use crate::report_export::counts_prose::noun;
    let (cover, each) = if tasks == 1 {
        ("covers", "It")
    } else {
        ("cover", "Each one")
    };
    format!(
        "The {} {cover} the {} of the {FIX_PLAN} sheet. {each} is one ticket in {}.",
        noun(tasks, TASK, TASKS),
        noun(fixes, "Fix", "Fixes"),
        camerata_api_types::package_paths::TICKETS_CSV
    )
}

/// The name of the Task that holds the dependency upgrades of one repository.
pub fn dependency_task_title(repo: &str) -> String {
    if repo.is_empty() {
        "Upgrade dependencies".to_string()
    } else {
        format!("Upgrade dependencies in {repo}")
    }
}

/// What to do for that Task.
pub const DEPENDENCY_TASK_WHAT_TO_DO: &str = concat!(
    "Make the upgrades of the Fixes listed for this ",
    task_word!(),
    ". Each Fix is one upgrade and names the advisories it closes. Every package and advisory is a row of the Dependencies sheet."
);

/// The name of the Task that holds the tool-fixable lint of one repository and one tool.
pub fn lint_task_title(tool: &str, repo: &str) -> String {
    if repo.is_empty() {
        format!("Apply the {tool} configuration with auto-fix")
    } else {
        format!("Apply the {tool} configuration with auto-fix in {repo}")
    }
}

/// What to do for such a Task. `command` is the tool's own command, such as `eslint --fix`.
pub fn lint_task_what_to_do(tool: &str, command: &str) -> String {
    format!(
        "Apply the {tool} configuration and run its auto-fix ({command}) in the repo, then \
         review the diff and commit it. Every rule of the Fixes listed for this {TASK} is one \
         {tool} rewrites by itself."
    )
}

/// The title of a Task whose problems have different headlines: the worst one's, and how many
/// other problems there are.
pub(crate) fn and_other_problems(worst: &str, others: usize) -> String {
    format!(
        "{worst}, and {}",
        crate::report_export::counts_prose::noun(others, "similar problem", "similar problems")
    )
}

/// What to do for a Task of one rule in several Fixes: the rule, how many Fixes and where, and
/// where each Fix's own instruction is. The Fixes have different causes, so the Task never
/// repeats the instruction of one of them.
pub fn same_rule_task_what_to_do(rule_title: &str, fixes: usize, repos: &[String]) -> String {
    use crate::report_export::counts_prose::noun;
    let named: Vec<&str> = repos
        .iter()
        .map(String::as_str)
        .filter(|r| !r.is_empty())
        .collect();
    let place = match named.as_slice() {
        [] => String::new(),
        [one] => format!(" in {one}"),
        many => format!(
            " in {} ({})",
            noun(many.len(), "repo", "repos"),
            many.join("; ")
        ),
    };
    format!(
        "Bring the code in line with this rule: {rule_title}. It is broken in {}{place}. Each Fix \
         has its own cause and its own {H_WHAT_TO_DO} text, listed with the Fix and on the \
         {FIX_PLAN} sheet.",
        noun(fixes, "Fix", "Fixes")
    )
}

/// The estimate of the Fix a place belongs to, under the place.
pub fn estimate_line(effort: &str) -> String {
    format!(
        "{H_ESTIMATED_HOURS}: {}",
        crate::report_export::estimate::words(effort)
    )
}

/// The dependency upgrades that stand among the three things on the Fix plan.
pub fn upgrades_among_the_three(n: usize) -> String {
    use crate::report_export::counts_prose::noun;
    if n == 0 {
        return String::new();
    }
    format!(
        "The Fix plan also puts {} this early. Dependencies lists {}.",
        noun(n, "dependency upgrade", "dependency upgrades"),
        if n == 1 { "it" } else { "them" }
    )
}

/// The Estimate of a ticket of several Fixes: the sum of the estimate of each Fix, once. The Fixes
/// that have no estimate are counted apart, never folded in.
pub fn task_estimate(total: &crate::report_export::estimate::Total) -> String {
    use crate::report_export::counts_prose::noun;
    let not_estimated = total.not_estimated.len();
    if total.fixes_estimated == 0 {
        return crate::report_export::NOT_ESTIMATED.to_string();
    }
    let mut text = format!(
        "{} to {} hours in total for {}",
        total.hours_min,
        total.hours_max,
        noun(total.fixes_estimated, "Fix", "Fixes")
    );
    if not_estimated > 0 {
        text.push_str(&format!(
            "; {} {}",
            noun(not_estimated, "more Fix is", "more Fixes are"),
            crate::report_export::NOT_ESTIMATED
        ));
    }
    text
}

/// The line of a ticket that introduces the Fixes its Task covers.
pub fn task_covers_line() -> String {
    format!("This {TASK} covers these Fixes:")
}

/// One Fix of a Task, as a ticket and the Tasks sheet list it: "Missing semicolons (0123456789ab):
/// Low, 14 places", with the repository first when the Task spans several.
pub fn task_fix_line(
    repo: &str,
    label: &str,
    fix_id: &str,
    severity: &str,
    places: usize,
) -> String {
    let line = format!("{label} ({fix_id}): {severity}, {}", places_count(places));
    if repo.is_empty() {
        line
    } else {
        format!("{repo}: {line}")
    }
}

/// Where the rest of a Task's places are, when a ticket lists only the first.
pub fn task_more_places(more: usize) -> String {
    format!(
        "and {more} more places, see the {ALL_PROBLEMS} sheet, filter {H_FIX_ID} by the {H_FIX_IDS} \
         of this ticket"
    )
}

/// The last line of the description of a ticket of several Fixes.
pub fn task_places_line(places: usize) -> String {
    format!(
        "{}, listed as rows below and on the {ALL_PROBLEMS} sheet (filter {H_FIX_ID} by the \
         {H_FIX_IDS} of this ticket).",
        places_count(places)
    )
}

/// What one Task covers, as its line in the PDF says it: "14 Fixes, 212 places in acme/web", or
/// "in 3 repos (acme/api; acme/web; acme/worker)" when its Fixes are in several. Every repo the
/// Task touches is named.
pub fn task_covers(fixes: usize, places: usize, repos: &[String]) -> String {
    use crate::report_export::counts_prose::noun;
    let base = format!("{}, {}", noun(fixes, "Fix", "Fixes"), places_count(places));
    let named: Vec<&str> = repos
        .iter()
        .map(String::as_str)
        .filter(|r| !r.is_empty())
        .collect();
    match named.as_slice() {
        [] => base,
        [one] => format!("{base} in {one}"),
        many => format!(
            "{base} in {} ({})",
            noun(many.len(), "repo", "repos"),
            many.join("; ")
        ),
    }
}

/// What the PDF's roll-up calls the Tasks whose Fixes are in several repositories.
pub const ROLLUP_SEVERAL_REPOS: &str = "Several repos";

/// One area of the PDF's roll-up of the Tasks below high: "Security: 5 medium, 7 low". A count of
/// zero is left out.
pub fn rollup_area_line(area: &str, medium: usize, low: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if medium > 0 {
        parts.push(format!("{medium} medium"));
    }
    if low > 0 {
        parts.push(format!("{low} low"));
    }
    format!("{area}: {}", parts.join(", "))
}

/// The sentence above the PDF's roll-up.
///
/// `listed` is how many Tasks are listed above it: with none, the rest are not "other" Tasks.
pub fn rollup_intro(tasks: usize, listed: usize) -> String {
    use crate::report_export::counts_prose::noun;
    let (one, many) = if listed > 0 {
        ("other Task is", "other Tasks are")
    } else {
        ("Task is", "Tasks are")
    };
    format!(
        "{} medium or low, counted here by repo and area. Each one is a row of the {TASKS} sheet \
         and a ticket.",
        noun(tasks, one, many)
    )
}

/// The sentence above the PDF's list of critical and high Tasks.
pub fn task_lines_intro() -> String {
    format!(
        "One line for each critical or high {TASK}, grouped by area and in the order to do them. \
         The {TASKS} sheet opens each {TASK} to its Fixes, and the {FIX_PLAN} and {ALL_PROBLEMS} \
         sheets hold the text and the places of each Fix."
    )
}

/// "problem" or "problems" for a count.
pub fn problems_word(n: usize) -> &'static str {
    if n == 1 {
        "problem"
    } else {
        "problems"
    }
}

/// "3 problems", "1 problem": the count of open problems (the release gate's message).
pub fn problems_count(n: usize) -> String {
    format!("{n} {}", problems_word(n))
}

/// What a fix that closes several rules says of them: "Closes 6 rules: A, B". Empty for a fix
/// of one rule, which has nothing to add.
pub fn closes_rules(rules: &[String]) -> String {
    if rules.len() < 2 {
        String::new()
    } else {
        format!("Closes {} rules: {}", rules.len(), rules.join(", "))
    }
}

/// The line that points at the rest of a capped list: "and 4 more in the Fix plan sheet".
pub fn more_in_sheet(n: usize, sheet: &str) -> String {
    crate::report_export::counts_prose::more_line(n, &format!("more in the {sheet} sheet"))
}

/// The Rule ids entry of a row the finder filed under a name of its own that was then grouped
/// with a library rule (#696): the library rule, with the finder's name as detail.
pub fn fitted_rule_ids(library_rule: &str, own_name: &str) -> String {
    format!("{library_rule} (filed by the finder as {own_name})")
}

/// A rule line of a fix that covers only some of the fix's places: the rule, then where.
/// `places` are the rule's own places, named when there are few.
pub fn rule_at_places(title: &str, places: &[String], total: usize) -> String {
    const NAMED: usize = 3;
    if places.len() <= NAMED {
        format!("{title}: at {} only", places.join(", "))
    } else {
        format!(
            "{title}: at {} of {total} {} only",
            places.len(),
            places_word(total)
        )
    }
}

/// The state of a fix or a place that is decided in part: "4 of 6 rules confirmed by the reviewer;
/// the other 2: Reported by the inspection, not individually reviewed". `unit` is the word for one
/// and for several. `edited` of the undecided ones were edited by the reviewer: they are counted
/// apart, in their own words.
pub fn partly_decided(
    decided: usize,
    edited: usize,
    total: usize,
    unit: [&str; 2],
    state: &str,
) -> String {
    let untouched = total.saturating_sub(decided + edited);
    let edited = match (edited, untouched) {
        (0, _) => String::new(),
        (n, 0) => format!("; the other {n}: {EDITED_NOT_DECIDED}"),
        (n, _) => format!("; {n} more: {EDITED_NOT_DECIDED}"),
    };
    let untouched = match untouched {
        0 => String::new(),
        n => format!("; the other {n}: {NOT_INDIVIDUALLY_REVIEWED}"),
    };
    format!(
        "{decided} of {total} {} {}{edited}{untouched}",
        unit[usize::from(total != 1)],
        state.to_lowercase_first(),
    )
}

/// The state of a fix or a place where nothing is decided: `edited` of its `total` rules or
/// problems were edited by the reviewer.
pub fn nothing_decided(edited: usize, total: usize, unit: [&str; 2]) -> String {
    match edited {
        0 => NOT_INDIVIDUALLY_REVIEWED.to_string(),
        n if n >= total => EDITED_NOT_DECIDED.to_string(),
        n => partly_decided(n, 0, total, unit, EDITED_NOT_DECIDED),
    }
}

/// How the row of a place names another problem at the same place, in the Problem and the More
/// detail columns.
pub fn also_here(severity: &str, headline: &str) -> String {
    format!("Also here ({severity}): {headline}")
}

/// The names a rule group can have that say nothing about it: the "All" a group reviewer gives a
/// group that holds every place of its rule, and the review tree's name for the rows no shared
/// cause was found for.
const EMPTY_GROUP_NAMES: [&str; 2] = ["All", "No shared cause found"];

/// Whether the name of a rule group says nothing: empty, or one of [`EMPTY_GROUP_NAMES`].
pub(crate) fn group_name_says_nothing(label: &str) -> bool {
    let label = label.trim();
    label.is_empty()
        || EMPTY_GROUP_NAMES
            .iter()
            .any(|n| label.eq_ignore_ascii_case(n))
}

/// What a Fix is called where only its name is shown: the name of its rule group, or the title of
/// its rule when that name says nothing. The workbook and the review screens name a Fix by it.
pub(crate) fn name_of_fix(label: &str, rule_title: &str) -> String {
    if group_name_says_nothing(label) {
        rule_title.trim().to_string()
    } else {
        label.trim().to_string()
    }
}

/// A Fix named beside another: the name of what it fixes and its id, so a reader knows what it is
/// about and still finds it by the id. With no name of its own, the id alone.
pub fn fix_named(label: &str, fix_id: &str) -> String {
    let label = label.trim();
    if label.is_empty() || label == H_FIX {
        format!("Fix {fix_id}")
    } else {
        format!("{label} ({fix_id})")
    }
}

/// What a Fix says of a Fix split from the same one: the same change, in another repository.
/// `fix` is the other one as [`fix_named`] writes it.
pub fn same_change_in(fix: &str, repo: &str) -> String {
    format!("{repo}: {fix}")
}

/// What a Fix says of itself when it is one repository's part of a change found in several.
pub fn repository_line(repo: &str) -> String {
    format!("{H_REPO}: {repo}")
}

/// What a fix says of another it shares places with. `fix` is the other one as [`fix_named`]
/// writes it.
pub fn shares_places_with(fix: &str, places: usize) -> String {
    format!("{places} {} with {fix}", places_word(places))
}

trait LowercaseFirst {
    fn to_lowercase_first(&self) -> String;
}

impl LowercaseFirst for str {
    fn to_lowercase_first(&self) -> String {
        let mut chars = self.chars();
        match chars.next() {
            Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }
}

// ── The Glossary ────────────────────────────────────────────────────────────────────────

/// One term and what it means, with the places a reader meets it.
#[derive(Debug, Clone, Copy)]
pub struct GlossaryEntry {
    pub term: &'static str,
    pub meaning: &'static str,
    pub where_you_meet_it: &'static str,
    /// For a key term: its place among the key terms (1 is first) and its plain wording, one or
    /// two sentences for a reader who may not be a developer. `None` for every other term.
    pub key: Option<(u8, &'static str)>,
}

impl GlossaryEntry {
    /// Mark the entry a key term, with its place in the list and its plain wording.
    const fn key(mut self, rank: u8, plain: &'static str) -> Self {
        self.key = Some((rank, plain));
        self
    }
}

/// The heading of the short glossary: the PDF page after the executive summary and the first
/// block of the Glossary sheet.
pub const KEY_TERMS: &str = "Key terms";
/// The line under that heading.
pub const KEY_TERMS_INTRO: &str = "The few words to know first, in plain language. The Glossary sheet of the workbook defines every term and every column.";
/// The line under that heading on the Glossary sheet, where the full list follows.
pub const KEY_TERMS_SHEET_INTRO: &str = "The few words to know first, in plain language. Every term and every column is defined in the rows below them.";
/// The most key terms, and the most words in the plain wording of one. A test holds the list to
/// both, so the short glossary stays short.
pub const KEY_TERMS_MAX: usize = 15;
pub const KEY_TERM_MAX_WORDS: usize = 40;
/// An advisory in a package used only for development (#692).
pub const DEVELOPMENT_ONLY: &str = "Development-only";
/// The Glossary term and key term for the list of model stages (#584).
pub const MODEL_STAGES: &str = "Model stages";
/// The Glossary term and key term for one file and line.
pub const TERM_PLACE: &str = "Place";

// ── Key terms diagram (#743) ─────────────────────────────────────────────────────────────
// A small picture of how the first key terms nest: a Task holds its Fixes, each Fix holds its
// problems and each problem is at one place. The PDF draws it beside those terms on the Key terms
// page and the Glossary sheet draws it above its Key terms block, both from
// [`key_terms_diagram`], with the package's own counts under it
// (`report_export::counts_prose::key_terms_diagram_line`). Rules are not boxes: one line says a
// problem can break more than one rule.

/// The heading of the diagram.
pub const KEY_TERMS_DIAGRAM: &str = "How the key terms fit together";
/// The line under the diagram on rules, which are not drawn.
pub const KEY_TERMS_DIAGRAM_RULES_LINE: &str =
    "A problem can break more than one rule. It lists every rule it breaks at its place.";
/// The line under the diagram on the shape it draws: two Fixes of one Task in two repos.
pub const KEY_TERMS_DIAGRAM_SHAPE_LINE: &str = concat!(
    "A Fix is one cause in one repo, so the same change in two repos is two Fixes in one ",
    task_word!(),
    "."
);

/// The words that join the package's own counts under the diagram: "This report: 5 Tasks covering
/// 5 Fixes. It has 6 problems in all, not counting dependency advisories." The counts themselves
/// are `report_export::counts_prose::key_terms_diagram_line`'s.
pub const KEY_TERMS_COUNTS_LEAD: &str = "This report:";
/// Between the Tasks and the Fixes they cover.
pub const KEY_TERMS_COUNTS_COVERING: &str = "covering";
/// Before the problems: the second sentence of the counts.
pub const KEY_TERMS_COUNTS_HAS: &str = "It has";
/// After the problems: every one of them, in a Task or not.
pub const KEY_TERMS_COUNTS_IN_ALL: &str = "in all";
/// What the problems leave out. The count is the problems of the package: a dependency advisory
/// is listed apart, and a row ruled out is no problem.
pub const KEY_TERMS_COUNTS_NOT_COUNTING: &str = "not counting dependency advisories";

/// How far the Glossary sheet sets a box of the diagram in under the box that holds it. Spaces, not
/// a cell indent, because a spreadsheet program that drops cell formatting keeps them, so the
/// nesting shows wherever the sheet is opened.
pub const KEY_TERMS_DIAGRAM_STEP: &str = "      ";

/// One box of the Key terms diagram: a key term, a few words on what this box is, and the boxes
/// inside it. A box with nothing inside is drawn as a line of its holder, not as a box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramBox {
    pub term: &'static str,
    pub note: &'static str,
    pub inside: Vec<DiagramBox>,
}

impl DiagramBox {
    /// Every box in reading order with its depth: this box at `depth`, then the boxes inside it.
    pub fn flatten(&self, depth: usize) -> Vec<(usize, &DiagramBox)> {
        let mut out = vec![(depth, self)];
        for b in &self.inside {
            out.extend(b.flatten(depth + 1));
        }
        out
    }

    /// The terms the diagram draws, each once, in the order it first draws them.
    pub fn terms(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for (_, b) in self.flatten(0) {
            if !out.contains(&b.term) {
                out.push(b.term);
            }
        }
        out
    }
}

/// The diagram (#743): one Task that holds two Fixes, the same change in two repos. The first Fix
/// holds two problems and the second one, and each problem is at one place.
pub fn key_terms_diagram() -> DiagramBox {
    let problem = || DiagramBox {
        term: H_PROBLEM,
        note: "Something wrong",
        inside: vec![DiagramBox {
            term: TERM_PLACE,
            note: "One file and line",
            inside: Vec::new(),
        }],
    };
    DiagramBox {
        term: TASK,
        note: "One ticket",
        inside: vec![
            DiagramBox {
                term: H_FIX,
                note: "One cause, in repo A",
                inside: vec![problem(), problem()],
            },
            DiagramBox {
                term: H_FIX,
                note: "The same change, in repo B",
                inside: vec![problem()],
            },
        ],
    }
}

/// The key terms, in reading order: each term with its plain wording. They are entries of
/// [`GLOSSARY_ENTRIES`] marked as key, so the PDF, the workbook and the docs read one list.
pub fn key_terms() -> Vec<(&'static str, &'static str)> {
    let mut marked: Vec<(u8, &'static str, &'static str)> = GLOSSARY_ENTRIES
        .iter()
        .filter_map(|e| e.key.map(|(rank, plain)| (rank, e.term, plain)))
        .collect();
    marked.sort_by_key(|(rank, _, _)| *rank);
    marked
        .into_iter()
        .map(|(_, term, plain)| (term, plain))
        .collect()
}

/// The Result of a rule that was looked at everywhere and is neither found nor clean.
pub const NOTHING_TO_REPORT_NOT_CLEAN: &str = "Nothing to report, not counted as clean";
/// Opens the reason beside it.
pub const NOT_COUNTED_AS_CLEAN: &str = "Not counted as clean: ";

/// Every term the client package uses, defined once. Sheet names and every column header used
/// on more than one sheet are here; a test holds the workbook to it.
pub const GLOSSARY_ENTRIES: &[GlossaryEntry] = &[
    // The nouns of the package.
    e(
        "Fix",
        "One cause and one change that covers a whole set of problems in one repo. A Fix counts once, at the severity of the highest problem or advisory it covers, however many it covers.",
        "Fix plan; the Fixes row on Start here; the Fix column on All problems",
    )
    .key(2, "One change that clears a set of problems with the same cause in one repo."),
    e(
        "Covers",
        "What a Fix covers: the places still to fix and, for a package upgrade, the advisories still to fix.",
        "Fix plan; the Fix lines of the PDF; the tickets file",
    ),
    e(
        "Rule group",
        "The rows of one rule that share one cause. A fix is made of one or more rule groups.",
        "How problems were grouped",
    ),
    e(
        NOT_INDIVIDUALLY_REVIEWED,
        concat!(
            "The inspection reported it, and no reviewer has confirmed it, ruled it out or decided it in any other way. ",
            "Where only a part of a fix or a place is decided, the cell counts both parts. How many there are is on Start here."
        ),
        "The Decision so far column of Fix plan, All problems, Your conventions and Dependencies; How this was done in the report; the files for tools",
    ),
    e(
        NEEDS_CLIENT_CONFIRMATION,
        "The reviewer proposes to accept the risk, and you have not confirmed that yet. Until you \
         do, the problem is open: it counts as open and stays in its fix and its ticket. How many \
         there are is on Start here.",
        "The Decision so far column of Fix plan, All problems, Your conventions and Dependencies; the tickets; the files for tools",
    ),
    e(
        EDITED_NOT_DECIDED,
        concat!(
            "A reviewer read it and changed its text or another detail of it, but has not confirmed it, ruled it out or decided it in any other way. ",
            "These are counted on their own on Start here."
        ),
        "The Decision so far column of Fix plan, All problems, Your conventions and Dependencies; How this was done in the report; the files for tools",
    ),
    e(
        "Mixed",
        "Shown as Mixed, see rules: the rules of a fix were decided differently, so the Rules column and the reviewer decisions say which way each went.",
        "The Decision so far column of Fix plan and All problems",
    ),
    e(
        "Same change in",
        "The other fixes that are the same change in another repo: a fix is in one repo, so a change found in several is one fix for each.",
        "Fix plan; the tickets file",
    ),
    e(
        TASK,
        concat!(
            "One thing a developer needs to do. It covers one or more Fixes, sometimes in several repos. Counted once, at its highest severity. A ",
            task_word!(),
            " is one ticket in ",
            camerata_api_types::pkg_tickets_csv!(),
            "."
        ),
        concat!(
            "The ",
            tasks_word!(),
            " sheet; the ",
            tasks_word!(),
            " row on Start here; the ",
            task_word!(),
            " column of Fix plan; the tickets file; the PDF"
        ),
    )
    .key(1, concat!(
            "One thing a developer needs to do. It covers one or more Fixes and counts once, at its highest severity. Each ",
            task_word!(),
            " is one ticket."
        )),
    e(
        TASKS,
        concat!(
            "One row for each ",
            task_word!(),
            ", with the Fixes it covers, how many they are and their highest severity. The tickets file has the same rows."
        ),
        "The What to fix tabs",
    ),
    e(
        H_TASK_ID,
        concat!(
            "A code that names one ",
            task_word!(),
            ". It matches a row of the ",
            tasks_word!(),
            " sheet and one ticket. A ",
            task_word!(),
            " of one Fix has the Fix id of that Fix."
        ),
        "The technical columns; the tickets file",
    ),
    e(
        H_FIX_IDS,
        concat!(
            "The Fix id of every Fix a ",
            task_word!(),
            " covers, one to a line."
        ),
        concat!("The technical columns of ", tasks_word!(), "; the tickets file"),
    ),
    e(
        H_FIX_LIST,
        concat!(
            "The Fixes a ",
            task_word!(),
            " covers, one to a line, each with its severity and its places."
        ),
        TASKS,
    ),
    e(
        H_FIXES,
        concat!("How many Fixes a ", task_word!(), " covers."),
        concat!(tasks_word!(), "; the Fixes row on Start here"),
    ),
    e(
        "Shares places with",
        "The other fixes that list the same place without one containing the other, with how many of this fix's own places to do each of them lists too. A whole file counts as one place.",
        "Fix plan",
    ),
    e(
        TERM_PLACE,
        "One file and line, or one whole file, where a problem was seen.",
        "File and Line columns; every Places count",
    )
    .key(4, "One file and line, or one whole file, where a problem was seen."),
    e(
        "Problem",
        "What was found at a place. A problem lists every rule it breaks there.",
        "All problems; the Problem column",
    )
    .key(3, "Something wrong that we found at one place in your code."),
    e(
        "Area",
        "The part of your system a rule belongs to, such as Security or Tests.",
        "Area columns; the scorecard on Start here",
    ),
    e(
        "Rule",
        "One thing we looked for.",
        "Rules checked; the Rule and Rules columns",
    )
    .key(5, "One thing we looked for in your code."),
    e(
        TERM_ALSO_MATCHES,
        "A rule that another problem at the same place also breaks. The problem that heads the place lists it, and each such rule keeps its own severity, kind and decision.",
        concat!("All problems; the Rules column; the also_matches field of ", camerata_api_types::pkg_inspection_json!()),
    ),
    e(
        "Rule id",
        "The short code that names a rule. Tools read it, and you can quote it when you ask us about a rule.",
        "The technical columns at the right of every table",
    ),
    e(
        "Fix order",
        "When to do a fix: First, Next or Later. First is every critical problem, every high problem whose effort is low or not estimated and every problem the reviewer marked as tech debt to resolve now. Next is every high problem whose effort is medium or high. Later is every medium, low or info problem and every problem the reviewer put off as tech debt. A fix with several problems has the earliest order among them. A fix with no place for action says its class instead: Needs a decision, when a reviewer must rule on it first, or Information only.",
        "Fix plan; All problems; Needs a decision",
    )
    .key(8, "When to do a fix. First means before the others, Next means after those and Later means it can be planned for a later time."),
    e(
        "First",
        "Fix order: do this fix before the others. Every critical problem, every high problem whose effort is low or not estimated and every problem the reviewer marked as tech debt to resolve now.",
        "Fix plan; All problems",
    ),
    e(
        "Next",
        "Fix order: do this fix after the First ones. Every high problem whose effort is medium or high.",
        "Fix plan; All problems",
    ),
    e(
        "Later",
        "Fix order: plan this fix after the Next ones. Every medium, low or info problem and every problem the reviewer put off as tech debt.",
        "Fix plan; All problems",
    ),
    e(
        "Information only",
        "A fix or a place with nothing to change now, only something to read. A fix that is information only is a Fix plan row and is counted with the fixes to do.",
        "Fix plan; All problems",
    ),
    e(
        "Severity",
        "How bad the problem is if it is left alone: Critical, High, Medium or Low. Info marks an observation that is not a defect, such as a convention noted.",
        "Every table of problems; the scorecard on Start here",
    )
    .key(6, "How bad a problem is if it is left alone. Critical is the worst, then High, Medium and Low."),
    e(
        "Major problem",
        "A problem rated Critical or High. The reviewer is shown every major problem and decides it, whatever the review budget.",
        "Start here; How this was done in the report",
    )
    .key(7, "A problem rated critical or high."),
    e(
        "Info",
        "A severity for an observation that is not a defect, such as a convention noted. It counts in the Low column of the scorecard.",
        "The Severity column; the scorecard on Start here",
    ),
    e(
        "Effort",
        "A rough size of the change: low, medium or high. On All problems it is the size at this place, on the Fix plan the size of the whole fix.",
        "Fix plan; All problems",
    ),
    e(
        "Estimated hours of the fix",
        "The range of hours for the whole fix, however many places it has. It is the same at every place of the fix, so count it once.",
        "Tasks; Fix plan; All problems",
    ),
    e(
        "Confidence",
        "How sure the review is that the problem is real: High, Low or Disputed. Low has three causes. One is that the review marked the problem unsure. Another is that no published standard backs it. The third is that it reads as a convention to consider. Only the first means the review was unsure, and only those problems are always read in person. Disputed means the review judged it probably not a real problem. A Low problem waits on Needs a decision until a reviewer decides it.",
        "All problems; Needs a decision",
    )
    .key(13, "How sure the review is that a problem is real."),
    e(
        MODEL_STAGES,
        "The stages of the inspection that called a model, listed as Inspection models by stage on the Start here sheet and in How this was done in the report. The stages are Finder (Finder and the checks across repos on a project of several repos), Rule matching (whether a problem the finder named itself matches a rule in the library), Group review, Duplicate check, Clone check, Fix text, Calibration, Problem detail, Alternative options and Deep security review. A stage that made no model call is left off. Each stage names the model it ran on, its reasoning effort and whether it ran in batch or live. Reasoning effort is how much the model was asked to think before it answered; it is not the Effort of a fix. Batch means the calls went through the model provider's batch service; live means each call was answered as it was made. A stage that says effort not recorded is from an inspection saved before the effort was recorded.",
        "Start here (Inspection models by stage); How this was done in the report",
    )
    .key(14, "The stages of the inspection that called a model. Each names the model it ran on and its reasoning effort. The list is in How this was done and on the Start here sheet."),
    e(
        "Needs a decision",
        "A reviewer must rule on the problem before you act on it. On the Fix plan, a fix whose places wait for a decision says Needs a decision in the Fix order column and is counted with the fixes to do.",
        "The Needs a decision sheet; the column of that name on All problems; the Fix order column of Fix plan",
    )
    .key(9, "A person who reviews the report must decide whether this is a real problem before you act on it."),
    e(
        "Ruled out",
        "Looked at and not a problem. The reason is on the Ruled out sheet.",
        "The Ruled out sheet",
    )
    .key(10, "Looked at and found not to be a problem. The reason is written down."),
    e(
        "Convention",
        "A habit your code already follows, everywhere or in most places.",
        "Your conventions; Departures",
    ),
    e(
        "Departure",
        "A place where your code departs from a convention it mostly follows.",
        "The Departures sheet",
    ),
    e(
        "Source",
        "Who found it: Deterministic, Model-reviewed, Reviewer or Tool followed by the tool's name. The files for tools write AI-advisory for Model-reviewed and Preview for Tool.",
        "All problems; Needs a decision",
    ),
    e(
        "Deterministic",
        "Found by a fixed check and not by a model. The same code gets the same answer every time.",
        "The Source column; Rules checked",
    ),
    e(
        "Model-reviewed",
        "Found by a model reading your code, or found by a fixed check and confirmed by a model. A second inspection can decide it differently. It may cite a related standard.",
        "The Source column; Rules checked",
    ),
    e(
        "Tool",
        "Found by an outside analysis tool that ran during the inspection.",
        "The Source column; Rules checked",
    ),
    e(
        "Related standard",
        "A published standard matched to a model-reviewed problem by topic. It is not a rule we checked.",
        "The Standard cited column",
    ),
    e(
        "Standard cited",
        "The published standard, such as an OWASP or CWE entry, behind the rule.",
        "All problems; Rules checked",
    ),
    e(
        "Reviewed in person",
        "Yes when a person read the problem in your code. Blank means it was not reviewed in person: the engine checked it against your files where it quotes a line of them.",
        "All problems; Dependencies",
    ),
    e(
        "Review budget",
        "How many places a person reads in person in one inspection, set from the amount of code. Every place with a major problem and every place the review marked unsure is put before the reviewer, whatever the budget. Start here says how many places still wait for a decision.",
        "Start here; the PDF's most serious problems",
    ),
    e(
        "Engine verified",
        "Checked by the engine against your files, without a person reading it.",
        "How problems were grouped",
    ),
    e(
        H_GENERAL_ADVICE,
        "What the rule advises for any code, cut to the languages and frameworks we found in your \
         repo. It stands behind the fix written for your code.",
        "Fix plan",
    ),
    e(
        "Standard fix",
        "The rule's own guidance, not written for your code.",
        "The Fix type column",
    ),
    e(
        "Tailored fix",
        "A fix written for your code that passed our checks.",
        "The Fix type column",
    ),
    e(
        "Fix type",
        "Whether the fix text is a Tailored fix or a Standard fix.",
        "All problems; Departures",
    ),
    e(
        "Kind",
        "What a row is: a defect, a departure, a convention, no convention, a rule that could not be completed or a dependency advisory. Tools read it; people use the sheet it sits on.",
        "The technical columns",
    ),
    e(
        "Carried from an earlier inspection",
        "A problem carried forward unchanged because only changed files were inspected again. The column holds the earlier commit.",
        "The Carried from column",
    ),
    e(
        "Carried from",
        "The commit of the earlier inspection a problem was carried forward from. Blank when it was found this time.",
        "The technical columns of All problems",
    ),
    e(
        "Dependency advisory",
        "A published vulnerability in a package you depend on.",
        "The Dependencies sheet",
    )
    .key(11, "A dependency is a package your code uses. An advisory is a published warning about a weakness in one."),
    e(
        DEVELOPMENT_ONLY,
        "An advisory in a package used only for development, such as a build or test tool, and not by the running product. Its severity is lowered one level and never below Low. The original severity is still shown. It is lowered only where the lockfile confirms the package runs no install script, which is an npm lockfile of version 2 or 3. A Yarn, Cargo, npm version 1 or pub lockfile cannot confirm it, so those advisories keep their full severity. It is never lowered for a malware advisory or an advisory known to be exploited. When no rating is published for the advisory, there is nothing to lower and it stays as it is.",
        "The Dependencies sheet",
    )
    .key(12, "An advisory in a package used only to build or test your code. Its severity is lowered one level, never below Low, only when an npm lockfile confirms no install script runs. The original severity is still shown."),
    e(
        "Status",
        "The state the engine holds a problem in: active, carried-baseline (matched to a baseline record Cantus wrote) or waived-inline (covered by a waiver comment). Whether a tool in preview found it is in the Source column. For tools.",
        "The technical columns of All problems",
    ),
    e(
        H_ROW_ID,
        "A short code that names one source row: one rule at one place. It is the same in every file of this package. A source row behind another row, such as a collapsed source, carries that row's Row id.",
        "The technical columns; All source rows",
    ),
    e(
        "Fix id",
        "A code that names one fix. It matches a row of the Fix plan.",
        "The technical columns",
    ),
    e(
        "Rule ids",
        "Every rule id behind a problem: its own rule and any rule that flagged the same place.",
        "The technical columns of All problems",
    ),
    e(
        "Review level",
        "How closely the problem was reviewed. The data files name the same levels for programs.",
        "The technical columns",
    ),
    e(
        "Merged into",
        "The Row id of the problem a reviewer merged this one into.",
        "The technical columns; Reviewer decisions",
    ),
    e(
        "Reviewer edited",
        "Yes when a reviewer changed the text of this row.",
        "The technical columns",
    ),
    e(
        "Edit ids",
        "The ids of the reviewer's edits to this row.",
        "The technical columns",
    ),
    e(
        "Standard links",
        "The web addresses of the standards cited.",
        "The technical columns of All problems",
    ),
    e(
        "Group id",
        "A code that names one group of problems: an area, a rule, a rule group or a fix.",
        "The technical columns",
    ),
    e(
        "Parent group id",
        "The Group id of the group this one sits under.",
        "How problems were grouped",
    ),
    e(
        "Inherited from",
        "The id of the group decision a decision for one place was written by.",
        "Reviewer decisions",
    ),
    // The columns.
    e(
        "Order",
        "The place of a fix in the plan: 1 is the first to do.",
        "Fix plan",
    ),
    e(
        "Places",
        "How many places a row covers, each line of a file once. On All problems and Needs a decision: the places found, accepted risks included. In the Fix plan, Tasks, How problems were grouped and the tickets file: the places to do, without what the reviewer, a baseline or a waiver accepted.",
        "Fix plan; Tasks; All problems; Needs a decision; How problems were grouped; the tickets file",
    ),
    e(
        "Place list",
        "The places a ticket names, one to a line: the file and line of each. Only in the tickets file.",
        "The tickets file",
    ),
    e(
        "Rules",
        "The rules a fix or a problem breaks, by name.",
        "Fix plan; All problems",
    ),
    e(
        "Areas",
        "The areas a fix touches.",
        "Fix plan",
    ),
    e(
        "Folders",
        "The folders that hold most of a fix's places, with how many places each holds.",
        "Fix plan",
    ),
    e(
        "Reviewed by",
        "How closely the places of a fix were reviewed.",
        "Fix plan",
    ),
    e(
        "Go to places",
        "A link to the first place of a fix on All problems.",
        "Fix plan",
    ),
    e(
        "What is wrong",
        "The cause the places of a fix share.",
        "Fix plan",
    ),
    e(
        "Why it matters to the business",
        "What can go wrong for the product, its data, its users or the people who work on it, and when it starts to matter.",
        "Fix plan; All problems; Needs a decision",
    ),
    e(
        "Why it matters technically",
        "What breaks and under what conditions.",
        "Fix plan; All problems; Needs a decision",
    ),
    e(
        "What to do",
        "The change that makes the fix.",
        "Fix plan; Departures; Dependencies",
    ),
    e(
        "What to do here",
        "The change to make at this place.",
        "All problems; Needs a decision",
    ),
    e(
        "File",
        "The file a problem was seen in.",
        "Every table of problems",
    ),
    e(
        "Line",
        "The line in the file, or whole file when the problem is the file itself.",
        "Every table of problems",
    ),
    e(
        "Repo",
        "The code repo a place is in.",
        "Every table of problems",
    ),
    e(
        "Code seen",
        "The lines of your code the problem was seen in.",
        "All problems",
    ),
    e(
        "Decision so far",
        "What a reviewer has already decided about the problem. One nobody decided reads Reported by the inspection, not individually reviewed, or, when the reviewer edited it, Reviewed and edited by the reviewer, no decision made.",
        "Fix plan; All problems; Needs a decision; Your conventions; Dependencies",
    ),
    e(
        "Why it is waiting",
        "Why a reviewer must rule on the problem first.",
        "Needs a decision",
    ),
    e(
        "Also found at",
        "Other lines a Collapsed source of the same problem cited, and a note when the same credential name is also flagged elsewhere.",
        "All problems; Your conventions",
    ),
    e(
        "Why the severity changed",
        "Why the severity is not the one the problem was first rated at: the rule's bound that moved it, or the reason of the reviewer who changed it.",
        "All problems; Dependencies",
    ),
    e(
        "What we checked",
        "The thing we looked for, in words.",
        "Your conventions; Patterns across services",
    ),
    e(
        "What your code does",
        "The convention your code follows, or the habits we saw when it follows none.",
        "Your conventions",
    ),
    e(
        "How consistently",
        "Whether your code follows the convention everywhere we looked.",
        "Your conventions",
    ),
    e(
        "Places looked at",
        "How many places we looked at to see the convention.",
        "Your conventions",
    ),
    e(
        "More detail",
        "The longer explanation behind a row.",
        "All problems; Your conventions; Not checked",
    ),
    e(
        "Where the convention came from",
        "Whether your code follows the convention or the reviewer set it, with the number of places that depart.",
        "Departures",
    ),
    e(
        "Places departing",
        "How many places depart from the convention: the places found that Where lists, and the ones a row counts without saying where. Accepted risks are included.",
        "Departures",
    ),
    e(
        "Places checked",
        "How many places we checked against the convention.",
        "Departures",
    ),
    e(
        "Worst severity",
        "The highest severity among the departing places.",
        "Departures",
    ),
    e(
        "Where",
        "The places that depart, up to a limit. All of them are on All source rows.",
        "Departures",
    ),
    e(
        "Package",
        "The software package an advisory is about.",
        "Dependencies",
    ),
    e(
        "Advisory",
        "The published description of the vulnerability.",
        "Dependencies",
    ),
    e(
        "Dependency scope",
        "Whether a package ships to production (Production), is used only to build, test or lint (Development) or cannot be told (Unknown).",
        "Dependencies",
    ),
    e(
        "Fixed in",
        "The first version of the package that has the patch.",
        "Dependencies",
    ),
    e(
        "Result",
        "What a rule found: how many places (accepted risks included) or clean.",
        "Rules checked",
    ),
    e(
        NOTHING_TO_REPORT_NOT_CLEAN,
        "The rule was looked at everywhere and there is no problem to report, but nobody can say that the code keeps it. The code does it another way than the rule says and that does no harm, or what an earlier inspection says of files that have not changed since does not show that they keep the rule. The line below the result says which.",
        "Rules checked",
    ),
    e(
        "How we checked",
        "What ran for the rule in this inspection: Deterministic, Tool, Model-reviewed or several of them. Deterministic, Model-reviewed means that a fixed check and a model both worked on it: each looked for problems, or the check found the candidates and a model decides which of them are real. Not checked when nothing ran. Not recorded when an older inspection did not keep it.",
        "Rules checked",
    ),
    e(
        "Alternative applied",
        "For a rule with several accepted ways to do a thing, the way we judged your code against.",
        "Rules checked",
    ),
    e(
        "Evidence for it",
        "The file and line that showed which alternative your code uses.",
        "Rules checked",
    ),
    e(
        "Go to fix",
        concat!(
            "A link to a row of the Fix plan: the fix for a rule's problems (or the problems when no fix covers them), or the first fix of a ",
            task_word!(),
            "."
        ),
        concat!("Rules checked; ", tasks_word!()),
    ),
    e(
        "Ruled out by",
        "Who ruled the problem out: the Reviewer or the Engine.",
        "Ruled out",
    ),
    e(
        "Reason",
        "Why, in words.",
        "Ruled out; Reviewer decisions",
    ),
    e(
        "Kind of gap",
        "What sort of thing was not checked.",
        "Not checked",
    ),
    e(
        "What",
        "The rule, file or tool that was not checked.",
        "Not checked",
    ),
    e(
        "Why",
        "Why it was not checked.",
        "Not checked",
    ),
    e(
        "Row role",
        "Whether a source row is the Primary row of a problem or a row behind it: a Collapsed source (the same problem reported by a second source).",
        "All source rows",
    ),
    e(
        "Found how many ways",
        "How many source rows share this Row id.",
        "All source rows",
    ),
    e(
        "Represented by",
        "A link to the row that stands for this source row on the other sheets.",
        "All source rows",
    ),
    e(
        "Shown on",
        "The sheet that holds the row standing for this source row.",
        "All source rows",
    ),
    e(
        "Decision id",
        "A code that names one recorded decision.",
        "Reviewer decisions",
    ),
    e(
        "Scope",
        "Whether a decision was made on one place or on a group of places.",
        "Reviewer decisions",
    ),
    e(
        "State",
        "What the decision was: confirmed, ignored, ruled out, merged and so on.",
        "Reviewer decisions",
    ),
    e(
        "Rows covered",
        "How many source rows a group decision covers. Blank for a decision on one place.",
        "Reviewer decisions",
    ),
    e(
        "Reason recorded",
        "Yes when the reviewer wrote a reason down.",
        "Reviewer decisions",
    ),
    e(
        "Revoked",
        "Yes when the decision was later undone. It stays in the record.",
        "Reviewer decisions",
    ),
    e(
        "Ruling scope",
        "What a decision that rules a problem out or ignores it was about: This rule (only the rule it names, so other rules at the place stay open) or Whole place (nothing is wrong at the place, for any rule). Blank on any other decision and on one written before this column was filled.",
        "Reviewer decisions",
    ),
    e(
        "Carrier",
        "A decision on a place that rules the place out or ignores it: the Row id of the row that headed the place when the decision was made. Blank on any other decision.",
        "Reviewer decisions",
    ),
    e(
        "Group",
        "A group of problems: an area, a rule, a rule group or a fix.",
        "How problems were grouped",
    ),
    e(
        "Within",
        "What kind of group it is: Area, Rule, Rule group or Fix.",
        "How problems were grouped",
    ),
    e(
        "Under",
        "The group this one sits under.",
        "How problems were grouped",
    ),
    e(
        "Cause",
        "Why the places of a fix belong together.",
        "How problems were grouped",
    ),
    e(
        "Summary",
        "A short account of the group.",
        "How problems were grouped",
    ),
    e(
        "Reviewed with others like it",
        "Problems a reviewer ruled on as part of a group of problems that share one cause.",
        "How problems were grouped",
    ),
    e(
        "Term",
        "The word being defined.",
        "Glossary",
    ),
    e(
        "Plain meaning",
        "What the word means in this package.",
        "Glossary",
    ),
    e(
        "Where you meet it",
        "The sheets and columns where the word shows up.",
        "Glossary",
    ),
    e(
        "Sheet",
        "A tab of this workbook.",
        "Start here",
    ),
    e(
        "What it is",
        "One line on what a sheet holds.",
        "Start here",
    ),
    e(
        "Rows",
        "How many rows a sheet holds.",
        "Start here",
    ),
    e(
        "Back to Start here",
        "A link at the top of every sheet that returns you to the Start here page.",
        "Every sheet",
    ),
    // The sheets.
    e(
        "Start here",
        "The first page: what this file is, a link to every sheet, the scorecard and the facts of the inspection.",
        "The first tab",
    ),
    e(
        "Glossary",
        "This sheet: what every word and column means.",
        "The second tab",
    ),
    e(
        "Fix plan",
        "One row for each fix, in the order to do them.",
        "The What to fix tabs",
    ),
    e(
        "All problems",
        "Every problem once, with the place it was seen and what to do there.",
        "The What to fix tabs",
    ),
    e(
        "Your conventions",
        "What your code already does consistently, and where it has no single habit.",
        "The What to fix tabs",
    ),
    e(
        "Departures",
        "Where your code departs from a convention it mostly follows.",
        "The What to fix tabs",
    ),
    e(
        "Dependencies",
        "Known vulnerabilities in the packages you depend on.",
        "The What to fix tabs",
    ),
    e(
        "Rules checked",
        "Every rule we set out to check and what came of it.",
        "The What we checked tabs",
    ),
    e(
        "Patterns across services",
        "How each service follows each rule, patterns and differences alike: violated in some places, clean, no single way, not applicable, not fully checked or not reviewed. It is an observation, so it carries no severity.",
        "The What we checked tabs, for projects of several repos",
    ),
    e(
        "Pattern",
        "How one service follows one rule: violated in some places, clean, no single way, not applicable, not fully checked or not reviewed. A difference between services is a pattern too.",
        "Patterns across services",
    ),
    e(
        "Not checked",
        "What we could not or did not check: rules that could not finish, rules that did not run, files we did not read.",
        "The What we checked tabs",
    ),
    e(
        "All source rows",
        "The raw record: every row the engine produced, including the collapsed source rows behind a merged problem. This is the one sheet where a problem can be listed more than once.",
        "The For reviewers tabs",
    ),
    e(
        "Reviewer decisions",
        "Every decision a reviewer recorded, with the reason where it is shared with you.",
        "The For reviewers tabs",
    ),
    e(
        "How problems were grouped",
        "How problems were gathered into areas, rules, rule groups and fixes, with the counts at each step.",
        "The For reviewers tabs",
    ),
    // The technical band.
    e(
        "Technical (ids for tooling)",
        "The grey columns at the right of every table, closed by default. Open them with the plus sign above the columns. They hold ids and codes for tools; you do not need them to read the sheet.",
        "The right edge of every table",
    ),
];

/// A glossary entry, spelled short.
const fn e(
    term: &'static str,
    meaning: &'static str,
    where_you_meet_it: &'static str,
) -> GlossaryEntry {
    GlossaryEntry {
        term,
        meaning,
        where_you_meet_it,
        key: None,
    }
}

/// The line that opens the generated glossary block in `docs/CLIENT_PACKAGE.md`.
pub const GLOSSARY_BLOCK_START: &str = "<!-- glossary:start -->";
/// The line that closes the generated glossary block in `docs/CLIENT_PACKAGE.md`.
pub const GLOSSARY_BLOCK_END: &str = "<!-- glossary:end -->";

/// The client Glossary as a Markdown table, from the same [`GLOSSARY_ENTRIES`] the workbook's
/// Glossary sheet prints (the reviewers' extra terms are not in a client file, so they are not
/// here). `docs/CLIENT_PACKAGE.md` holds this between [`GLOSSARY_BLOCK_START`] and
/// [`GLOSSARY_BLOCK_END`], and a test holds the file to it.
pub fn glossary_markdown() -> String {
    let cell = |s: &str| s.replace('|', "\\|");
    let mut out = format!(
        "**{KEY_TERMS}.** {KEY_TERMS_INTRO}\n\n| {H_TERM} | {H_PLAIN_MEANING} |\n|---|---|\n"
    );
    for (term, plain) in key_terms() {
        out.push_str(&format!("| {} | {} |\n", cell(term), cell(plain)));
    }
    out.push_str(&format!(
        "\n**Every term.**\n\n| {H_TERM} | {H_PLAIN_MEANING} | {H_WHERE_YOU_MEET_IT} |\n|---|---|---|\n"
    ));
    for e in GLOSSARY_ENTRIES {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            cell(e.term),
            cell(e.meaning),
            cell(e.where_you_meet_it)
        ));
    }
    out
}

/// Terms only a reviewer's export defines.
/// The Glossary rows of the framework surfaces (#488, #490), printed only in a package that shows
/// framework references, so a package without them keeps its Glossary as it was.
pub const FRAMEWORK_GLOSSARY_ENTRIES: &[GlossaryEntry] = &[
    e(
        "Framework references",
        "The published framework items a problem's rule relates to, from the rule's own mapping: the framework, the item and how the rule relates to it (relates to, or evidence for). They are material for your own review and say nothing about whether your product or organization follows any framework.",
        "All problems, Fix plan",
    ),
    e(
        "Framework items",
        "One row for each framework item at least one problem relates to, with the number of problems and their Row ids. An item no problem relates to is not listed.",
        "The What we checked tabs",
    ),
];

pub const INTERNAL_GLOSSARY_ENTRIES: &[GlossaryEntry] = &[
    e(
        "Escalated",
        "Yes when the group reviewer put the place in the architect's queue. Reviewers only.",
        "The technical columns of an internal export",
    ),
    e(
        "Escalation line",
        "The cut-off below which an escalated place is not read in person. Reviewers only.",
        "An internal export",
    ),
    e(
        "Review flags",
        "Notes the engine left on a row for a reviewer. Reviewers only.",
        "The technical columns of an internal export",
    ),
    e(
        "Held",
        "Why a row waits for a reviewer's ruling before a client may receive it. Reviewers only.",
        "The technical columns of an internal export",
    ),
    e(
        POSSIBLE_FALSE_POSITIVE,
        "The engine has its own reasons to doubt this row, listed beside it, so a reviewer can look \
         at it first. It stays a problem until a reviewer marks it Ruled out: the flag never \
         hides, drops or lowers anything. Reviewers only.",
        "The technical columns and Start here of an internal export; the review screens",
    ),
    e(
        FpReason::GroupReviewerDoubt.label(),
        FpReason::GroupReviewerDoubt.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        FpReason::CalibrationDoubt.label(),
        FpReason::CalibrationDoubt.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        FpReason::TestCodeOnly.label(),
        FpReason::TestCodeOnly.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        FpReason::ConventionRuleAtMediumOrHigher.label(),
        FpReason::ConventionRuleAtMediumOrHigher.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        FpReason::EvidenceNotFound.label(),
        FpReason::EvidenceNotFound.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        FpReason::SeverityFromRuleMinimum.label(),
        FpReason::SeverityFromRuleMinimum.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        FpReason::ModelOnly.label(),
        FpReason::ModelOnly.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        FpReason::FinderUnsure.label(),
        FpReason::FinderUnsure.sentence(),
        FP_REASON_WHERE,
    ),
    e(
        POSSIBLE_DUPLICATE,
        "Another fix has a problem within a few lines of this one in the same file, so the two may \
         be one problem found twice. Those fixes are named in the Possible duplicate of column. Both \
         stay problems until a reviewer rules on them: the hint never hides, merges or lowers \
         anything. Reviewers only.",
        "The technical columns and Start here of an internal export; the review screens",
    ),
];

/// Where a reader meets a reason of the Possible false positive flag.
const FP_REASON_WHERE: &str =
    "The Possible false positive column of an internal export; the review screens";

// ── The vocabulary map: one term for each concept ───────────────────────────────────────

/// One concept the package talks about, the one client term for it, and the older words that
/// meant the same concept and are retired in its favour.
///
/// A word is retired only when another term owns its concept. A word that no concept in this
/// table owns is free to be used for what it plainly means.
#[derive(Debug, Clone, Copy)]
pub struct Concept {
    /// What the concept is, in a few words.
    pub concept: &'static str,
    /// The one term a client reads for it.
    pub term: &'static str,
    /// Words that used to name the same concept. None may appear in a human-facing workbook
    /// string, matched as whole words and ignoring case.
    pub retired: &'static [&'static str],
}

const fn k(concept: &'static str, term: &'static str, retired: &'static [&'static str]) -> Concept {
    Concept {
        concept,
        term,
        retired,
    }
}

/// Every concept of the client package. A term names exactly one concept; a retired word is
/// recorded against exactly one term.
///
/// Un-retired when Zach set the rule (a word stays retired only if a term owns its concept):
/// - "pattern": it now names the Patterns across services concept (how each service follows each
///   rule), so it is owned, not retired;
/// - "remediation" on its own: only "remediation plan" was the old name of the Fix plan;
/// - "action-needed": the PDF scorecard's status chip is not a workbook concept.
pub const CONCEPTS: &[Concept] = &[
    k(
        "one cause, one change, any number of places",
        "Fix",
        &["remediation item"],
    ),
    k(
        "one thing a developer needs to do, covering one or more fixes; one ticket",
        TASK,
        &[],
    ),
    k(
        "the rows of one rule that share one cause",
        "Rule group",
        &["sub-group", "subgroup", "sub group"],
    ),
    k(
        "anything nobody decided",
        NOT_INDIVIDUALLY_REVIEWED,
        // "Open" was the word too, but it is also an ordinary one ("other rules stay open").
        &["unresolved"],
    ),
    k("a fix whose rules were decided differently", "Mixed", &[]),
    k(
        "the fixes in the order to do them",
        "Fix plan",
        &["remediation plan"],
    ),
    k(
        "one file and line, or one whole file",
        "Place",
        &["site", "sites"],
    ),
    k(
        "the places a ticket names, one to a line",
        "Place list",
        &[],
    ),
    k(
        "what was found at a place",
        "Problem",
        &["finding", "findings", "headline", "candidate"],
    ),
    k(
        "the part of the system a rule belongs to",
        "Area",
        &["category", "categories"],
    ),
    k("one thing we looked for", "Rule", &[]),
    k(
        "a rule another row at the same place carries",
        TERM_ALSO_MATCHES,
        &[],
    ),
    k("when to do a fix", "Fix order", &["sequence", "bucket"]),
    k("fix order, first", "First", &["fix first", "do now"]),
    k("fix order, second", "Next", &["do next"]),
    k("fix order, last", "Later", &["backlog"]),
    k(
        "a reviewer must rule before the client acts",
        "Needs a decision",
        &["held for review", "needs review"],
    ),
    k(
        "looked at and not a problem",
        "Ruled out",
        &[
            "false positive",
            "false positives",
            "thrown out",
            "discarded",
        ],
    ),
    k(
        "what a reviewer has decided so far",
        "Decision so far",
        &["disposition"],
    ),
    k("who found it", "Source", &["provenance"]),
    k(
        "the hours a fix is estimated at",
        "Estimated hours of the fix",
        &["est. hours"],
    ),
    k("the short code naming a rule", "Rule id", &["Rule ID"]),
    k(
        "the short code naming a source row",
        "Row id",
        &["Place id", "Site id"],
    ),
    k(
        "the code naming a group of problems",
        "Group id",
        &["Node id"],
    ),
    k(
        "how each service follows each rule, patterns and differences alike",
        "Patterns across services",
        &[],
    ),
    k("how bad the problem is", "Severity", &[]),
    k(
        "the severity of an observation that is not a defect",
        "Info",
        &["informational"],
    ),
    k("the size of the change", "Effort", &[]),
    k("how sure the review is", "Confidence", &[]),
    k("a habit the code follows consistently", "Convention", &[]),
    k(
        "a place that departs from a convention",
        "Departure",
        &["deviation", "deviations"],
    ),
];

/// Terms only a reviewer's export uses, each the one name of its own concept, like a term of
/// [`CONCEPTS`] (which holds the client's terms; every one of those has a client Glossary entry).
/// "Possible false positive" is the engine doubting a row that stays a problem until a reviewer
/// rules it out; a removed false alarm is still "Ruled out".
pub const INTERNAL_TERMS: &[&str] = &[POSSIBLE_FALSE_POSITIVE, POSSIBLE_DUPLICATE];

/// The retired word found in `text`, with the term that replaced it. A word counts only as a
/// whole word (so "website" does not match "site"); machine file names are removed first. A
/// retired word written with capitals in the table (an id header) is matched as written.
pub fn banned_synonym_in(text: &str) -> Option<(&'static str, &'static str)> {
    let mut cleaned = text.to_string();
    let workbook = workbook_name("");
    for file in [DS_ALL_FINDINGS, workbook.as_str(), DS_FALSE_POSITIVES] {
        cleaned = cleaned.replace(file, " ");
    }
    let mut lower = cleaned.to_lowercase();
    // A term a concept owns is never a retired word of another concept, even when its words hold
    // one ("Possible false positive" holds "false positive", which Ruled out retired). The owned
    // term is blanked first, so only the retired word standing alone is matched.
    let owned = CONCEPTS
        .iter()
        .map(|c| (c.term, Some(c)))
        .chain(INTERNAL_TERMS.iter().map(|t| (*t, None)));
    for (term, own) in owned {
        let term = term.to_lowercase();
        let holds_retired = CONCEPTS.iter().any(|other| {
            !own.is_some_and(|c| std::ptr::eq(other, c))
                && other
                    .retired
                    .iter()
                    .any(|r| term.contains(r.to_lowercase().as_str()))
        });
        if holds_retired {
            lower = lower.replace(&term, &" ".repeat(term.len()));
        }
    }
    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
    for concept in CONCEPTS {
        for retired in concept.retired {
            if retired.chars().any(char::is_uppercase) {
                if cleaned.contains(retired) {
                    return Some((retired, concept.term));
                }
                continue;
            }
            let mut from = 0;
            while let Some(at) = lower[from..].find(retired) {
                let start = from + at;
                let end = start + retired.len();
                let before_ok = lower[..start]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !is_word_char(c));
                let after_ok = lower[end..].chars().next().is_none_or(|c| !is_word_char(c));
                if before_ok && after_ok {
                    return Some((retired, concept.term));
                }
                from = end;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glossary_terms() -> Vec<String> {
        GLOSSARY_ENTRIES
            .iter()
            .chain(INTERNAL_GLOSSARY_ENTRIES)
            .chain(FRAMEWORK_GLOSSARY_ENTRIES)
            .map(|e| e.term.to_lowercase())
            .collect()
    }

    #[test]
    fn every_sheet_name_is_a_glossary_term() {
        let terms = glossary_terms();
        for sheet in &SHEETS {
            assert!(
                terms.contains(&sheet.name.to_lowercase()),
                "the sheet {:?} has no Glossary entry",
                sheet.name
            );
        }
    }

    #[test]
    fn every_sheet_name_fits_excel_and_is_unique() {
        let mut seen = std::collections::HashSet::new();
        for sheet in &SHEETS {
            assert!(
                sheet.name.chars().count() <= SHEET_NAME_MAX_CHARS,
                "{:?} is longer than Excel allows",
                sheet.name
            );
            assert!(seen.insert(sheet.name), "{:?} is named twice", sheet.name);
        }
    }

    #[test]
    fn the_glossary_names_each_term_once() {
        let terms = glossary_terms();
        let unique: std::collections::HashSet<_> = terms.iter().collect();
        assert_eq!(
            terms.len(),
            unique.len(),
            "a Glossary term is defined twice"
        );
    }

    #[test]
    fn the_core_vocabulary_of_the_proposal_is_defined() {
        let terms = glossary_terms();
        for term in [
            "fix",
            "place",
            "problem",
            "area",
            "rule",
            "rule id",
            "fix order",
            "severity",
            "effort",
            "estimated hours of the fix",
            "confidence",
            "needs a decision",
            "ruled out",
            "convention",
            "departure",
            "deterministic",
            "model-reviewed",
            "related standard",
            "reviewed in person",
            "engine verified",
            "general advice",
            "standard fix",
            "kind",
            "carried from an earlier inspection",
            "dependency advisory",
            "status",
        ] {
            assert!(
                terms.contains(&term.to_string()),
                "the Glossary does not define {term:?}"
            );
        }
    }

    #[test]
    fn fix_order_has_one_set_of_words() {
        assert_eq!(
            [FIX_ORDER_FIRST, FIX_ORDER_NEXT, FIX_ORDER_LATER],
            ["First", "Next", "Later"]
        );
    }

    #[test]
    fn the_detail_map_names_only_real_sheets() {
        for (question, sheet) in DETAIL_MAP {
            assert!(
                sheet_info(sheet).is_some(),
                "{question:?} points at {sheet:?}, which is not a sheet"
            );
        }
    }

    #[test]
    fn no_vocabulary_string_uses_a_retired_synonym() {
        let mut strings: Vec<String> = Vec::new();
        for sheet in &SHEETS {
            strings.push(sheet.name.to_string());
            strings.push(sheet.purpose.to_string());
        }
        for e in GLOSSARY_ENTRIES.iter().chain(INTERNAL_GLOSSARY_ENTRIES) {
            strings.push(e.term.to_string());
            strings.push(e.meaning.to_string());
            strings.push(e.where_you_meet_it.to_string());
        }
        for (question, _) in DETAIL_MAP {
            strings.push(question.to_string());
        }
        // The PDF's section titles and the phrases it prints, every one built here.
        strings.extend(PDF_SECTIONS.iter().map(ToString::to_string));
        let words = crate::report_export::PdfWordsJson::new();
        strings.extend(
            camerata_api_types::not_checked::PassNotRunWhy::ALL
                .iter()
                .map(|w| w.phrase().to_string()),
        );
        strings.extend([
            words.details_intro.clone(),
            words.skipped_files_more.clone(),
            // The reasons Coverage gives for a file it did not read (item 31).
            crate::scan_ledger::SkipReason::ExcludedByAgreement.label(),
            crate::scan_ledger::SkipReason::Oversize.label(),
            crate::scan_ledger::SkipReason::ExcludedNeverRead.label(),
            crate::scan_ledger::SkipReason::NotInspectedType.label(),
            crate::onboard::files::not_inspected_in_a_list(),
            crate::scan_ledger::SkipReason::NotInspectedVersionsOnly.label(),
            crate::scan_ledger::SkipReason::Symlink.label(),
            crate::scan_ledger::SkipReason::Submodule.label(),
            crate::scan_ledger::SkipReason::NameNotText.label(),
            crate::scan_ledger::SkipReason::TooDeeplyNested.label(),
            crate::scan_ledger::SkipReason::SmartContract.label(),
            crate::scan_ledger::SkipReason::UnrecognizedType.label(),
            crate::scan_ledger::SkipReason::BinaryFile.label(),
            crate::onboard::files::binary_in_a_list(),
            crate::scan_ledger::SkipReason::CompiledBuild.label(),
            crate::onboard::files::compiled_in_a_list(),
            crate::onboard::files::smart_contract_in_a_list(),
            crate::onboard::files::unrecognized_type_in_a_list(),
            crate::onboard::files::not_inspected_versions_in_a_list(),
            closes_rules(&["A".to_string(), "B".to_string()]),
            places_count(3),
            more_in_sheet(4, FIX_PLAN),
            place_text("owner/repo", "src/a.rs", 0),
            place_text("owner/repo", "src/a.rs", 7),
        ]);
        for s in &strings {
            assert_eq!(
                banned_synonym_in(s),
                None,
                "{s:?} uses a retired word; use the term that replaced it"
            );
        }
    }

    #[test]
    fn the_pdf_sections_are_sixteen_distinct_titles_with_no_dash() {
        let unique: std::collections::HashSet<_> = PDF_SECTIONS.iter().collect();
        assert_eq!(unique.len(), 16);
        // The Key terms page is right after the executive summary (#690).
        assert_eq!(PDF_SECTIONS[2], "Executive summary");
        assert_eq!(PDF_SECTIONS[3], KEY_TERMS);
        for s in PDF_SECTIONS {
            assert!(!s.contains(['\u{2014}', '\u{2013}', '\u{00D7}']), "{s:?}");
        }
        // The titles the sheets own are the sheets' own names.
        assert!(PDF_SECTIONS.contains(&DEPENDENCIES));
        assert!(PDF_SECTIONS.contains(&YOUR_CONVENTIONS));
    }

    /// #690: the short glossary stays short. At most fifteen key terms, at most forty words in the
    /// plain wording of each, and the terms the owner listed are all there, in reading order.
    #[test]
    fn the_key_terms_are_at_most_fifteen_and_at_most_forty_words_each() {
        let keys = key_terms();
        assert!(keys.len() >= 12, "{} key terms", keys.len());
        assert!(keys.len() <= KEY_TERMS_MAX, "{} key terms", keys.len());
        for (term, plain) in &keys {
            let words = plain.split_whitespace().count();
            assert!(
                (1..=KEY_TERM_MAX_WORDS).contains(&words),
                "{term}: {words} words"
            );
            assert!(plain.ends_with('.'), "{term}: {plain}");
        }
        let terms: Vec<&str> = keys.iter().map(|(t, _)| *t).collect();
        assert_eq!(
            terms,
            vec![
                TASK,
                "Fix",
                "Problem",
                "Place",
                "Rule",
                "Severity",
                // #1133: a major problem is one rated critical or high.
                "Major problem",
                "Fix order",
                "Needs a decision",
                "Ruled out",
                "Dependency advisory",
                DEVELOPMENT_ONLY,
                "Confidence",
                MODEL_STAGES,
            ]
        );
    }

    /// The key terms are entries of the one Glossary, marked as key, each with its own place in
    /// the list: no second list of terms exists to drift from the first.
    #[test]
    fn every_key_term_is_a_glossary_entry_with_its_own_rank() {
        let ranks: Vec<u8> = GLOSSARY_ENTRIES
            .iter()
            .filter_map(|e| e.key.map(|(rank, _)| rank))
            .collect();
        let unique: std::collections::BTreeSet<u8> = ranks.iter().copied().collect();
        assert_eq!(unique.len(), ranks.len(), "two key terms share a rank");
        assert_eq!(ranks.len(), key_terms().len());
        // The plain wording covers the severities, the fix orders and the development-only rule.
        let plain = |term: &str| {
            key_terms()
                .into_iter()
                .find(|(t, _)| *t == term)
                .map(|(_, p)| p)
                .unwrap()
        };
        for word in ["Critical", "High", "Medium", "Low"] {
            assert!(plain("Severity").contains(word), "{word}");
        }
        for word in [FIX_ORDER_FIRST, FIX_ORDER_NEXT, FIX_ORDER_LATER] {
            assert!(plain("Fix order").contains(word), "{word}");
        }
        // The #692 ruling, each part of it.
        let dev = plain(DEVELOPMENT_ONLY);
        // The #692 ruling as it stands: lowered only where the lockfile confirms no install script,
        // and the original severity still shown (#614). The exceptions (malware, known exploited,
        // no published rating) are in the full Glossary entry.
        assert!(dev.contains("lowered one level") && dev.contains("never below Low"));
        assert!(dev.contains("only when an npm lockfile confirms no install script runs"));
        assert!(dev.ends_with("The original severity is still shown."));
        let full = GLOSSARY_ENTRIES
            .iter()
            .find(|e| e.term == DEVELOPMENT_ONLY)
            .map(|e| e.meaning)
            .unwrap_or_default();
        assert!(full
            .contains("never lowered for a malware advisory or an advisory known to be exploited"));
        // One word for a repository across the key terms, and the plain one.
        for (term, text) in key_terms() {
            assert!(
                !text.contains("repositor") && !text.contains("codebase"),
                "{term}: {text}"
            );
        }
        assert!(plain("Fix").contains("one repo"));
        // Needs a decision says who decides, in plain words.
        assert!(
            plain("Needs a decision").starts_with("A person who reviews the report must decide")
        );
    }

    /// The docs block states the key terms first, from the same list.
    #[test]
    fn the_glossary_markdown_opens_with_the_key_terms() {
        let md = glossary_markdown();
        assert!(
            md.starts_with(&format!("**{KEY_TERMS}.**")),
            "{}",
            &md[..80]
        );
        for (term, plain) in key_terms() {
            assert!(md.contains(&format!("| {term} | {plain} |")), "{term}");
        }
    }

    #[test]
    fn a_whole_file_place_is_said_in_words_and_never_as_line_zero() {
        assert_eq!(place_label(0), "whole file");
        assert_eq!(place_label(12), "line 12");
        assert_eq!(
            place_text("owner/repo", "src/a.rs", 0),
            "owner/repo / src/a.rs, whole file"
        );
        assert_eq!(place_text("", "src/a.rs", 4), "src/a.rs, line 4");
    }

    #[test]
    fn the_counted_phrases_are_built_here() {
        assert_eq!(closes_rules(&["A".to_string()]), "");
        assert_eq!(
            closes_rules(&["A".to_string(), "B".to_string()]),
            "Closes 2 rules: A, B"
        );
        assert_eq!(places_count(1), "1 place");
        assert_eq!(places_count(3), "3 places");
        assert_eq!(problems_count(1), "1 problem");
        assert_eq!(problems_count(2), "2 problems");
        assert_eq!(
            more_in_sheet(4, FIX_PLAN),
            "and 4 more in the Fix plan sheet"
        );
    }

    #[test]
    fn the_retired_check_names_the_term_that_replaced_the_word_and_matches_whole_words_only() {
        assert_eq!(banned_synonym_in("Do now"), Some(("do now", "First")));
        assert_eq!(
            banned_synonym_in("the Remediation plan"),
            Some(("remediation plan", "Fix plan"))
        );
        assert_eq!(
            banned_synonym_in("a Sub-group"),
            Some(("sub-group", "Rule group"))
        );
        assert_eq!(banned_synonym_in("Sites sheet"), Some(("sites", "Place")));
        assert_eq!(banned_synonym_in("Rule ID"), Some(("Rule ID", "Rule id")));
        // #614: the id of a source row was printed as Place id, but it names a row, not a place.
        assert_eq!(banned_synonym_in("Place id"), Some(("Place id", "Row id")));
        assert_eq!(banned_synonym_in("Backlog"), Some(("backlog", "Later")));
        assert_eq!(
            banned_synonym_in("Informational"),
            Some(("informational", "Info"))
        );
        assert_eq!(
            banned_synonym_in("a Deviation"),
            Some(("deviation", "Departure"))
        );
        assert_eq!(banned_synonym_in("a website"), None);
        assert_eq!(banned_synonym_in("see json/inspection.json"), None);
    }

    /// A word an owned concept uses is not retired: "pattern" names the Patterns across services
    /// concept, and "remediation" alone was never a client term.
    #[test]
    fn a_word_that_a_term_owns_is_not_retired() {
        assert_eq!(banned_synonym_in("Patterns across services"), None);
        assert_eq!(banned_synonym_in("How one service follows a pattern"), None);
        assert_eq!(banned_synonym_in("the remediation guidance"), None);
        assert_eq!(banned_synonym_in("Action-needed"), None);
    }

    #[test]
    fn each_concept_has_exactly_one_term_and_no_term_names_two_concepts() {
        let mut terms = std::collections::HashSet::new();
        let mut concepts = std::collections::HashSet::new();
        for c in CONCEPTS {
            assert!(!c.term.is_empty() && !c.concept.is_empty());
            assert!(
                terms.insert(c.term.to_lowercase()),
                "the term {:?} names two concepts",
                c.term
            );
            assert!(
                concepts.insert(c.concept),
                "the concept {:?} has two terms",
                c.concept
            );
        }
    }

    #[test]
    fn each_retired_word_is_recorded_against_exactly_one_term_and_is_never_a_current_term() {
        let terms: std::collections::HashSet<String> =
            CONCEPTS.iter().map(|c| c.term.to_lowercase()).collect();
        let mut seen = std::collections::HashMap::new();
        for c in CONCEPTS {
            for r in c.retired {
                // A retired word spelled with capitals is a spelling of an id header, matched
                // as written, and differs from its term only in case.
                if r.chars().any(char::is_uppercase) {
                    continue;
                }
                assert!(
                    !terms.contains(&r.to_lowercase()),
                    "{r:?} is retired in favour of {:?} yet is itself a current term",
                    c.term
                );
                if let Some(other) = seen.insert(r.to_lowercase(), c.term) {
                    panic!("{r:?} is retired for both {other:?} and {:?}", c.term);
                }
            }
        }
    }

    #[test]
    fn every_term_in_the_map_has_a_glossary_entry_with_a_plain_definition() {
        for c in CONCEPTS {
            let entry = GLOSSARY_ENTRIES
                .iter()
                .find(|e| e.term.eq_ignore_ascii_case(c.term))
                .unwrap_or_else(|| panic!("the term {:?} has no Glossary entry", c.term));
            assert!(
                entry.meaning.split_whitespace().count() >= 3,
                "{:?} needs a plain definition",
                c.term
            );
        }
    }

    /// Whether the doc block may be rewritten: only for `UPDATE_CLIENT_PACKAGE_DOC=1`, and never
    /// when `CI` is set.
    fn regeneration_requested(update: Option<&str>, ci: bool) -> bool {
        update == Some("1") && !ci
    }

    #[test]
    fn the_doc_block_is_rewritten_only_for_exactly_1_and_never_in_ci() {
        assert!(regeneration_requested(Some("1"), false));
        assert!(!regeneration_requested(Some("0"), false));
        assert!(!regeneration_requested(Some(""), false));
        assert!(!regeneration_requested(None, false));
        assert!(!regeneration_requested(Some("1"), true));
    }

    /// A place or a fix whose undecided parts are of two kinds counts each on its own, and a part
    /// the reviewer edited is never called "not individually reviewed".
    #[test]
    fn what_the_reviewer_edited_is_counted_apart_from_what_nobody_read() {
        let rules = ["rule", "rules"];
        assert_eq!(nothing_decided(0, 2, rules), NOT_INDIVIDUALLY_REVIEWED);
        assert_eq!(nothing_decided(2, 2, rules), EDITED_NOT_DECIDED);
        assert_eq!(
            nothing_decided(1, 2, rules),
            format!(
                "1 of 2 rules reviewed and edited by the reviewer, no decision made; the other 1: \
                 {NOT_INDIVIDUALLY_REVIEWED}"
            )
        );
        let partly = |edited| partly_decided(2, edited, 5, rules, CONFIRMED_BY_REVIEWER);
        let start = "2 of 5 rules confirmed by the reviewer";
        assert_eq!(
            partly(0),
            format!("{start}; the other 3: {NOT_INDIVIDUALLY_REVIEWED}")
        );
        assert_eq!(
            partly(3),
            format!("{start}; the other 3: {EDITED_NOT_DECIDED}")
        );
        assert_eq!(
            partly(1),
            format!(
                "{start}; 1 more: {EDITED_NOT_DECIDED}; the other 2: {NOT_INDIVIDUALLY_REVIEWED}"
            )
        );
        // An edit is no decision.
        assert!(is_undecided(EDITED_NOT_DECIDED));
    }

    /// `docs/CLIENT_PACKAGE.md` holds the client Glossary between two marker lines, rendered from
    /// [`GLOSSARY_ENTRIES`]. `UPDATE_CLIENT_PACKAGE_DOC=1` rewrites the block instead of failing.
    #[test]
    fn client_package_doc_glossary_block_matches_the_vocabulary() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/CLIENT_PACKAGE.md");
        let doc = std::fs::read_to_string(&path).expect("docs/CLIENT_PACKAGE.md must exist");
        let regenerate = regeneration_requested(
            std::env::var("UPDATE_CLIENT_PACKAGE_DOC").ok().as_deref(),
            std::env::var_os("CI").is_some(),
        );
        let how = "regenerate it with: UPDATE_CLIENT_PACKAGE_DOC=1 cargo test -p camerata-server \
                   client_package_doc_glossary_block";
        let (Some(start), Some(end)) =
            (doc.find(GLOSSARY_BLOCK_START), doc.find(GLOSSARY_BLOCK_END))
        else {
            panic!(
                "docs/CLIENT_PACKAGE.md has no {GLOSSARY_BLOCK_START} ... {GLOSSARY_BLOCK_END} \
                 block: add the two marker lines, then {how}"
            );
        };
        assert!(start < end, "the glossary markers are out of order");
        let body_from = start + GLOSSARY_BLOCK_START.len();
        let expected = format!("\n\n{}\n", glossary_markdown());
        if doc[body_from..end] == expected {
            return;
        }
        if regenerate {
            let updated = format!("{}{expected}{}", &doc[..body_from], &doc[end..]);
            std::fs::write(&path, updated).expect("write docs/CLIENT_PACKAGE.md");
            return;
        }
        panic!(
            "the glossary block of docs/CLIENT_PACKAGE.md differs from the vocabulary's \
             Glossary entries; {how}"
        );
    }

    #[test]
    fn the_possible_false_positive_flag_and_each_reason_are_reviewers_only_glossary_terms() {
        use camerata_api_types::review::FpReason;
        let internal = |term: &str| {
            INTERNAL_GLOSSARY_ENTRIES
                .iter()
                .find(|e| e.term == term)
                .copied()
        };
        let flag = internal(POSSIBLE_FALSE_POSITIVE).expect("the flag is defined");
        assert!(flag.meaning.contains(RULED_OUT), "{:?}", flag.meaning);
        for reason in FpReason::ALL {
            let entry = internal(reason.label())
                .unwrap_or_else(|| panic!("{reason:?} has no Glossary entry"));
            assert_eq!(entry.meaning, reason.sentence(), "{reason:?}");
        }
        // A client file never defines them.
        for e in GLOSSARY_ENTRIES {
            assert_ne!(e.term, POSSIBLE_FALSE_POSITIVE);
            assert!(
                FpReason::ALL.iter().all(|r| r.label() != e.term),
                "{}",
                e.term
            );
        }
    }

    #[test]
    fn possible_false_positive_is_its_own_term_and_ruled_out_keeps_false_positive() {
        // The flag is a concept of its own: the engine doubts a row that stays a problem.
        assert!(INTERNAL_TERMS.contains(&POSSIBLE_FALSE_POSITIVE));
        assert!(CONCEPTS.iter().all(|c| c.term != POSSIBLE_FALSE_POSITIVE));
        for text in [
            "Possible false positive",
            "Possible false positives first (3)",
            "2 rows flagged as possible false positives, 1 decided",
        ] {
            assert_eq!(banned_synonym_in(text), None, "{text:?}");
        }
        // A removed false alarm is still Ruled out, whatever sits beside the flag's name.
        for text in [
            "This is a false positive.",
            "False positives",
            "A possible false positive the reviewer marked a false positive",
        ] {
            assert_eq!(
                banned_synonym_in(text).map(|(_, term)| term),
                Some(RULED_OUT),
                "{text:?}"
            );
        }
    }

    #[test]
    fn possible_duplicate_is_a_reviewers_only_term_that_no_retired_word_refuses() {
        assert!(INTERNAL_TERMS.contains(&POSSIBLE_DUPLICATE));
        let entry = INTERNAL_GLOSSARY_ENTRIES
            .iter()
            .find(|e| e.term == POSSIBLE_DUPLICATE)
            .expect("the hint is defined");
        assert!(
            entry.meaning.contains("stay problems"),
            "{:?}",
            entry.meaning
        );
        assert!(GLOSSARY_ENTRIES
            .iter()
            .all(|e| e.term != POSSIBLE_DUPLICATE));
        assert!(CONCEPTS.iter().all(|c| c.term != POSSIBLE_DUPLICATE));
        for text in [
            POSSIBLE_DUPLICATE,
            POSSIBLE_DUPLICATE_OF,
            P_POSSIBLE_DUPLICATES,
            entry.meaning,
            "Possible duplicates together (3)",
            "2 fixes may duplicate another, 1 decided",
        ] {
            assert_eq!(banned_synonym_in(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_fix_named_beside_another_has_its_name_and_its_code() {
        let named = fix_named("Raw SQL in the query helpers", "ab12");
        assert_eq!(named, "Raw SQL in the query helpers (ab12)");
        assert_eq!(fix_named("  ", "ab12"), "Fix ab12");
        // A group's name that names nothing gives way to the title of its rule.
        for nothing in ["", "All", "all", "No shared cause found"] {
            assert_eq!(name_of_fix(nothing, "Bind every value"), "Bind every value");
        }
        assert_eq!(
            name_of_fix("Query helpers", "Bind every value"),
            "Query helpers"
        );
        assert_eq!(
            same_change_in(&named, "acme/web"),
            format!("acme/web: {named}")
        );
        assert_eq!(
            shares_places_with(&named, 2),
            format!("2 places with {named}")
        );
    }

    #[test]
    fn the_possible_duplicate_count_reads_in_plain_words() {
        assert_eq!(
            possible_duplicate_count_line(1, 0),
            "1 fix may duplicate another, 0 decided"
        );
        assert_eq!(
            possible_duplicate_count_line(4, 2),
            "4 fixes may duplicate another, 2 decided"
        );
        assert_eq!(
            possible_duplicate_cell(&["ab12".to_string(), "cd34".to_string()]),
            "ab12; cd34"
        );
        assert_eq!(possible_duplicate_cell(&[]), "");
    }

    #[test]
    fn the_start_here_count_reads_in_plain_words() {
        assert_eq!(
            possible_false_positive_count_line(1, 0),
            "1 row flagged as a possible false positive, 0 decided"
        );
        assert_eq!(
            possible_false_positive_count_line(12, 5),
            "12 rows flagged as possible false positives, 5 decided"
        );
        assert_eq!(possible_false_positive_cell(None), "");
    }

    #[test]
    fn no_dash_character_is_in_the_vocabulary() {
        let mut strings: Vec<&str> = Vec::new();
        for sheet in &SHEETS {
            strings.push(sheet.purpose);
        }
        for e in GLOSSARY_ENTRIES.iter().chain(INTERNAL_GLOSSARY_ENTRIES) {
            strings.push(e.meaning);
            strings.push(e.where_you_meet_it);
        }
        for s in strings {
            assert!(
                !s.contains(['\u{2014}', '\u{2013}', '\u{00D7}']),
                "{s:?} carries an em dash, an en dash or a multiplication sign"
            );
        }
    }
}

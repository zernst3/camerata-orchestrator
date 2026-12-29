//! The rules as the agent's checklist (design section 3): which rules a piece owes an answer to,
//! the text of `checklist.md`, the checks that run in code on the answers, and the way the
//! answers of a unit's pieces add up to the unit's conventions.
//!
//! With the rule index on (#787, experimental, off by default) `checklist.md` is an index: one
//! line per rule with its id, title, when it applies and its stack tags. Each rule's directive,
//! severity bounds and options move to the rule's own file under
//! [`super::room::RULES_DIR`], which the agent opens when the rule is relevant. The answer
//! contract does not change; the one new check is that a `clean`, `problems` or
//! `not_a_problem_here` answer counts only when the trace shows the rule's file was read.

use std::collections::BTreeMap;

use super::reply::Problem;
use super::ToolEvent;
use crate::scan_routing::AuditRule;

/// One option of a rule that offers several.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistOption {
    pub id: String,
    pub label: String,
    /// The way is always wrong ([`crate::choice_rules::is_fault`]), so a place listed under it becomes
    /// a finding. False under a rule that only notes which way the app does it.
    pub always_wrong: bool,
}

/// One checklist line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistRule {
    pub id: String,
    pub title: String,
    /// The project's chosen option's directive, else the rule's default. A rule that describes a
    /// choice carries every way it accepts ([`crate::choice_rules::text_for_model`]).
    pub directive: String,
    pub min_severity: Option<String>,
    pub max_severity: Option<String>,
    /// The rule is this library's own policy with no published source behind it
    /// (`verification = "policy"`). A problem cited to it and to any other rule is filed under the
    /// other one, whatever severity bounds the two have (#1642).
    pub policy: bool,
    /// The rule never reports a fault, it only notes which way the app does it. Never written into
    /// the checklist: its text says so, and the engine takes no severity or place from it.
    pub note_only: bool,
    /// Empty for a rule with no options.
    pub options: Vec<ChecklistOption>,
    /// When the rule applies: the corpus rule's `qualifies` text, on one line. `None` when the
    /// corpus does not hold the rule or the rule has no `qualifies` line (its summary is then the
    /// decision's rationale or the title, which say why the rule exists, not when it applies).
    /// Shown only on the rule index line.
    pub applies_when: Option<String>,
    /// The rule's stack tags: its corpus domain and any extra domains. Shown only on the rule
    /// index line.
    pub stacks: Vec<String>,
}

/// The rules one piece owes an answer to, sorted by id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checklist {
    pub rules: Vec<ChecklistRule>,
    /// The rule index (#787): `checklist.md` lists the rules and each rule's text is its own file.
    /// Off by default, and then nothing about the checklist differs from before.
    pub rule_index: bool,
    /// Whether the agent writes a text for each place of a problem ([`super::place_texts`]). The
    /// list reminds it, and its output is read that way.
    pub place_texts: bool,
}

/// A place the agent says it checked: a file and, when given, a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub line: Option<usize>,
}

/// The four answers a rule can get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerKind {
    Problems,
    Clean,
    NotApplicable,
    /// The letter of the rule is not met at one place, and the agent judges it is not a problem
    /// here. One place and one sentence of reason; it makes no row.
    NotAProblemHere,
}

/// How many places follow one option of a rule, and up to ten of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionCount {
    pub id: String,
    pub count: usize,
    pub places: Vec<Place>,
    /// The agent's statements that a place in `places` is no fault, although it
    /// is listed under a way that is always wrong ([`super::run`], `correct_here`).
    pub correct_here: Vec<CorrectHere>,
}

/// A listed place that is no fault, as the agent says, and what in the code shows it: the rule's text calls
/// the place correct, or what the way's label names is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectHere {
    pub place: Place,
    pub reason: String,
    /// Code that stands at the place, word for word. The engine looks for it.
    pub code: Option<String>,
    /// The accepted way of the same rule that the place follows.
    pub way: Option<String>,
}

/// The agent's answer for one rule, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleAnswer {
    pub rule: String,
    pub kind: AnswerKind,
    /// For `Problems`: the numbers of the problems that break the rule.
    pub problems: Vec<u32>,
    /// For `Clean`: up to three places checked. For `NotAProblemHere`: the one place.
    pub places: Vec<Place>,
    /// For `NotAProblemHere`: the one sentence of reason. For `NotApplicable`: an optional
    /// sentence saying what is absent (reviewer only, no row).
    pub reason: Option<String>,
    pub options: Vec<OptionCount>,
}

/// A problem the agent says breaks a rule on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    pub problem: u32,
    pub rule: String,
    /// The severity the problem gets under this rule, rated after reading the rule. `None` when
    /// the agent wrote none: the problem keeps its first rating.
    pub severity: Option<String>,
    /// The agent's own statement that the text of the rule names this very fault. False when it
    /// said nothing.
    pub named_fault: bool,
}

/// `checklist.json` as parsed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChecklistFile {
    pub citations: Vec<Citation>,
    pub answers: Vec<RuleAnswer>,
}

/// An answer after the checks: what the record may say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effective {
    Problems(Vec<u32>),
    Clean(Vec<Place>),
    /// Not applicable. Only the agent's own `not_applicable` answer gives this state; a check
    /// never changes an answer into it.
    NotApplicable,
    /// Every answer the agent gave for the rule was `not_a_problem_here`: it looked, found the
    /// letter of the rule unmet at a place it judged harmless, and reported no problem. Not clean
    /// (nothing was shown to comply), not a problem, and not "not applicable" (the rule's concern
    /// is present). Rules in this state make no row and count as assessed; the place and the
    /// reason are in [`CheckOutcome::not_a_problem_notes`].
    NotAProblemHere,
    /// The rule was not completed: the agent's answer did not hold up (a `problems` answer whose
    /// numbers resolve to nothing, a `clean` answer with no valid place). The text says why. A
    /// failed part a resume retries, never a "not applicable" and never a clean.
    NotCompleted(String),
}

impl Effective {
    /// How bad the state is when one rule has two answers: problems over not completed over clean
    /// over not a problem here over not applicable.
    fn rank(&self) -> u8 {
        match self {
            Self::Problems(_) => 4,
            Self::NotCompleted(_) => 3,
            Self::Clean(_) => 2,
            Self::NotAProblemHere => 1,
            Self::NotApplicable => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveAnswer {
    pub rule: String,
    pub state: Effective,
    pub options: Vec<OptionCount>,
}

/// A `problems` answer that names a problem that does not exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadRef {
    pub rule: String,
    pub problem: u32,
}

/// One `not_a_problem_here` answer, kept for the reviewer. Never a client row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAProblemNote {
    pub rule: String,
    pub place: Place,
    pub reason: String,
}

/// One `not_applicable` answer that gave a reason, kept for the reviewer. Never a client row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotApplicableNote {
    pub rule: String,
    pub reason: String,
}

/// The result of the checks on one piece's answers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheckOutcome {
    /// Rules on the checklist with no answer.
    pub missing: Vec<String>,
    pub bad_problem_refs: Vec<BadRef>,
    /// Rules answered `clean` with no valid checked place; recorded as not completed.
    pub downgraded_clean: Vec<String>,
    /// Rules whose state after the checks is not completed (a downgraded `clean` answer or a
    /// `problems` answer that resolves to no problem), in checklist order.
    pub not_completed: Vec<String>,
    /// With the rule index on: rules left not completed because their answer (`clean`,
    /// `problems` or `not_a_problem_here`) was given while the trace shows no read of the rule's
    /// file. In checklist order; always among [`Self::not_completed`]. Empty with the index off.
    pub unread_rule_files: Vec<String>,
    /// With the rule index on: rules whose answer stood as `not_applicable` while the trace shows
    /// no whole read of the rule's file, so the answer came from the index line alone. In
    /// checklist order. The issue judges the index on this rate (#787); empty with the index off.
    pub not_applicable_from_index: Vec<String>,
    /// With the rule index on: rules whose text was not given to the agent, that is each rule
    /// whose file the trace shows no whole read of, whatever its answer (or none). In checklist
    /// order. Empty with the index off.
    pub rules_text_not_given: Vec<String>,
    /// With the rule index on: the rule files the agent asked for and got no line of, as the
    /// room names them, each once and sorted. A path under the rules folder that this part's
    /// room does not hold (a rule routed to another part, a misspelt id), or one of the part's
    /// own rule files every read of which returned nothing. The rule's text never reached the
    /// agent, so it is reported, never passed over in silence. Empty with the index off.
    pub rule_files_not_given: Vec<String>,
    /// Citations to a rule that is not on the checklist (the problem stays uncited).
    pub foreign_citations: Vec<Citation>,
    /// Citations to a rule on the checklist about a problem that exists.
    pub valid_citations: Vec<Citation>,
    /// One answer for each checklist rule that has one, after the checks.
    pub effective: Vec<EffectiveAnswer>,
    /// Every `not_a_problem_here` answer given, whichever answer stood for its rule.
    pub not_a_problem_notes: Vec<NotAProblemNote>,
    /// Every `not_applicable` answer given with a reason.
    pub not_applicable_notes: Vec<NotApplicableNote>,
}

/// A unit's picture of one rule that offers options, from adding its pieces' option counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitConvention {
    pub rule: String,
    pub counts: BTreeMap<String, usize>,
    pub total: usize,
    /// The option with at least two thirds of the counted places, if any.
    pub convention: Option<String>,
}

/// Build the checklist: the rules with at least one of `piece_files` in scope, sorted by id.
/// `rules` are the rules the AI tier checks for the repository (the directive is the project's
/// chosen option, else the rule's default). Title, severity range and options come from `corpus`.
pub fn build(
    rules: &[AuditRule],
    corpus: &camerata_rules::RuleSet,
    piece_files: &[(String, String)],
    applies_to_routing: bool,
) -> Checklist {
    let mut sorted: Vec<&AuditRule> = rules.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    sorted.dedup_by(|a, b| a.id == b.id);
    let mut out = Vec::new();
    for rule in sorted {
        if crate::scan_routing::files_for_rule(rule, applies_to_routing, piece_files).is_empty() {
            continue;
        }
        let corpus_rule = corpus
            .get_by_id(&rule.id)
            .or_else(|| corpus.get_by_id(&rule.id.to_ascii_uppercase()));
        let options = corpus_rule
            .filter(|r| r.options.len() >= 2)
            .map(|r| {
                r.options
                    .iter()
                    .map(|o| ChecklistOption {
                        id: o.id.clone(),
                        label: o.label.clone(),
                        always_wrong: !r.note_only
                            && crate::choice_rules::is_fault(r.id_str(), &o.id, o.violates),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let title = corpus_rule.map_or_else(|| rule.id.clone(), |r| r.title.clone());
        let applies_when = corpus_rule
            .and_then(camerata_rules::Rule::qualifies)
            .map(one_line)
            .filter(|s| !s.is_empty() && *s != one_line(&title));
        out.push(ChecklistRule {
            id: rule.id.clone(),
            title,
            directive: crate::choice_rules::text_for_model(corpus_rule, &rule.directive),
            min_severity: corpus_rule.and_then(|r| r.min_severity.clone()),
            max_severity: corpus_rule.and_then(|r| r.max_severity.clone()),
            policy: corpus_rule
                .is_some_and(|r| r.verification() == camerata_rules::Verification::Policy),
            note_only: corpus_rule.is_some_and(|r| r.note_only),
            options,
            applies_when,
            stacks: corpus_rule.map(stacks_of).unwrap_or_default(),
        });
    }
    Checklist {
        rules: out,
        rule_index: false,
        place_texts: false,
    }
}

/// A corpus rule's stack tags: its domain, then its extra domains, each once, blanks left out.
fn stacks_of(rule: &camerata_rules::Rule) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in std::iter::once(&rule.domain).chain(&rule.extra_domains) {
        let d = d.trim();
        if !d.is_empty() && !out.iter().any(|o| o == d) {
            out.push(d.to_string());
        }
    }
    out
}

/// Text on one line: every run of white space (line breaks included) becomes one space.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The file name a rule id gets under the rules folder: letters, digits, `-`, `_` and `.` are
/// kept and anything else becomes `_`, so an id can never name a path outside the folder.
fn rule_file_stem(id: &str) -> String {
    let stem: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if stem.is_empty() || stem.chars().all(|c| c == '.') {
        format!("rule{}", stem.replace('.', "_"))
    } else {
        stem
    }
}

/// Why a rule's answer is not completed when its file was never read (rule index on).
const UNREAD_RULE_REASON: &str =
    "the answer was given without reading the rule's file, so it could not be used";

/// A path the way the room names it.
fn plain_path(path: &str) -> String {
    path.trim_start_matches("./").to_string()
}

/// One rule's block of the whole checklist: its heading, its directive, its severity bounds (the
/// engine holds a row to both, so they read as bounds) and its options. The same text is a rule's file with the rule
/// index on, so the two can never say different things.
fn rule_block(rule: &ChecklistRule) -> String {
    let mut out = format!("\n## {}: {}\n", rule.id, rule.title);
    out.push_str(&format!("Directive: {}\n", rule.directive));
    match (&rule.min_severity, &rule.max_severity) {
        (Some(lo), Some(hi)) => {
            out.push_str(&format!("Severity: at least {lo}, at most {hi}\n"));
        }
        (Some(lo), None) => out.push_str(&format!("Severity: at least {lo}\n")),
        (None, Some(hi)) => out.push_str(&format!("Severity: at most {hi}\n")),
        (None, None) => {}
    }
    if !rule.options.is_empty() {
        out.push_str("Options:\n");
        for o in &rule.options {
            let mark = if o.always_wrong {
                " (ALWAYS WRONG)"
            } else {
                ""
            };
            out.push_str(&format!("- {}{mark}: {}\n", o.id, o.label));
        }
    }
    out
}

/// One entry of the rule index: `- ID | Title | Stacks: ... | Text: path | When it applies: ...`.
/// A part with nothing to say is left out; the id, the title and the file always stay. "When it
/// applies" comes last, so however long it is the stacks and the file stay on the entry's first
/// line; a long entry goes on over indented lines ([`within_read_lines`]).
fn index_line(rule: &ChecklistRule, path: &str) -> String {
    let mut parts = vec![rule.id.clone(), one_line(&rule.title)];
    if !rule.stacks.is_empty() {
        parts.push(format!("Stacks: {}", rule.stacks.join(", ")));
    }
    parts.push(format!("Text: {path}"));
    if let Some(when) = &rule.applies_when {
        parts.push(format!("When it applies: {when}"));
    }
    format!("- {}\n", parts.join(" | "))
}

/// What starts each line a long line goes on over: an indent, so the line reads as part of the
/// line before it (a Markdown list item or paragraph goes on).
const CONTINUATION: &str = "  ";

/// `text` with every line longer than [`MAX_READ_LINE_CHARS`] characters wrapped onto lines of
/// at most that many: the command line Read cuts a longer line, so a line past the limit is
/// text the agent was never shown whole (#787). A line within the limit is left as it is. A long
/// line (a few of the shipped directives are) breaks at a space, the space giving way to a line break and [`CONTINUATION`]; a word longer than a line
/// is split between two characters. Nothing of the text is dropped.
///
/// [`MAX_READ_LINE_CHARS`]: super::room::MAX_READ_LINE_CHARS
fn within_read_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, end) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        out.push_str(&wrap_line(body, super::room::MAX_READ_LINE_CHARS));
        out.push_str(end);
    }
    out
}

/// One line (no line break in it) as lines of at most `max` characters, see [`within_read_lines`].
fn wrap_line(line: &str, max: usize) -> String {
    if line.chars().count() <= max {
        return line.to_string();
    }
    let indent = CONTINUATION.chars().count();
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut len = 0usize;
    // True while the current line holds nothing of the text yet (at most its indent).
    let mut fresh = true;
    for word in line.split(' ') {
        let mut rest = word;
        loop {
            let need = rest.chars().count() + usize::from(!fresh);
            if len + need <= max {
                if !fresh {
                    current.push(' ');
                }
                current.push_str(rest);
                len += need;
                fresh = false;
                break;
            }
            if !fresh {
                // The word goes to the next line; the space before it becomes the line break.
                lines.push(std::mem::replace(&mut current, CONTINUATION.to_string()));
                len = indent;
                fresh = true;
                continue;
            }
            // A word longer than a whole line: as much of it as fits, the rest on the next line.
            let split = rest
                .char_indices()
                .nth(max - len)
                .map_or(rest.len(), |(at, _)| at);
            current.push_str(&rest[..split]);
            lines.push(std::mem::replace(&mut current, CONTINUATION.to_string()));
            len = indent;
            rest = &rest[split..];
            if rest.is_empty() {
                break;
            }
        }
    }
    if !fresh {
        lines.push(current);
    }
    lines.join("\n")
}

/// The opening of `checklist.md` and its three steps. The whole checklist and the rule index
/// (#787) share it, so the answer contract never differs between them.
macro_rules! checklist_steps {
    () => {
        "# Checklist\n\n\
             You have written down everything you found. Now go through the rules below. Do these \
             three things, then write `_camerata/out/checklist.json`.\n\n\
             1. Cite. For each problem you already reported that breaks a rule on this list, \
             record the problem's number, the rule id and the problem's `severity` under \
             `citations`. When the rule says how severe such a fault is, give the problem that \
             severity, also when you rated it differently before. When the rule leaves it open, \
             keep your own. When you waver between two levels, take the higher one. When the rule's \
             own text names the very fault you found, add `named_fault: true` to the citation. \
             Leave `named_fault` out, and keep the problem, when all you can say is that the place is \
             done another way than the rule's default or most of the code. A problem that \
             breaks no rule stays as it is. Never cite a rule for a place that the rule itself calls \
             correct. If you still want to report the place for a reason of your own, the problem \
             stays without a rule.\n\
             2. Answer every rule. Give one answer for each rule, no exceptions, under `answers`: \
             `problems` (with the numbers of your problems), `clean` (with up to three places you \
             checked, each a file and line you read), `not_a_problem_here` (the letter of the rule \
             is not met at one place, and you judge it is not a problem here, never for something \
             this code needs and does not have: give that one place as `place`, a file and line you \
             read, and one sentence as `reason`, no more; this reports nothing to the client, it \
             tells the reviewer what you saw), or `not_applicable`. \
             `not_applicable` only when this part has no code of the kind the rule governs; \
             give one sentence saying what is absent. If the code is here and the safeguard is \
             missing, that is a problem, not `not_applicable`. \
             `not_a_problem_here` only when you are sure the place does no harm. If your \
             reason would name a real cost and call it small, that is a problem at low \
             severity, not `not_a_problem_here`. If your reason would be that another of your \
             problems reports it, answer `problems` with that problem's number, and if that \
             problem does not name this place, add the place to its `places` or write it as \
             its own problem. \
             When a rule is broken at one place, search the rest of your part for the same fault \
             and list every place you find. \
             When your answer is `problems`, put the places that break the rule in the `places` \
             of the problem they are an instance of. For every answer, `problems` included, \
             under options give the counts and up to ten places for each option. \
             A place that you list under an option marked ALWAYS WRONG becomes a finding. When it is \
             a fault, write it as a problem and cite the rule. When the rule's own text calls that \
             very place correct, or the code shows that what the option's label names is not there, \
             keep the place in the list and also name it in `correct_here` of that option: \
             `\"correct_here\": [{\"path\": \"src/a.rs\", \"line\": 10, \"reason\": \"One \
             sentence.\", \"code\": \"the code there that shows it\", \"way\": \"id-of-an-option\"}]`. \
             The reason says what in the code shows it. Give a proof too, which is checked: `code`, \
             copied word for word from that place, or `way`, the id of the accepted option of this rule \
             that the place follows. When the code does not show it, or a safeguard is missing at the place, leave `correct_here` out: a person then looks at \
             the place.\n\
             3. Add. Add a problem only if you would report it to this client on your own \
             judgment. Where the rule says how severe a fault is, use that. Otherwise rate it \
             yourself. If a rule asks for something this code needs and does not have, that is a problem: write \
             it. If an earlier problem already covers the place for the same reason, cite it \
             (step 1) and write no second problem. If the reason is different, it is a new \
             problem, even at the same place. When you are in doubt whether something is a \
             problem, write it with `sure: unsure`. A problem you add goes into a new problems \
             file with that rule's id as its `label`, and you cite it like the others (step 1). When \
             the rule itself calls the place correct, use a label of your own instead and cite \
             nothing. For a rule that describes a choice, a place \
             that only uses another accepted way is no problem: write none. If you do write one and \
             see no harm at the place, add `only_another_way: true` to it. Never add it to a \
             problem that names a harm or a missing safeguard. When a rule says that a fault \
             belongs to another rule or convention, leave it out only when that other rule is on \
             this list. Otherwise report it under the rule you are reading, at the severity the \
             fault deserves.\n\n"
    };
}

/// The example of `checklist.json` at the end of `checklist.md`, shared the same way.
macro_rules! checklist_example {
    () => {
        "\n\n\
         `checklist.json` looks like this:\n\n\
             {\"citations\": [{\"n\": 1, \"rule\": \"RULE-ID\", \"severity\": \"high\", \
             \"named_fault\": true}, {\"n\": 2, \"rule\": \"RULE-ID\", \"severity\": \"medium\"}], \"answers\": [{\"rule\": \"RULE-ID\", \
             \"answer\": \"clean\", \"places\": [{\"path\": \"src/a.rs\", \"line\": 10}], \"options\": \
             [{\"id\": \"option-id\", \"count\": 3, \"places\": [\"src/a.rs:10\"]}]}, \
             {\"rule\": \"OTHER-ID\", \"answer\": \"not_a_problem_here\", \"place\": {\"path\": \
             \"src/b.rs\", \"line\": 7}, \"reason\": \"One sentence.\"}, \
             {\"rule\": \"THIRD-ID\", \"answer\": \"not_applicable\", \"reason\": \"One sentence \
             saying what is absent.\"}]}\n\n"
    };
}

impl Checklist {
    /// The ids on the list, in order.
    pub fn rule_ids(&self) -> Vec<&str> {
        self.rules.iter().map(|r| r.id.as_str()).collect()
    }

    /// The same checklist with the rule index (#787) on or off.
    #[must_use]
    pub fn with_rule_index(mut self, on: bool) -> Self {
        self.rule_index = on;
        self
    }

    /// The same checklist for an agent that writes a text for each place, or not.
    #[must_use]
    pub fn with_place_texts(mut self, on: bool) -> Self {
        self.place_texts = on;
        self
    }

    /// Each rule's file path under [`super::room::RULES_DIR`], in checklist order. Two ids whose
    /// names would be the same file on a disk that ignores letter case (the command line
    /// transport writes the room to disk) get `-2`, `-3` and so on, so no rule's file replaces
    /// another's.
    pub fn rule_file_paths(&self) -> Vec<String> {
        let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
        self.rules
            .iter()
            .map(|r| {
                let stem = rule_file_stem(&r.id);
                let mut name = stem.clone();
                let mut n = 1usize;
                while !used.insert(name.to_ascii_lowercase()) {
                    n += 1;
                    name = format!("{stem}-{n}");
                }
                format!("{}{name}.md", super::room::RULES_DIR)
            })
            .collect()
    }

    /// The rule files of the rule index: each rule's path and text (its heading, directive,
    /// severity bounds and options, exactly the block the whole checklist holds for it). Empty
    /// with the rule index off.
    pub fn rule_files(&self) -> Vec<(String, String)> {
        if !self.rule_index {
            return Vec::new();
        }
        self.rule_file_paths()
            .into_iter()
            .zip(&self.rules)
            .map(|(path, rule)| {
                let text = within_read_lines(&rule_block(rule));
                (path, text.trim_start_matches('\n').to_string())
            })
            .collect()
    }

    /// The text of `_camerata/checklist.md`: the three instructions, then the rules. With the rule
    /// index on, the index instead ([`Self::render_index`]).
    pub fn render(&self) -> String {
        if self.rule_index {
            return self.render_index();
        }
        let mut out = String::from(concat!(
            checklist_steps!(),
            super::brief_text::safety_rules!(),
            checklist_example!(),
            "# Rules\n"
        ));
        out = super::place_texts::reminded(out, "# Rules\n", self.place_texts);
        for rule in &self.rules {
            out.push_str(&rule_block(rule));
        }
        within_read_lines(&out)
    }

    /// The text of `_camerata/checklist.md` with the rule index on (#787): the same three
    /// instructions and the same answer contract, a paragraph on opening a rule's file, then one
    /// line per rule: its id, title, its stack tags, the file that holds its text and when it
    /// applies, wrapped so no line is longer than one read shows whole.
    fn render_index(&self) -> String {
        let mut out = String::from(concat!(
            checklist_steps!(),
            "This list is an index: one line for each rule, with its id, its title, its stacks, \
             the file that holds its full text (its directive, severity and options) \
             and when it applies. A long line goes on over the indented lines below it. Open a rule's file and read all of it whenever the rule is \
             relevant to code you read, and always before you cite the rule or answer it \
             `problems`, `clean` or `not_a_problem_here`: such an answer for a rule whose whole \
             file you did not read is not accepted. You may answer `not_applicable` from the index line alone \
             when this part has no code of the kind the rule governs, with the one sentence \
             saying what is absent.\n\n",
            super::brief_text::safety_rules!(),
            checklist_example!(),
            "# Rule index\n\n"
        ));
        out = super::place_texts::reminded(out, "# Rule index\n", self.place_texts);
        for (rule, path) in self.rules.iter().zip(self.rule_file_paths()) {
            out.push_str(&index_line(rule, &path));
        }
        within_read_lines(&out)
    }

    /// Check the agent's answers against the problems it wrote and the trace. Nothing the model
    /// says about its own work is believed.
    ///
    /// - A `clean` answer needs a place that is a file of the piece (`piece_files`, with line
    ///   counts: not the checklist, the tree or a context file) at a line the trace shows a Read
    ///   returned. Otherwise the rule is not completed.
    /// - A `problems` answer needs problems that exist. When none of its numbers resolves (the
    ///   problem moved to the leads because its path is outside the piece, say) the rule is not
    ///   completed, never "not applicable".
    /// - When a rule has several answers the worst one stands: problems over not completed over
    ///   clean over not applicable.
    /// - A citation needs a listed rule.
    pub fn check(
        &self,
        answers: &ChecklistFile,
        problems: &[Problem],
        trace: &[ToolEvent],
        piece_files: &[(String, usize)],
    ) -> CheckOutcome {
        self.check_with_shown(answers, problems, trace, piece_files, &[])
    }

    /// [`Self::check`] where `shown_in_full` are the files a completed step showed the model in
    /// full ([`crate::ai_audit::agent_finder::AgentRun::shown_in_full`]). Every line of such a
    /// file counts as read, so a `clean` place in it holds up.
    pub fn check_with_shown(
        &self,
        answers: &ChecklistFile,
        problems: &[Problem],
        trace: &[ToolEvent],
        piece_files: &[(String, usize)],
        shown_in_full: &[String],
    ) -> CheckOutcome {
        let numbers: Vec<u32> = problems.iter().map(|p| p.n).collect();
        let line_counts: BTreeMap<String, usize> = piece_files
            .iter()
            .map(|(p, n)| (plain_path(p), *n))
            .collect();
        let mut returned: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
        for e in trace {
            if let ToolEvent::Read {
                path,
                first_line,
                lines_returned,
                ..
            } = e
            {
                if *lines_returned > 0 {
                    let first = (*first_line).max(1);
                    returned
                        .entry(plain_path(path))
                        .or_default()
                        .push((first, first + lines_returned - 1));
                }
            }
        }
        for shown in shown_in_full {
            let path = plain_path(shown);
            if let Some(&lines) = line_counts.get(&path) {
                returned.entry(path).or_default().push((1, lines.max(1)));
            }
        }
        // A place is valid when it names a file of the piece and a line a Read returned (or a
        // file a completed step showed in full).
        let place_is_valid = |p: &Place| -> bool {
            let path = plain_path(&p.path);
            let (Some(&lines), Some(line)) = (line_counts.get(&path), p.line) else {
                return false;
            };
            line >= 1
                && line <= lines
                && returned
                    .get(&path)
                    .is_some_and(|ranges| ranges.iter().any(|&(a, b)| a <= line && line <= b))
        };
        let listed: std::collections::BTreeSet<String> = self
            .rules
            .iter()
            .map(|r| r.id.to_ascii_uppercase())
            .collect();
        // With the rule index on: the lines of each rule file the Reads returned, by the file's
        // name in lower case (names are unique ignoring case, and a disk that ignores case serves
        // `rust-money-1.md` for `RUST-MONEY-1.md`). Fail closed: a trace that is empty, or holds
        // no such read, proves no rule was read.
        let mut rule_reads: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
        if self.rule_index {
            for e in trace {
                if let ToolEvent::Read {
                    path,
                    first_line,
                    lines_returned,
                    ..
                } = e
                {
                    if let (true, Some(name)) = (*lines_returned > 0, super::room::normalize(path))
                    {
                        let first = (*first_line).max(1);
                        rule_reads
                            .entry(name.to_ascii_lowercase())
                            .or_default()
                            .push((first, first + lines_returned - 1));
                    }
                }
            }
        }
        // A rule file counts as read only when the Reads cover every one of its lines: a read of
        // its heading alone did not show the directive (partial input is never good).
        let rule_files = self.rule_files();
        let read_whole = |index: usize| -> bool {
            let Some((path, text)) = rule_files.get(index) else {
                return false;
            };
            let lines = text.split_inclusive('\n').count().max(1);
            rule_reads
                .get(&path.to_ascii_lowercase())
                .is_some_and(|ranges| covers(ranges, lines))
        };
        let mut out = CheckOutcome::default();
        if self.rule_index {
            out.rule_files_not_given = rule_files_not_given(&rule_files, trace);
        }
        for (index, rule) in self.rules.iter().enumerate() {
            // An answer that needs the rule's text, for a rule whose file was not read whole.
            let unread = self.rule_index && !read_whole(index);
            if unread {
                out.rules_text_not_given.push(rule.id.clone());
            }
            let given: Vec<&RuleAnswer> = answers
                .answers
                .iter()
                .filter(|a| a.rule.eq_ignore_ascii_case(&rule.id))
                .collect();
            if given.is_empty() {
                out.missing.push(rule.id.clone());
                continue;
            }
            let mut states: Vec<(Effective, &RuleAnswer)> = Vec::new();
            for answer in given {
                let state = match answer.kind {
                    // Not applicable may be answered from the index line alone.
                    AnswerKind::Problems | AnswerKind::Clean | AnswerKind::NotAProblemHere
                        if unread =>
                    {
                        Effective::NotCompleted(UNREAD_RULE_REASON.to_string())
                    }
                    AnswerKind::NotApplicable => {
                        if let Some(reason) =
                            answer.reason.as_ref().filter(|r| !r.trim().is_empty())
                        {
                            out.not_applicable_notes.push(NotApplicableNote {
                                rule: rule.id.clone(),
                                reason: reason.trim().to_string(),
                            });
                        }
                        Effective::NotApplicable
                    }
                    AnswerKind::NotAProblemHere => {
                        // The place gets the same check as a `clean` place: a file of the
                        // piece, at a line a Read returned. Otherwise the rule is not completed
                        // and no note is kept.
                        match (answer.places.first(), answer.reason.as_ref()) {
                            (Some(place), Some(reason)) if place_is_valid(place) => {
                                out.not_a_problem_notes.push(NotAProblemNote {
                                    rule: rule.id.clone(),
                                    place: place.clone(),
                                    reason: reason.trim().to_string(),
                                });
                                Effective::NotAProblemHere
                            }
                            _ => Effective::NotCompleted(
                                "the place named for not_a_problem_here was not in a file of the \
                                 part at a line that was read"
                                    .to_string(),
                            ),
                        }
                    }
                    AnswerKind::Problems => {
                        let mut real = Vec::new();
                        for &n in &answer.problems {
                            if numbers.contains(&n) {
                                real.push(n);
                            } else {
                                out.bad_problem_refs.push(BadRef {
                                    rule: rule.id.clone(),
                                    problem: n,
                                });
                            }
                        }
                        if real.is_empty() {
                            Effective::NotCompleted(
                                "the answer named no problem that exists".to_string(),
                            )
                        } else {
                            Effective::Problems(real)
                        }
                    }
                    AnswerKind::Clean => {
                        let valid: Vec<Place> = answer
                            .places
                            .iter()
                            .filter(|p| place_is_valid(p))
                            .cloned()
                            .collect();
                        if valid.is_empty() {
                            out.downgraded_clean.push(rule.id.clone());
                            Effective::NotCompleted(
                                "no place to check was named in a file of the part at a line that was read"
                                    .to_string(),
                            )
                        } else {
                            Effective::Clean(valid)
                        }
                    }
                };
                states.push((state, answer));
            }
            // The worst answer stands; the first of equal rank, with problem numbers and places
            // of equal-rank answers joined.
            let worst = states.iter().map(|(s, _)| s.rank()).max().unwrap_or(0);
            let mut chosen: Option<(Effective, &RuleAnswer)> = None;
            for (state, answer) in states {
                if state.rank() != worst {
                    continue;
                }
                chosen = Some(match chosen.take() {
                    None => (state, answer),
                    Some((Effective::Problems(mut a), first)) => {
                        if let Effective::Problems(b) = state {
                            for n in b {
                                if !a.contains(&n) {
                                    a.push(n);
                                }
                            }
                        }
                        (Effective::Problems(a), first)
                    }
                    Some((Effective::Clean(mut a), first)) => {
                        if let Effective::Clean(b) = state {
                            for p in b {
                                if !a.contains(&p) {
                                    a.push(p);
                                }
                            }
                        }
                        (Effective::Clean(a), first)
                    }
                    Some(kept) => kept,
                });
            }
            let Some((state, answer)) = chosen else {
                continue;
            };
            // A downgraded clean that lost to a worse answer is not a downgrade of the record.
            if !matches!(state, Effective::NotCompleted(_)) {
                out.downgraded_clean.retain(|r| r != &rule.id);
            } else {
                out.not_completed.push(rule.id.clone());
                if matches!(&state, Effective::NotCompleted(why) if why == UNREAD_RULE_REASON) {
                    out.unread_rule_files.push(rule.id.clone());
                }
            }
            if unread && matches!(state, Effective::NotApplicable) {
                out.not_applicable_from_index.push(rule.id.clone());
            }
            out.downgraded_clean.dedup();
            let mut options = answer.options.clone();
            for o in &mut options {
                o.correct_here
                    .retain(|s| place_is_valid(&s.place) && o.places.contains(&s.place));
            }
            out.effective.push(EffectiveAnswer {
                rule: rule.id.clone(),
                state,
                options,
            });
        }
        for c in &answers.citations {
            if !listed.contains(&c.rule.to_ascii_uppercase()) {
                out.foreign_citations.push(c.clone());
            } else if numbers.contains(&c.problem) {
                out.valid_citations.push(c.clone());
            }
        }
        out
    }
}

/// The rule files (#787) the trace shows the agent asked for and got no line of, as the room
/// names them, each once and sorted: a path under the rules folder that is not one of `own` (the
/// part's rule files), or one of `own` that every read of returned nothing. Names are matched
/// ignoring letter case, as the read check matches them.
fn rule_files_not_given(own: &[(String, String)], trace: &[ToolEvent]) -> Vec<String> {
    let dir = super::room::RULES_DIR;
    // By the name in lower case: the name as first asked for, and whether any read returned a line.
    let mut asked: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for e in trace {
        let ToolEvent::Read {
            path,
            lines_returned,
            ..
        } = e
        else {
            continue;
        };
        let Some(name) = super::room::normalize(path) else {
            continue;
        };
        let in_rules = name.len() > dir.len()
            && name
                .get(..dir.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(dir));
        if !in_rules {
            continue;
        }
        let entry = asked
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| (name.clone(), false));
        entry.1 |= *lines_returned > 0;
    }
    let mut out: Vec<String> = asked
        .into_iter()
        .filter_map(|(lower, (named, got))| {
            match own.iter().find(|(p, _)| p.to_ascii_lowercase() == lower) {
                None => Some(named),
                Some((path, _)) if !got => Some(path.clone()),
                Some(_) => None,
            }
        })
        .collect();
    out.sort();
    out
}

/// Whether the inclusive line ranges cover every line from 1 to `lines`.
fn covers(ranges: &[(usize, usize)], lines: usize) -> bool {
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable();
    let mut next = 1usize;
    for (a, b) in sorted {
        if a > next {
            break;
        }
        next = next.max(b + 1);
    }
    next > lines
}

/// Whether a way that `n` of `of` places follow is what the app does: at least two thirds.
pub(super) fn is_convention(n: usize, of: usize) -> bool {
    n * 3 >= of * 2
}

/// Add the option counts of a unit's pieces and apply the two thirds rule: an option with at
/// least two thirds of the counted places is the unit's convention. Rules with no option rows
/// have no entry. Sorted by rule id.
///
/// A place in `correct_here` follows none of the ways. It still counts in the number that the two thirds
/// are taken of: a place that the agent calls correct must not turn another way into the convention.
pub fn combine_for_unit(piece_answers: &[Vec<EffectiveAnswer>]) -> Vec<UnitConvention> {
    let mut by_rule: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut of_no_way: BTreeMap<String, usize> = BTreeMap::new();
    for answers in piece_answers {
        for a in answers {
            if a.options.is_empty() {
                continue;
            }
            let counts = by_rule.entry(a.rule.to_ascii_uppercase()).or_default();
            for o in &a.options {
                *counts.entry(o.id.clone()).or_insert(0) += o.count;
            }
            *of_no_way.entry(a.rule.to_ascii_uppercase()).or_default() += a
                .options
                .iter()
                .map(|o| o.correct_here.len())
                .sum::<usize>();
        }
    }
    by_rule
        .into_iter()
        .map(|(rule, counts)| {
            let total: usize = counts.values().sum();
            let looked_at = total + of_no_way.get(&rule).copied().unwrap_or(0);
            let convention = counts
                .iter()
                .find(|(_, &n)| total > 0 && is_convention(n, looked_at))
                .map(|(id, _)| id.clone());
            UnitConvention {
                rule,
                counts,
                total,
                convention,
            }
        })
        .collect()
}

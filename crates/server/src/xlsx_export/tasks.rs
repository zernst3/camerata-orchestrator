//! The Task: one thing a developer needs to do (#690, the owner's definition of 2026-11-30).
//!
//! A Task covers one or more Fixes, sometimes in several repositories, and counts once, at its
//! highest severity. It is the top level of the client package: the PDF, the Start here sheet and
//! `csv/tickets.csv` speak in Tasks, one ticket for each. A Fix is the engine's unit of work and
//! is never touched here: no Fix is merged, split, hidden or counted differently. Every Fix of the
//! plan belongs to exactly one Task, so the Tasks partition the Fix plan, and the workbook opens
//! each Task to its Fixes.
//!
//! # The rules
//!
//! Applied in this order to each Fix of the plan, from what the Fix already carries and with no
//! model call, so a saved run exports its Tasks without being inspected again:
//!
//! 1. **Dependency upgrades: one Task for each repository**, "Upgrade dependencies in <repo>".
//!    Every upgrade Fix of the repository is beneath it, and so every package and advisory.
//! 2. **Tool-fixable lint: one Task for each repository and tool**, "Apply the eslint
//!    configuration with auto-fix in <repo>". A Fix is tool-fixable when every place of it still
//!    to fix was found by one linter (eslint, ruff or clippy) and by nothing else, and the tool
//!    itself said it offered an automatic fix for every rule the Fix breaks: the tool's own word
//!    recorded on the row at scan time ([`crate::onboard::Finding::tool_fixable`]: the `fix`
//!    object of an ESLint message or Ruff's fix applicability or Clippy's machine applicable
//!    suggestion). A linter's security check is never tool-fixable, even when the tool offered a
//!    safe fix. A rule folded into another row (`also_rules`) has no row of its own to carry the
//!    tool's word: once any place of the Fix carries a word, that rule is not tool-fixable. Only
//!    a Fix whose places all carry `None`, a run saved before the scan recorded the tool's word,
//!    keeps the fixed table of rules `LINTERS` below. A tool-fixable rule found in two
//!    repositories is two Tasks, one for each repository.
//! 3. **The same rule in several Fixes: one Task.** Two or more of the Fixes the rules above left
//!    whose main rule is the same rule are one Task named for the rule, whether they are in one
//!    repository or in several, with no limit on how many. Each repository's Fix is beneath it,
//!    and the Task names every repository it touches. The Task's own wording is the rule's, never
//!    one Fix's. A Fix with no rule id is never gathered, nor is a confirmed open question.
//! 4. **Anything else: one Task for each Fix.**
//!
//! Each rule is one small function (`rule_1_dependency_upgrades`, `rule_2_tool_fixable_lint`,
//! `rule_3_same_rule`) and `RULES` lists them in the order they are tried (the owner's ruling of
//! 2026-11-30: tool-fixable lint before the same rule).
//!
//! The name of the unit is written once, in [`super::vocabulary`] (`task_word`).

use std::collections::BTreeMap;

use super::subgroups::{FixFacts, SiteFact};
use super::vocabulary as v;
use crate::review_tree::FixClass;

/// A linter whose own automatic fix is one command.
struct Linter {
    /// The tool's name as a row carries it.
    tool: &'static str,
    /// The command that applies the automatic fix.
    command: &'static str,
    /// The rules the command rewrites by itself, as the tool names them. Read only for rows
    /// saved before the scan recorded the tool's own word ([`crate::onboard::Finding::tool_fixable`]).
    rules: &'static [&'static str],
}

/// The linters with an automatic fix, each with the rules that fix applies without a person
/// choosing anything. A rule that is not listed is not grouped: the Fix stays its own Task.
const LINTERS: &[Linter] = &[
    Linter {
        tool: "eslint",
        command: "eslint --fix",
        rules: &[
            // ESLint core rules whose `meta.fixable` is set.
            "array-bracket-newline",
            "array-bracket-spacing",
            "array-element-newline",
            "arrow-body-style",
            "arrow-parens",
            "arrow-spacing",
            "block-spacing",
            "brace-style",
            "comma-dangle",
            "comma-spacing",
            "comma-style",
            "computed-property-spacing",
            "curly",
            "dot-location",
            "dot-notation",
            "eol-last",
            "func-call-spacing",
            "function-paren-newline",
            "generator-star-spacing",
            "implicit-arrow-linebreak",
            "indent",
            "jsx-quotes",
            "key-spacing",
            "keyword-spacing",
            "linebreak-style",
            "lines-between-class-members",
            "logical-assignment-operators",
            "multiline-ternary",
            "new-parens",
            "newline-per-chained-call",
            "no-confusing-arrow",
            "no-div-regex",
            "no-else-return",
            "no-extra-bind",
            "no-extra-boolean-cast",
            "no-extra-label",
            "no-extra-parens",
            "no-extra-semi",
            "no-floating-decimal",
            "no-implicit-coercion",
            "no-lonely-if",
            "no-multi-spaces",
            "no-multiple-empty-lines",
            "no-regex-spaces",
            "no-trailing-spaces",
            "no-undef-init",
            "no-unneeded-ternary",
            "no-unused-labels",
            "no-useless-computed-key",
            "no-useless-rename",
            "no-useless-return",
            "no-var",
            "no-whitespace-before-property",
            "nonblock-statement-body-position",
            "object-curly-newline",
            "object-curly-spacing",
            "object-property-newline",
            "object-shorthand",
            "one-var-declaration-per-line",
            "operator-assignment",
            "operator-linebreak",
            "padded-blocks",
            "padding-line-between-statements",
            "prefer-arrow-callback",
            "prefer-const",
            "prefer-exponentiation-operator",
            "prefer-numeric-literals",
            "prefer-object-has-own",
            "prefer-object-spread",
            "prefer-template",
            "quote-props",
            "quotes",
            "rest-spread-spacing",
            "semi",
            "semi-spacing",
            "semi-style",
            "sort-vars",
            "space-before-blocks",
            "space-before-function-paren",
            "space-in-parens",
            "space-infix-ops",
            "space-unary-ops",
            "spaced-comment",
            "switch-colon-spacing",
            "template-curly-spacing",
            "template-tag-spacing",
            "unicode-bom",
            "wrap-iife",
            "yield-star-spacing",
            "yoda",
            // Plugins in wide use whose rule is fixable.
            "@typescript-eslint/array-type",
            "@typescript-eslint/consistent-type-definitions",
            "@typescript-eslint/consistent-type-imports",
            "@typescript-eslint/no-inferrable-types",
            "@typescript-eslint/prefer-as-const",
            "import/first",
            "import/newline-after-import",
            "import/no-duplicates",
            "import/order",
            "prettier/prettier",
            "react/jsx-boolean-value",
            "react/jsx-curly-brace-presence",
            "react/jsx-fragments",
            "react/self-closing-comp",
            "simple-import-sort/exports",
            "simple-import-sort/imports",
            "unused-imports/no-unused-imports",
        ],
    },
    Linter {
        tool: "ruff",
        command: "ruff check --fix",
        // Rules whose fix Ruff marks safe, so `--fix` applies it without `--unsafe-fixes`.
        rules: &[
            "COM812", "E703", "E713", "E714", "F401", "F541", "I001", "Q000", "UP009", "UP015",
            "UP034", "W291", "W292", "W391", "W605",
        ],
    },
    Linter {
        tool: "clippy",
        command: "cargo clippy --fix",
        // Lints whose suggestion Clippy marks machine applicable.
        rules: &[
            "clippy::bool_comparison",
            "clippy::clone_on_copy",
            "clippy::collapsible_else_if",
            "clippy::collapsible_if",
            "clippy::explicit_iter_loop",
            "clippy::into_iter_on_ref",
            "clippy::len_zero",
            "clippy::manual_range_contains",
            "clippy::needless_borrow",
            "clippy::needless_lifetimes",
            "clippy::needless_question_mark",
            "clippy::needless_return",
            "clippy::redundant_clone",
            "clippy::redundant_closure",
            "clippy::redundant_field_names",
            "clippy::redundant_pattern_matching",
            "clippy::redundant_static_lifetimes",
            "clippy::single_char_pattern",
            "clippy::single_component_path_imports",
            "clippy::to_string_in_format_args",
            "clippy::uninlined_format_args",
            "clippy::unnecessary_cast",
            "clippy::unused_unit",
            "clippy::useless_conversion",
        ],
    },
];

/// How a Task was drawn: the rule of the module doc that made it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TaskKind {
    /// Rule 1: the dependency upgrades of one repository.
    Dependencies { repo: String },
    /// Rule 2: the tool-fixable lint of one repository and one tool.
    Lint { repo: String, tool: String },
    /// Rule 3: the Fixes whose main rule is this rule.
    SameRule { rule_id: String },
    /// Rule 4: one Fix.
    OneFix { fix_id: String },
}

impl TaskKind {
    /// The wire name of the kind in `json/inspection.json`.
    pub fn wire(&self) -> &'static str {
        match self {
            Self::Dependencies { .. } => "dependency_upgrades",
            Self::SameRule { .. } => "same_rule",
            Self::Lint { .. } => "tool_fixable_lint",
            Self::OneFix { .. } => "one_fix",
        }
    }

    /// Twelve hex digits, the same on every export. A Task of rule 4 has the Fix id of its Fix.
    fn id(&self) -> String {
        use sha2::{Digest, Sha256};
        let key = match self {
            Self::OneFix { fix_id } => return fix_id.clone(),
            Self::Dependencies { repo } => format!("task\ndependencies\n{repo}"),
            Self::SameRule { rule_id } => format!("task\nrule\n{rule_id}"),
            Self::Lint { repo, tool } => format!("task\nlint\n{repo}\n{tool}"),
        };
        Sha256::digest(key.as_bytes())
            .iter()
            .take(6)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// One Task: one thing a developer needs to do, the Fixes it covers and one ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskFacts {
    pub id: String,
    pub kind: TaskKind,
    pub title: String,
    /// What to do, said once for the Task.
    pub what_to_do: String,
    /// The positions in the plan of the Fixes it covers, in plan order. Never empty.
    pub fixes: Vec<usize>,
    /// The highest severity among its Fixes, in title case: the severity the Task counts at.
    pub severity: String,
    /// The earliest Fix order among its Fixes, or Needs a decision when any Fix of it does.
    pub class: FixClass,
    /// The list "to do" of the Task ([`crate::review_tree::place_list`]).
    pub places: Vec<crate::onboard::SitePlace>,
    /// The repositories of its Fixes, once each and sorted.
    pub repos: Vec<String>,
    /// The area of its first Fix (the first when that Fix spans several).
    pub area: String,
}

impl TaskFacts {
    /// Whether the Task covers several Fixes.
    pub fn is_several(&self) -> bool {
        self.fixes.len() > 1
    }
}

/// The class of a Task from the classes of its Fixes: the earliest Fix order, except that a Task
/// holding a Fix that needs a decision is never First (or Next or Later): it reads as needing a
/// decision, so it is never taken as work to start.
fn merge_class(a: FixClass, b: FixClass) -> FixClass {
    if a == FixClass::NeedsDecision || b == FixClass::NeedsDecision {
        FixClass::NeedsDecision
    } else {
        a.min(b)
    }
}

/// The repository a Fix is in (a Fix is in one repository, #612).
pub(crate) fn repo_of(g: &FixFacts) -> String {
    g.to_do
        .first()
        .map(|s| s.repo.clone())
        .unwrap_or_else(|| g.repo.clone())
}

/// The linter whose own automatic fix makes the change of `g`, when `g` is tool-fixable (rule 2
/// of the module doc).
fn tool_fixable(g: &FixFacts) -> Option<&'static Linter> {
    if g.is_dependency || g.to_do.is_empty() {
        return None;
    }
    // Every row still to fix was found by one tool, and by nothing else.
    let [tool] = g.found_by.as_slice() else {
        return None;
    };
    let linter = LINTERS.iter().find(|l| l.tool.eq_ignore_ascii_case(tool))?;
    if g.rules.is_empty() {
        return None;
    }
    // Every rule the Fix breaks is one the tool said it offered a fix for, or one the fixed
    // table lists when the row was saved before the scan recorded the tool's word. A linter's
    // security check is never tool-fixable, and a rule folded into another row with no row of
    // its own is not tool-fixable once any place of the Fix carries a word.
    let any_tool_word = g.to_do.iter().any(|s| s.tool_fixable.is_some());
    let all_fixable = g.rules.iter().all(|rule| {
        if crate::lint_rule_is_security(linter.tool, &rule.rule_id) {
            return false;
        }
        let on_table = linter.rules.contains(&rule.rule_id.as_str());
        let sites: Vec<&SiteFact> = g
            .to_do
            .iter()
            .filter(|s| s.counted_rule_id == rule.rule_id)
            .collect();
        if sites.is_empty() {
            !any_tool_word && on_table
        } else {
            sites.iter().all(|s| s.tool_fixable.unwrap_or(on_table))
        }
    });
    all_fixable.then_some(linter)
}

fn severity_rank(severity: &str) -> u8 {
    super::severity_rank(&severity.to_ascii_lowercase())
}

// ── The rules, one small function each ──────────────────────────────────────────────────
//
// Each rule says whether it draws the Task of a Fix. [`RULES`] lists them in the order they are
// tried, so changing which rule goes first, or what one rule selects, is a change of a few lines
// here and nowhere else.

/// What the rules know about the plan as a whole.
struct PlanFacts<'a> {
    /// How many Fixes have each main rule, among the Fixes the rules before the same-rule rule
    /// leave: a dependency upgrade and a tool-fixable Fix are not counted, so a rule is "in
    /// several Fixes" only when several Fixes are left for it.
    fixes_of_rule: BTreeMap<&'a str, usize>,
}

impl<'a> PlanFacts<'a> {
    fn of(plan: &[&'a FixFacts]) -> Self {
        let mut fixes_of_rule: BTreeMap<&'a str, usize> = BTreeMap::new();
        for g in plan
            .iter()
            .filter(|g| !g.is_dependency && tool_fixable(g).is_none())
        {
            *fixes_of_rule.entry(g.rule_id.as_str()).or_default() += 1;
        }
        Self { fixes_of_rule }
    }
}

/// Rule 1: a dependency upgrade belongs to the Task of its repository.
fn rule_1_dependency_upgrades(g: &FixFacts, _: &PlanFacts) -> Option<TaskKind> {
    g.is_dependency
        .then(|| TaskKind::Dependencies { repo: repo_of(g) })
}

/// Rule 2: a tool-fixable Fix belongs to the Task of its repository and its tool.
fn rule_2_tool_fixable_lint(g: &FixFacts, _: &PlanFacts) -> Option<TaskKind> {
    tool_fixable(g).map(|linter| TaskKind::Lint {
        repo: repo_of(g),
        tool: linter.tool.to_string(),
    })
}

/// Rule 3: a Fix whose main rule is the main rule of another Fix too belongs to that rule's Task.
/// A Fix with no rule id is never gathered: nothing says two such Fixes are the same thing. Nor is
/// one of a confirmed open question: that id only says who asked.
fn rule_3_same_rule(g: &FixFacts, plan: &PlanFacts) -> Option<TaskKind> {
    let shared = !g.rule_id.is_empty()
        && !crate::review_tree::questions::is_question(&g.rule_id)
        && plan
            .fixes_of_rule
            .get(g.rule_id.as_str())
            .copied()
            .unwrap_or(0)
            > 1;
    shared.then(|| TaskKind::SameRule {
        rule_id: g.rule_id.clone(),
    })
}

/// The title of a Task: the fault to fix, never the rule it breaks (a rule says how code should
/// be, so as a title it reads as if that were the fault). Every surface reads this title, and the
/// release gate holds each of them to the ticket's (`release_gate::tasks_check`).
///
/// - The headline of its problems when all of them share one.
/// - Otherwise the name the group reviewer gave the one Fix, when it says what is wrong.
/// - Otherwise the headline of the most severe problem, with the number of other problems.
///
/// `fallback` is the title when no problem has a headline.
fn fault_title(fixes: &[&FixFacts], fallback: &str) -> String {
    let mut sites: Vec<&SiteFact> = fixes.iter().flat_map(|g| &g.to_do).collect();
    // Stable: of the problems of one severity the first of the plan leads.
    sites.sort_by_key(|s| severity_rank(&s.severity));
    let mut headlines: Vec<String> = Vec::new();
    for site in sites {
        let headline = title_of_headline(&site.headline);
        if !headline.is_empty() && !headlines.iter().any(|h| h.eq_ignore_ascii_case(&headline)) {
            headlines.push(headline);
        }
    }
    let named = match fixes {
        [one] if !one.label.starts_with(SAME_CAUSE) => title_of_headline(&one.label),
        _ => String::new(),
    };
    match headlines.as_slice() {
        [one] => one.clone(),
        _ if !v::group_name_says_nothing(&named) => named,
        [] => fallback.to_string(),
        [worst, others @ ..] => v::and_other_problems(worst, others.len()),
    }
}

/// How the engine starts the name of a group it made itself (`review_tree::grouping`). What
/// follows says how the places were matched ("the same captured object"), never what is wrong.
const SAME_CAUSE: &str = "Same cause: ";

/// A headline as a title: on one line, without code marks and without its full stop.
fn title_of_headline(headline: &str) -> String {
    let line = headline.split_whitespace().collect::<Vec<_>>().join(" ");
    let plain = crate::client_text::without_code_marks(&line);
    let plain = plain.trim();
    match plain.strip_suffix('.') {
        Some(cut) if !cut.ends_with('.') => cut.trim_end().to_string(),
        _ => plain.to_string(),
    }
}

/// The title of a Task of one Fix, which its own ticket in `csv/tickets.csv` carries too (#1024).
pub(crate) fn one_fix_title(g: &FixFacts) -> String {
    let named = if g.cause.is_empty() {
        &g.label
    } else {
        &g.cause
    };
    let fallback = if v::group_name_says_nothing(named) {
        g.rule_title.clone()
    } else {
        format!("{}: {named}", g.rule_title)
    };
    fault_title(&[g], &fallback)
}

/// The rules in the order they are tried. A Fix none of them takes is its own Task (rule 4).
const RULES: [fn(&FixFacts, &PlanFacts) -> Option<TaskKind>; 3] = [
    rule_1_dependency_upgrades,
    rule_2_tool_fixable_lint,
    rule_3_same_rule,
];

/// The Task of `g`: the first rule that takes it, else rule 4.
fn kind_of(g: &FixFacts, plan: &PlanFacts) -> TaskKind {
    RULES
        .iter()
        .find_map(|rule| rule(g, plan))
        .unwrap_or_else(|| TaskKind::OneFix {
            fix_id: g.id.clone(),
        })
}

/// The Tasks of `plan` (the Fixes of the plan, in plan order), in the order of the first Fix of
/// each. Every Fix of `plan` is in exactly one Task.
pub(crate) fn tasks_of(plan: &[&FixFacts]) -> Vec<TaskFacts> {
    let facts = PlanFacts::of(plan);
    let mut out: Vec<TaskFacts> = Vec::new();
    let mut made: BTreeMap<TaskKind, usize> = BTreeMap::new();
    for (i, g) in plan.iter().enumerate() {
        let kind = kind_of(g, &facts);
        let repo = repo_of(g);
        if let Some(at) = made.get(&kind) {
            let task = &mut out[*at];
            task.fixes.push(i);
            if severity_rank(&g.severity) < severity_rank(&task.severity) {
                task.severity = g.severity.clone();
            }
            task.class = merge_class(task.class, g.class);
            if !task.repos.contains(&repo) {
                task.repos.push(repo);
                task.repos.sort();
            }
            continue;
        }
        let (title, what_to_do) = match &kind {
            TaskKind::Dependencies { repo } => (
                v::dependency_task_title(repo),
                v::DEPENDENCY_TASK_WHAT_TO_DO.to_string(),
            ),
            // The wording of a Task of one rule is written once every Fix is gathered, below: it
            // is never that of one of its Fixes.
            TaskKind::SameRule { .. } => (String::new(), String::new()),
            TaskKind::Lint { repo, tool } => (
                v::lint_task_title(tool, repo),
                v::lint_task_what_to_do(
                    tool,
                    LINTERS
                        .iter()
                        .find(|l| l.tool == tool)
                        .map_or("", |l| l.command),
                ),
            ),
            TaskKind::OneFix { .. } => (one_fix_title(g), g.what_to_do().to_string()),
        };
        made.insert(kind.clone(), out.len());
        out.push(TaskFacts {
            id: kind.id(),
            kind,
            title,
            what_to_do,
            fixes: vec![i],
            severity: g.severity.clone(),
            class: g.class,
            places: Vec::new(),
            repos: vec![repo],
            area: g
                .category
                .split(", ")
                .next()
                .unwrap_or_default()
                .to_string(),
        });
    }
    // A Task of one rule says what the rule asks, how many Fixes that is and where they are, and
    // points to each Fix's own text. The Fixes are separate because their causes differ, so no
    // one Fix's instruction stands for the Task.
    for task in &mut out {
        // The list "to do" of the Task is that of its Fixes: a place that two of them share is one.
        let of_fixes = task.fixes.iter().flat_map(|i| &plan[*i].to_do_places);
        task.places = crate::review_tree::distinct_places(of_fixes.cloned());
        if matches!(task.kind, TaskKind::SameRule { .. }) {
            let fixes: Vec<&FixFacts> = task.fixes.iter().map(|i| plan[*i]).collect();
            let rule = if fixes[0].rule_title.is_empty() {
                &fixes[0].label
            } else {
                &fixes[0].rule_title
            };
            task.title = fault_title(&fixes, rule);
            task.what_to_do = v::same_rule_task_what_to_do(rule, task.fixes.len(), &task.repos);
        }
    }
    out
}

/// The Task each Fix of `plan` belongs to, by Fix id: the Task's position in `tasks`.
pub(crate) fn task_of_fix(plan: &[&FixFacts], tasks: &[TaskFacts]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for (t, task) in tasks.iter().enumerate() {
        for i in &task.fixes {
            out.insert(plan[*i].id.clone(), t);
        }
    }
    out
}

/// One Task as `json/inspection.json` lists it, for tools and for the release gate's recount.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TaskJson {
    pub id: String,
    pub title: String,
    /// `dependency_upgrades`, `same_rule`, `tool_fixable_lint` or `one_fix`: the rule that drew it.
    pub kind: String,
    /// The Fix ids it covers, in plan order.
    pub fix_ids: Vec<String>,
    /// The highest severity among its Fixes, lower case.
    pub severity: String,
    /// The places still to fix, over all its Fixes.
    pub places: usize,
    /// The estimate of the Task, the ticket's words: of its Fixes, each once.
    #[serde(default)]
    pub estimate: String,
    /// The repositories of its Fixes.
    pub repos: Vec<String>,
    /// The rule of a `same_rule` Task; absent otherwise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rule_id: String,
    /// The tool of a `tool_fixable_lint` Task; absent otherwise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tool: String,
}

/// The Tasks as `json/inspection.json` lists them.
pub(crate) fn tasks_json(plan: &[&FixFacts], tasks: &[TaskFacts]) -> Vec<TaskJson> {
    tasks
        .iter()
        .map(|t| TaskJson {
            id: t.id.clone(),
            title: t.title.clone(),
            kind: t.kind.wire().to_string(),
            fix_ids: t.fixes.iter().map(|i| plan[*i].id.clone()).collect(),
            severity: t.severity.to_ascii_lowercase(),
            places: t.places.len(),
            estimate: super::tickets::estimate_of(
                &t.fixes.iter().map(|i| plan[*i]).collect::<Vec<_>>(),
            ),
            repos: t.repos.clone(),
            rule_id: match &t.kind {
                TaskKind::SameRule { rule_id } => rule_id.clone(),
                _ => String::new(),
            },
            tool: match &t.kind {
                TaskKind::Lint { tool, .. } => tool.clone(),
                _ => String::new(),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report_export::urgency::Urgency;

    #[test]
    fn every_linter_lists_each_rule_once() {
        for linter in LINTERS {
            let mut seen = std::collections::BTreeSet::new();
            for rule in linter.rules {
                assert!(seen.insert(*rule), "{} lists {rule} twice", linter.tool);
            }
            assert!(!linter.rules.is_empty());
        }
    }

    #[test]
    fn no_security_check_of_a_linter_is_on_a_list() {
        // A linter's security checks keep their own Task: `eslint-plugin-security` ids and Ruff's
        // `S` rules (flake8-bandit).
        for linter in LINTERS {
            for rule in linter.rules {
                assert!(!rule.contains("security"), "{rule}");
                let is_ruff_s = linter.tool == "ruff"
                    && rule.starts_with('S')
                    && rule[1..].bytes().all(|b| b.is_ascii_digit());
                assert!(!is_ruff_s, "{rule}");
            }
        }
    }

    #[test]
    fn the_id_of_a_task_is_twelve_hex_digits_and_the_same_every_time() {
        let lint = |repo: &str, tool: &str| TaskKind::Lint {
            repo: repo.to_string(),
            tool: tool.to_string(),
        };
        let a = lint("acme/web", "eslint").id();
        assert_eq!(a.len(), 12);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(a, lint("acme/web", "eslint").id());
        assert_ne!(a, lint("acme/api", "eslint").id());
        assert_ne!(a, lint("acme/web", "ruff").id());
        let deps = TaskKind::Dependencies {
            repo: "acme/web".to_string(),
        };
        assert_ne!(a, deps.id());
        // A Task of one Fix has that Fix's id.
        let one = TaskKind::OneFix {
            fix_id: "0123456789ab".to_string(),
        };
        assert_eq!(one.id(), "0123456789ab");
    }

    use crate::review_tree::FixOrder;
    use crate::xlsx_export::subgroups::{FixRule, RuleState, SiteFact};

    /// A Fix of `rule` in `repo`, found by `tool` (empty for a row no outside tool found), with
    /// its own instruction text.
    fn fix(id: &str, repo: &str, rule: &str, tool: &str, severity: &str) -> FixFacts {
        let at = crate::onboard::site_place(repo, "src/a.js", 3, rule, "");
        let site = SiteFact {
            site_id: format!("site-{id}"),
            repo: repo.to_string(),
            path: "src/a.js".to_string(),
            line: 3,
            place_subject: String::new(),
            advisory_id: String::new(),
            severity: severity.to_string(),
            headline: String::new(),
            places: vec![at.clone()],
            compared_with: None,
            check: None,
            review_level: String::new(),
            escalated: false,
            decided: String::new(),
            edited: false,
            waiting: String::new(),
            rule_id: rule.to_string(),
            counted_rule_id: rule.to_string(),
            rule_title: format!("Title of {rule}"),
            rule_known: true,
            citation: String::new(),
            also_rules: Vec::new(),
            // The rules never read a place's class; only `review_tree/places.rs` builds one for
            // action.
            class: FixClass::InformationOnly,
            tool: tool.to_string(),
            tool_fixable: None,
            urgency: Urgency::of_severity(severity),
        };
        FixFacts {
            id: id.to_string(),
            members: vec![format!("sub:{id}")],
            label: format!("Label of {id}"),
            named_by_a_person: false,
            cause: String::new(),
            summary: String::new(),
            why_business: String::new(),
            why_technical: String::new(),
            rule_id: rule.to_string(),
            rule_title: format!("Title of {rule}"),
            rules: vec![FixRule {
                rule_id: rule.to_string(),
                title: format!("Title of {rule}"),
                known: true,
                citation: String::new(),
                severity: severity.to_string(),
                places: 1,
                only_at: Vec::new(),
                state: RuleState::Open,
                edited: false,
                waiting: String::new(),
            }],
            category: "Security".to_string(),
            severity: severity.to_string(),
            to_do: vec![site],
            ignored: 0,
            found_places: vec![at.clone()],
            to_do_places: vec![at],
            review_levels: BTreeMap::new(),
            escalated: 0,
            effort: "low".to_string(),
            fix: format!("The own instruction of {id}."),
            worked_example: String::new(),
            compared_with: Vec::new(),
            checks: Vec::new(),
            fix_raw: String::new(),
            worked_example_raw: String::new(),
            folders: Vec::new(),
            class: FixClass::Order(FixOrder::Later),
            is_dependency: false,
            urgency: Urgency::of_severity(severity),
            upgrade: None,
            decision: String::new(),
            shares: Vec::new(),
            repo: repo.to_string(),
            siblings: Vec::new(),
            covers: String::new(),
            covers_advisories: 0,
            found_by: vec![tool.to_string()],
        }
    }

    fn drawn(fixes: &[FixFacts]) -> Vec<TaskFacts> {
        let plan: Vec<&FixFacts> = fixes.iter().collect();
        let tasks = tasks_of(&plan);
        // Every Fix is in exactly one Task, whatever the rules drew.
        let mut seen: Vec<usize> = tasks.iter().flat_map(|t| t.fixes.clone()).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..fixes.len()).collect::<Vec<_>>());
        tasks
    }

    /// Both fixes change one line, and one of them a second: two places, not three.
    #[test]
    fn a_place_that_two_fixes_of_a_task_share_is_one_place_of_the_task() {
        let mut second = fix("bbb", "acme/web", "ACME-1", "", "Low");
        let own = crate::onboard::site_place("acme/web", "src/b.js", 4, "ACME-1", "");
        second.to_do_places.push(own.clone());
        let tasks = drawn(&[fix("aaa", "acme/web", "ACME-1", "", "Low"), second]);
        assert_eq!(tasks.len(), 1);
        let shared = crate::onboard::site_place("acme/web", "src/a.js", 3, "ACME-1", "");
        assert_eq!(tasks[0].places, [shared, own]);
    }

    #[test]
    fn the_same_rule_in_two_fixes_of_one_repo_is_one_task() {
        let tasks = drawn(&[
            fix("aaa", "acme/web", "SYN-A-1", "", "Medium"),
            fix("bbb", "acme/web", "SYN-A-1", "", "High"),
            fix("ccc", "acme/web", "SYN-Z-1", "", "Low"),
        ]);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].fixes, vec![0, 1]);
        assert_eq!(tasks[0].severity, "High", "counted at its highest");
        assert_eq!(tasks[0].repos, vec!["acme/web".to_string()]);
        assert!(matches!(tasks[1].kind, TaskKind::OneFix { .. }));
    }

    #[test]
    fn a_task_of_one_rule_never_speaks_with_one_fixs_instruction_and_names_every_repo() {
        let tasks = drawn(&[
            fix("aaa", "acme/web", "SYN-A-1", "", "Medium"),
            fix("bbb", "acme/api", "SYN-A-1", "", "Medium"),
            fix("ccc", "acme/worker", "SYN-A-1", "", "Medium"),
        ]);
        assert_eq!(
            tasks.len(),
            1,
            "no limit on how many Fixes one rule gathers"
        );
        let text = &tasks[0].what_to_do;
        assert!(!text.contains("The own instruction of"), "{text}");
        assert!(
            text.contains("Title of SYN-A-1"),
            "the rule's own wording: {text}"
        );
        assert!(text.contains("3 Fixes"), "{text}");
        for repo in ["acme/api", "acme/web", "acme/worker"] {
            assert!(text.contains(repo), "{repo}: {text}");
        }
        assert!(
            text.contains(v::FIX_PLAN),
            "it points to each Fix's own text"
        );
    }

    #[test]
    fn fixes_with_no_rule_id_are_never_gathered() {
        let tasks = drawn(&[
            fix("aaa", "acme/web", "", "", "Medium"),
            fix("bbb", "acme/web", "", "", "Medium"),
        ]);
        assert_eq!(tasks.len(), 2, "one Task for each Fix");
        for (task, id) in tasks.iter().zip(["aaa", "bbb"]) {
            assert_eq!(task.id, id);
            assert!(matches!(task.kind, TaskKind::OneFix { .. }));
        }
    }

    /// The owner's ruling of 2026-11-30: tool-fixable lint goes before the same rule, so a lint
    /// rule a tool fixes that is found in two repos is one Task for each repo, not one Task for
    /// the rule.
    #[test]
    fn a_tool_fixable_rule_in_two_repos_is_two_tasks_one_for_each_repo() {
        let tasks = drawn(&[
            fix("aaa", "acme/web", "semi", "eslint", "Low"),
            fix("bbb", "acme/api", "semi", "eslint", "Low"),
            fix("ccc", "acme/web", "quotes", "eslint", "Low"),
        ]);
        assert_eq!(tasks.len(), 2);
        assert_eq!(
            tasks[0].kind,
            TaskKind::Lint {
                repo: "acme/web".to_string(),
                tool: "eslint".to_string()
            }
        );
        assert_eq!(tasks[0].fixes, vec![0, 2]);
        assert_eq!(
            tasks[1].kind,
            TaskKind::Lint {
                repo: "acme/api".to_string(),
                tool: "eslint".to_string()
            }
        );
    }

    #[test]
    fn a_rule_shared_by_a_tool_fixable_fix_and_one_other_fix_gathers_nothing() {
        // `semi` in acme/web is tool-fixable. In acme/api a model flagged the place too, so that
        // Fix is not. One Fix is left for the rule: it is its own Task, never a Task of one rule
        // with a single Fix.
        let mut also_model = fix("bbb", "acme/api", "semi", "eslint", "Low");
        also_model.found_by = vec![String::new(), "eslint".to_string()];
        let tasks = drawn(&[fix("aaa", "acme/web", "semi", "eslint", "Low"), also_model]);
        assert_eq!(tasks.len(), 2);
        assert!(matches!(tasks[0].kind, TaskKind::Lint { .. }));
        assert!(matches!(tasks[1].kind, TaskKind::OneFix { .. }));
    }

    #[test]
    fn the_rules_are_tried_in_the_order_the_owner_ruled() {
        // Dependency upgrades, then tool-fixable lint, then the same rule.
        let mut upgrade = fix("ddd", "acme/web", "DEP", "", "High");
        upgrade.is_dependency = true;
        let plan_fixes = [upgrade, fix("aaa", "acme/web", "semi", "eslint", "Low")];
        let plan: Vec<&FixFacts> = plan_fixes.iter().collect();
        let facts = PlanFacts::of(&plan);
        assert!(matches!(
            RULES[0](plan[0], &facts),
            Some(TaskKind::Dependencies { .. })
        ));
        assert!(matches!(
            RULES[1](plan[1], &facts),
            Some(TaskKind::Lint { .. })
        ));
        assert!(RULES[2](plan[1], &facts).is_none());
    }

    /// #1024: a Task of one Fix has the title of its ticket, never the sub-group's label "All",
    /// which the stand-in group reviewer, and a live one, can write.
    #[test]
    fn a_task_of_one_fix_is_never_titled_by_an_empty_label() {
        let mut named_all = fix("zzz", "acme/api", "SYN-Z-1", "", "Medium");
        named_all.label = "All".to_string();
        named_all.cause = "one shared cause".to_string();
        let mut no_cause = fix("yyy", "acme/api", "SYN-Y-1", "", "Low");
        no_cause.label = "All".to_string();
        let tasks = drawn(&[named_all, no_cause]);
        assert!(tasks
            .iter()
            .all(|t| matches!(t.kind, TaskKind::OneFix { .. })));
        // No row has a headline: the rule, with the cause when there is one.
        assert_eq!(tasks[0].title, "Title of SYN-Z-1: one shared cause");
        assert_eq!(tasks[1].title, "Title of SYN-Y-1");
    }

    /// `f` with one place for each of `headlines`, each with its severity.
    fn with_headlines(mut f: FixFacts, headlines: &[(&str, &str)]) -> FixFacts {
        let site = f.to_do[0].clone();
        f.to_do = headlines
            .iter()
            .map(|(headline, severity)| SiteFact {
                headline: headline.to_string(),
                severity: severity.to_string(),
                ..site.clone()
            })
            .collect();
        f
    }

    #[test]
    fn a_task_is_titled_by_its_fault_and_never_by_the_rule() {
        let title = |f: FixFacts| drawn(&[f])[0].title.clone();
        let shared = [
            ("The `invoice` route checks no owner.", "low"),
            ("the invoice route checks no owner", "high"),
        ];
        let differ = [
            ("The export route checks no owner.", "low"),
            ("The invoice route checks no owner.", "high"),
            ("The refund route checks no owner.", "low"),
        ];
        let new = || fix("aaa", "acme/web", "SYN-A-1", "", "High");
        // One headline for all places: that headline, though the Fix has a label.
        let one = title(with_headlines(new(), &shared));
        assert!(
            one.eq_ignore_ascii_case("The invoice route checks no owner"),
            "{one}"
        );
        // Different ones: the name of the Fix, when it says something.
        assert_eq!(title(with_headlines(new(), &differ)), "Label of aaa");
        // The engine's own names say nothing about the fault.
        for label in [
            "No shared cause found",
            "All",
            "Same cause: the same captured object",
        ] {
            let mut unnamed = with_headlines(new(), &differ);
            unnamed.label = label.to_string();
            assert_eq!(
                title(unnamed),
                "The invoice route checks no owner, and 2 similar problems",
                "{label}"
            );
        }
    }

    #[test]
    fn a_task_of_one_rule_is_titled_by_its_faults_and_its_text_still_names_the_rule() {
        let one = [("The invoice route checks no owner.", "low")];
        let other = [("The refund route checks no owner.", "low")];
        let of = |id: &str, h: &[(&str, &str)]| {
            with_headlines(fix(id, "acme/web", "SYN-A-1", "", "Low"), h)
        };
        let alike = drawn(&[of("aaa", &one), of("bbb", &one)]);
        assert_eq!(alike[0].title, "The invoice route checks no owner");
        assert!(alike[0].what_to_do.contains("this rule: Title of SYN-A-1"));
        let differ = drawn(&[of("aaa", &one), of("bbb", &other)]);
        assert_eq!(
            differ[0].title,
            "The invoice route checks no owner, and 1 similar problem"
        );
    }

    /// A row that carries the tool's own word says whether the tool offered an automatic fix,
    /// in place of the fixed table: a fixable rule the table lacks is tool-fixable.
    #[test]
    fn a_row_that_says_the_tool_offered_a_fix_is_tool_fixable_though_the_table_lacks_the_rule() {
        let mut g = fix("aaa", "acme/web", "SYN-FIXABLE-1", "eslint", "Low");
        g.to_do[0].tool_fixable = Some(true);
        let tasks = drawn(&[g]);
        assert_eq!(
            tasks[0].kind,
            TaskKind::Lint {
                repo: "acme/web".to_string(),
                tool: "eslint".to_string()
            }
        );
    }

    /// A row that says the tool offered no automatic fix is not tool-fixable, even when the
    /// table lists the rule.
    #[test]
    fn a_row_that_says_the_tool_offered_no_fix_is_not_tool_fixable_though_the_table_lists_the_rule()
    {
        let mut g = fix("aaa", "acme/web", "semi", "eslint", "Low");
        g.to_do[0].tool_fixable = Some(false);
        let tasks = drawn(&[g]);
        assert!(matches!(tasks[0].kind, TaskKind::OneFix { .. }));
    }

    /// A rule folded into another row's `also_rules` has no row of its own to carry the tool's
    /// word. Once any place of the Fix carries a word, that rule is not tool-fixable, never
    /// judged by the table: a `semi` row saying the tool offered a fix cannot carry a folded
    /// `quotes` rule whose own message offered none.
    #[test]
    fn a_folded_rule_with_no_row_of_its_own_is_not_tool_fixable_once_a_row_carries_the_word() {
        let mut g = fix("aaa", "acme/web", "semi", "eslint", "Low");
        g.to_do[0].tool_fixable = Some(true);
        g.to_do[0].also_rules.push((
            "quotes".to_string(),
            "Title of quotes".to_string(),
            String::new(),
            true,
        ));
        let mut folded = g.rules[0].clone();
        folded.rule_id = "quotes".to_string();
        folded.title = "Title of quotes".to_string();
        g.rules.push(folded);
        let tasks = drawn(&[g]);
        assert!(
            matches!(tasks[0].kind, TaskKind::OneFix { .. }),
            "a folded rule is not tool-fixable: {:?}",
            tasks[0].kind
        );
    }

    /// A Fix saved before the scan recorded the tool's word has no word on any place, so a
    /// folded rule still keeps the table.
    #[test]
    fn an_old_folded_rule_keeps_the_table_when_no_place_carries_a_word() {
        let mut g = fix("aaa", "acme/web", "semi", "eslint", "Low");
        g.to_do[0].also_rules.push((
            "quotes".to_string(),
            "Title of quotes".to_string(),
            String::new(),
            true,
        ));
        let mut folded = g.rules[0].clone();
        folded.rule_id = "quotes".to_string();
        folded.title = "Title of quotes".to_string();
        g.rules.push(folded);
        let tasks = drawn(&[g]);
        assert_eq!(
            tasks[0].kind,
            TaskKind::Lint {
                repo: "acme/web".to_string(),
                tool: "eslint".to_string()
            }
        );
    }

    /// The owner's ruling of 2026-12-17: a linter's security check is never tool-fixable, even
    /// when the row says the tool offered a safe fix, for new rows and old rows alike.
    #[test]
    fn a_linters_security_check_is_never_tool_fixable() {
        let mut g = fix("aaa", "acme/api", "S608", "ruff", "Medium");
        g.to_do[0].tool_fixable = Some(true);
        let tasks = drawn(&[g]);
        assert!(
            matches!(tasks[0].kind, TaskKind::OneFix { .. }),
            "a security check is never tool-fixable: {:?}",
            tasks[0].kind
        );
    }

    /// A row saved before the scan recorded the tool's word keeps the fixed table.
    #[test]
    fn a_row_saved_before_the_tool_word_keeps_the_table() {
        let listed = fix("aaa", "acme/web", "semi", "eslint", "Low");
        let unlisted = fix("bbb", "acme/web", "no-eval", "eslint", "Low");
        let tasks = drawn(&[listed, unlisted]);
        assert_eq!(
            tasks[0].kind,
            TaskKind::Lint {
                repo: "acme/web".to_string(),
                tool: "eslint".to_string()
            }
        );
        assert!(matches!(tasks[1].kind, TaskKind::OneFix { .. }));
    }

    /// Every place still to fix must say the tool offered a fix; one that says it did not
    /// keeps the Fix out of the tool-fixable Task.
    #[test]
    fn every_place_of_a_fix_must_say_the_tool_offered_a_fix() {
        let mut g = fix("aaa", "acme/web", "semi", "eslint", "Low");
        g.to_do[0].tool_fixable = Some(true);
        let mut other = g.to_do[0].clone();
        other.site_id = "site-aaa-2".to_string();
        other.path = "src/b.js".to_string();
        other.line = 4;
        other.tool_fixable = Some(false);
        g.to_do.push(other);
        let at = crate::onboard::site_place("acme/web", "src/b.js", 4, "semi", "");
        g.to_do_places.push(at);
        let tasks = drawn(&[g]);
        assert!(matches!(tasks[0].kind, TaskKind::OneFix { .. }));
    }

    #[test]
    fn a_tool_with_no_automatic_fix_has_no_list() {
        assert!(!LINTERS.iter().any(|l| l.tool == "semgrep"));
        let eslint = LINTERS.iter().find(|l| l.tool == "eslint").unwrap();
        assert!(eslint.rules.contains(&"semi"));
        assert!(!eslint.rules.contains(&"no-eval"));
    }
}

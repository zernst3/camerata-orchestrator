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
//! 2. **The same rule in several Fixes: one Task.** Two or more Fixes whose main rule is the same
//!    rule are one Task named for the rule, whether they are in one repository or in several. Each
//!    repository's Fix is beneath it.
//! 3. **Tool-fixable lint: one Task for each repository and tool**, "Apply the eslint
//!    configuration with auto-fix in <repo>". A Fix is tool-fixable when every place of it still
//!    to fix was found by one linter (eslint, ruff or clippy) and by nothing else, and every rule
//!    it breaks is on the list of rules that linter's own automatic fix rewrites
//!    (the `LINTERS` table below). The list is a fixed table in this file, because the stored rows do
//!    not say whether the tool offered a fix for them. A security check of a linter is on no
//!    list.
//! 4. **Anything else: one Task for each Fix.**
//!
//! The name of the unit is written once, in [`super::vocabulary`] (`task_word`).

use std::collections::BTreeMap;

use super::subgroups::FixFacts;
use super::vocabulary as v;
use crate::review_tree::FixClass;

/// A linter whose own automatic fix is one command.
struct Linter {
    /// The tool's name as a row carries it.
    tool: &'static str,
    /// The command that applies the automatic fix.
    command: &'static str,
    /// The rules the command rewrites by itself, as the tool names them.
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
    /// Rule 2: the Fixes whose main rule is this rule.
    SameRule { rule_id: String },
    /// Rule 3: the tool-fixable lint of one repository and one tool.
    Lint { repo: String, tool: String },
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
    /// The earliest Fix order among its Fixes.
    pub class: FixClass,
    /// The places still to fix, over all its Fixes.
    pub places: usize,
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

/// The repository a Fix is in (a Fix is in one repository, #612).
pub(crate) fn repo_of(g: &FixFacts) -> String {
    g.open
        .first()
        .map(|s| s.repo.clone())
        .unwrap_or_else(|| g.repo.clone())
}

/// The linter whose own automatic fix makes the change of `g`, when `g` is tool-fixable (rule 3
/// of the module doc).
fn tool_fixable(g: &FixFacts) -> Option<&'static Linter> {
    if g.is_dependency || g.open.is_empty() {
        return None;
    }
    // Every row still to fix was found by one tool, and by nothing else.
    let [tool] = g.found_by.as_slice() else {
        return None;
    };
    let linter = LINTERS.iter().find(|l| l.tool.eq_ignore_ascii_case(tool))?;
    // Every rule the Fix breaks is one the linter rewrites by itself.
    let all_listed = !g.rules.is_empty()
        && g.rules
            .iter()
            .all(|r| linter.rules.contains(&r.rule_id.as_str()));
    all_listed.then_some(linter)
}

fn severity_rank(severity: &str) -> u8 {
    super::severity_rank(&severity.to_ascii_lowercase())
}

/// The Tasks of `plan` (the Fixes of the plan, in plan order), in the order of the first Fix of
/// each. Every Fix of `plan` is in exactly one Task.
pub(crate) fn tasks_of(plan: &[&FixFacts]) -> Vec<TaskFacts> {
    // Rule 2 needs to know which rules several Fixes share.
    let mut fixes_of_rule: BTreeMap<&str, usize> = BTreeMap::new();
    for g in plan.iter().filter(|g| !g.is_dependency) {
        *fixes_of_rule.entry(g.rule_id.as_str()).or_default() += 1;
    }
    // The rules, in order: the first that applies draws the Task.
    let kind_of = |g: &FixFacts| -> (TaskKind, Option<&'static Linter>) {
        if g.is_dependency {
            return (TaskKind::Dependencies { repo: repo_of(g) }, None);
        }
        if fixes_of_rule.get(g.rule_id.as_str()).copied().unwrap_or(0) > 1 {
            return (
                TaskKind::SameRule {
                    rule_id: g.rule_id.clone(),
                },
                None,
            );
        }
        if let Some(linter) = tool_fixable(g) {
            return (
                TaskKind::Lint {
                    repo: repo_of(g),
                    tool: linter.tool.to_string(),
                },
                Some(linter),
            );
        }
        (
            TaskKind::OneFix {
                fix_id: g.id.clone(),
            },
            None,
        )
    };
    let mut out: Vec<TaskFacts> = Vec::new();
    let mut made: BTreeMap<TaskKind, usize> = BTreeMap::new();
    for (i, g) in plan.iter().enumerate() {
        let (kind, linter) = kind_of(g);
        let repo = repo_of(g);
        if let Some(at) = made.get(&kind) {
            let task = &mut out[*at];
            task.fixes.push(i);
            if severity_rank(&g.severity) < severity_rank(&task.severity) {
                task.severity = g.severity.clone();
            }
            task.class = task.class.min(g.class);
            task.places += g.open_site_total;
            if !task.repos.contains(&repo) {
                task.repos.push(repo);
                task.repos.sort();
            }
            continue;
        }
        let name = if g.label.is_empty() {
            g.rule_title.clone()
        } else {
            g.label.clone()
        };
        let (title, what_to_do) = match &kind {
            TaskKind::Dependencies { repo } => (
                v::dependency_task_title(repo),
                v::DEPENDENCY_TASK_WHAT_TO_DO.to_string(),
            ),
            TaskKind::SameRule { .. } => (
                if g.rule_title.is_empty() {
                    name
                } else {
                    g.rule_title.clone()
                },
                g.fix.clone(),
            ),
            TaskKind::Lint { repo, tool } => (
                v::lint_task_title(tool, repo),
                v::lint_task_what_to_do(tool, linter.map_or("", |l| l.command)),
            ),
            TaskKind::OneFix { .. } => (name, g.fix.clone()),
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
            places: g.open_site_total,
            repos: vec![repo],
            area: g
                .category
                .split(", ")
                .next()
                .unwrap_or_default()
                .to_string(),
        });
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
            places: t.places,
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

    #[test]
    fn a_tool_with_no_automatic_fix_has_no_list() {
        assert!(!LINTERS.iter().any(|l| l.tool == "semgrep"));
        let eslint = LINTERS.iter().find(|l| l.tool == "eslint").unwrap();
        assert!(eslint.rules.contains(&"semi"));
        assert!(!eslint.rules.contains(&"no-eval"));
    }
}

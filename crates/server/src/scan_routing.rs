//! Rule-routing: send each rule only the files it could possibly apply to.
//!
//! The AI audit's dominant cost is re-sending the codebase once per rule-batch (see
//! `estimate_audit_cost`). Many rules are **language-specific** — a `RUST-*` convention can't be
//! violated by a `.ts` file, a `REACT-*` rule can't fire on a `.rs` file — so auditing those rules
//! against the whole tree pays to read code the rule provably cannot match. Routing each
//! language-scoped rule to only its language's files collapses that waste, which is the big lever
//! on a **polyglot** repo (e.g. a Rust backend + a TypeScript frontend).
//!
//! ## Two sources of scope
//!
//! 1. **The rule id's language prefix** (`RUST-`, `PY-`, `REACT-`, …): always on, unchanged.
//! 2. **The rule's declared `applies_to`** (token-efficiency rank 7): file globs and languages
//!    the rule's author wrote in the rule TOML (`camerata_rules::AppliesTo`). Only honoured when
//!    the `applies_to_routing` efficiency switch is on; off, the field is ignored entirely and
//!    routing is exactly what it was before the field existed.
//!
//! A rule with both is routed by BOTH (the language prefix AND the declared scope).
//!
//! ## Safety first: routing must never cause a MISSED finding
//!
//! Excluding a file from a rule is only sound when the rule provably cannot apply to it. This
//! module is therefore **conservative**:
//!
//! * a rule with no recognized language prefix and no declared `applies_to` gets [`Scope::All`]
//!   and audits every file (architectural `ARCH-`, security `SEC-`, SQL/DB, API/process rules can
//!   live in any language's files). When in doubt, a rule audits everything;
//! * a declared `applies_to` is a UNION (any listed glob OR any listed language), and a file
//!   whose language cannot be determined is treated as a match for the language part: an unknown
//!   or ambiguous attribute SENDS the rule (false-negative bias). The loader already refuses a
//!   scope it cannot honour, so a declared scope never silently matches nothing;
//! * a rule that ends up with zero files is not dropped quietly: the caller records it as
//!   `not_assessed` (see `run_routed_passes`'s `skipped_rules`).
//!
//! ## The unit that is routed
//!
//! Routing is decided per FILE, before chunking: a group's files are re-chunked on their own, so
//! a chunk only contains files its rules can apply to. The (chunk, rule) pairs the model sees are
//! therefore exactly "this chunk's files all matched this rule's scope".
//!
//! This module is the PURE core (classification + grouping + a savings estimate). The advisory
//! "flag novel issues" pass is gated to one pass per file chunk, which `run_routed_passes` keeps
//! intact — see `docs/decisions/2026-06-19_rule_routing.md`.

use std::collections::BTreeMap;

use camerata_rules::{AppliesTo, Candidates};

use crate::onboard::files::{text_kind, TextKind};

/// One rule as the audit passes and the router see it: the id and chosen directive the prompt is
/// built from, plus the routing metadata the corpus declares for it. Passed through `audit_repo`,
/// `plan_routes` and `run_routed_passes` whole (not as `(id, directive)` pairs) so a new piece of
/// per-rule routing metadata is one more field here, not a signature change down the chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRule {
    /// The rule id (`ARCH-STRICT-LAYERING-1`).
    pub id: String,
    /// The directive text the audit prompt carries for this rule.
    pub directive: String,
    /// The rule's declared scope (`applies_to` in its TOML). `None` = every file.
    pub applies_to: Option<AppliesTo>,
    /// The rule's declared candidate locator (`candidates` in its TOML, token-efficiency rank 8).
    /// `None` = the rule is sent whole files. Read by the audit's candidate prefilter, not by the
    /// router: it changes what a chunk's prompt shows the rule, never which files it is routed.
    pub candidates: Option<Candidates>,
    /// The ways the rule accepts, for a rule that describes a choice. `None` = the prompt carries
    /// `directive` as it is.
    pub choice: Option<crate::choice_rules::Choice>,
}

impl AuditRule {
    /// A rule with no declared scope (every file): what every pre-rank-7 caller passed.
    pub fn new(id: impl Into<String>, directive: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            directive: directive.into(),
            applies_to: None,
            candidates: None,
            choice: None,
        }
    }

    /// The same rule carrying `applies_to`.
    #[must_use]
    pub fn with_applies_to(mut self, applies_to: Option<AppliesTo>) -> Self {
        self.applies_to = applies_to;
        self
    }

    /// The same rule carrying `candidates`.
    #[must_use]
    pub fn with_candidates(mut self, candidates: Option<Candidates>) -> Self {
        self.candidates = candidates;
        self
    }

    /// The same rule carrying the ways it accepts.
    #[must_use]
    pub fn with_choice(mut self, choice: Option<crate::choice_rules::Choice>) -> Self {
        self.choice = choice;
        self
    }

    /// The rule's text for a model: its directive, or every accepted way of a rule that
    /// describes a choice.
    pub fn text_for_model(&self) -> String {
        self.choice
            .as_ref()
            .map_or_else(|| self.directive.clone(), |c| c.text(&self.directive))
    }

    /// The `(id, text)` pair the prompt builders take.
    pub fn pair(&self) -> (String, String) {
        (self.id.clone(), self.text_for_model())
    }
}

impl From<(String, String)> for AuditRule {
    fn from((id, directive): (String, String)) -> Self {
        Self::new(id, directive)
    }
}

/// Rules with no declared scope from `(id, directive)` pairs: for a caller (or test) that has
/// only the pairs.
pub fn rules_from_pairs(pairs: &[(String, String)]) -> Vec<AuditRule> {
    pairs.iter().cloned().map(AuditRule::from).collect()
}

/// Rules from `(id, directive)` pairs, each carrying the `applies_to` and `candidates` the loaded
/// `corpus` declares for it. A rule the corpus does not know (or no corpus at all) gets neither,
/// i.e. every file, whole: the safe fallback.
pub fn audit_rules(
    pairs: &[(String, String)],
    corpus: Option<&camerata_rules::RuleSet>,
) -> Vec<AuditRule> {
    pairs
        .iter()
        .map(|(id, directive)| {
            let rule = corpus.and_then(|c| {
                c.get_by_id(id)
                    .or_else(|| c.get_by_id(&id.to_ascii_uppercase()))
            });
            AuditRule::new(id.clone(), directive.clone())
                .with_applies_to(rule.and_then(|r| r.applies_to.clone()))
                .with_candidates(rule.and_then(|r| r.candidates))
                .with_choice(rule.and_then(crate::choice_rules::Choice::of))
        })
        .collect()
}

/// `(id, text for a model)` pairs of `rules`, in order.
pub fn rule_pairs(rules: &[AuditRule]) -> Vec<(String, String)> {
    rules.iter().map(AuditRule::pair).collect()
}

/// Which files a rule should be audited against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// A recognized single programming language — audit only that language's files.
    Language(&'static str),
    /// A rule whose id names one language and that the library offers further than that
    /// ([`LANGUAGE_ROUTES`]): audit the files of each of these languages and the admitted text of
    /// `kinds`.
    Languages {
        /// The languages, the one the id names first.
        languages: &'static [&'static str],
        /// The admitted text kinds the rule is judged against as well.
        kinds: TextKinds,
    },
    /// The rule declares `applies_to`: audit the files that scope matches. `language` is the
    /// id-prefix language when the rule also has one (both must hold).
    Declared {
        /// The id-prefix language, when the rule has one.
        language: Option<&'static str>,
        /// The rule's declared scope.
        applies: AppliesTo,
        /// The admitted text kinds the routing table sends the rule to.
        kinds: TextKinds,
    },
    /// Cross-cutting / unknown — audit every code and config file (the safe default; never
    /// causes a miss). Not the admitted documents, templates, stylesheets and build runners
    /// ([`TextKind`]): those go only to the rules [`text_kinds_for`] names.
    All,
    /// Like [`Scope::All`], and also the admitted text of the named kinds: the rule is one the
    /// routing table sends to templates, build runners, documents or stylesheets.
    AllWith(TextKinds),
}

/// A set of [`TextKind`]s: which kinds of admitted text (V1 item 32) a rule is judged against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TextKinds(u8);

impl TextKinds {
    /// No kind: the rule is judged against code and config only.
    pub const NONE: TextKinds = TextKinds(0);
    const MARKUP: TextKinds = TextKinds(1);
    const BUILD: TextKinds = TextKinds(2);
    const DOCS: TextKinds = TextKinds(4);
    const STYLES: TextKinds = TextKinds(8);
    const MARKUP_AND_DOCS: TextKinds = TextKinds(1 | 4);
    const BUILD_AND_DOCS: TextKinds = TextKinds(2 | 4);
    const EVERY: TextKinds = TextKinds(15);

    /// Whether `kind` is in the set.
    pub fn contains(self, kind: TextKind) -> bool {
        let bit = match kind {
            TextKind::Markup => Self::MARKUP,
            TextKind::Build => Self::BUILD,
            TextKind::Docs => Self::DOCS,
            TextKind::Styles => Self::STYLES,
        };
        self.0 & bit.0 != 0
    }
}

/// THE routing table for the admitted text kinds (one table, no second mechanism): the rules each
/// kind is judged against. A rule that is not listed is judged against code and config only, so a
/// README, a stylesheet, a template or a Makefile is never judged against a code rule.
///
/// * Secrets rules reach every kind: a key is as real in a README or a stylesheet as in code.
/// * Templates and HTML: the web and injection rules (the raw-output sink, CSRF on forms, open
///   redirects, a token kept in browser storage by an inline script).
/// * The Makefile family: the shell, secrets and CI rules (command injection, disabled TLS, and
///   every CI/CD rule).
/// * Markdown: the instruction-to-an-AI-reviewer rule as well, since a README is where one is
///   planted. CSS: secrets only.
/// * Rules that judge what a document, a template or a build runner itself says: the examples in a
///   README, a privacy notice, a pull request template, a page written as HTML, the test and deploy
///   commands of a Makefile. Such a rule compares that text with the code, or the text is the thing
///   it judges.
const TEXT_ROUTES: &[(&str, TextKinds)] = &[
    ("SEC-NO-HARDCODED-SECRETS-1", TextKinds::EVERY),
    ("SEC-NO-PRIVATE-KEY-1", TextKinds::EVERY),
    ("SEC-NO-VENDOR-TOKEN-1", TextKinds::EVERY),
    ("SEC-NO-SECRET-FILE-1", TextKinds::EVERY),
    ("ARCH-NO-SECRETS-IN-URL-1", TextKinds::EVERY),
    ("SEC-NO-AI-REVIEWER-INSTRUCTIONS-1", TextKinds::DOCS),
    ("SEC-NO-UNSAFE-HTML-SINK-1", TextKinds::MARKUP),
    ("SEC-CSRF-SERVER-RENDERED-FORMS-1", TextKinds::MARKUP),
    ("SEC-NO-OPEN-REDIRECT-1", TextKinds::MARKUP),
    ("UI-AUTH-TOKEN-STORAGE-1", TextKinds::MARKUP),
    ("SEC-NO-COMMAND-INJECTION-1", TextKinds::BUILD),
    ("SEC-NO-DISABLED-TLS-1", TextKinds::BUILD),
    ("CICD-BUILD-PROVENANCE-1", TextKinds::BUILD),
    ("CICD-CODEQL-SECURITY-SCAN-1", TextKinds::BUILD),
    ("CICD-DEPENDENCY-AUDIT-1", TextKinds::BUILD),
    ("CICD-LEAST-PRIVILEGE-TOKEN-1", TextKinds::BUILD),
    ("CICD-NO-SECRET-LOGGING-1", TextKinds::BUILD),
    ("CICD-NO-SECRETS-ON-FORK-PR-1", TextKinds::BUILD),
    ("CICD-PIN-THIRD-PARTY-ACTIONS-1", TextKinds::BUILD),
    ("CICD-PRIVILEGED-DEPLOY-GATE-1", TextKinds::BUILD),
    ("CICD-SECRETS-VIA-SECRETS-STORE-1", TextKinds::BUILD),
    ("CICD-SEMGREP-SECURITY-SCAN-1", TextKinds::BUILD),
    // Its text names scripts and documents that send people to the console.
    ("ARCH-IAC-1", TextKinds::BUILD_AND_DOCS),
    ("ARCH-TRIGGER-ENV-1", TextKinds::BUILD),
    ("ARCH-TRUNK-SYNC-1", TextKinds::BUILD_AND_DOCS),
    ("AI-APP-NO-DANGEROUS-SETTINGS-1", TextKinds::BUILD),
    ("TESTING-FILES-FOUND-1", TextKinds::BUILD),
    ("TESTING-DOC-EXAMPLES-RUN-1", TextKinds::DOCS),
    ("PROC-PR-CONCURRENCY-1", TextKinds::DOCS),
    // The written import rule of a repository often stands in a document.
    ("ARCH-NO-CROSS-BOUNDARY-IMPORTS-1", TextKinds::DOCS),
    (
        "AI-APP-PRIVACY-NOTICE-NAMES-AI-1",
        TextKinds::MARKUP_AND_DOCS,
    ),
    // Also its privacy page, which shows whether visitors under an opt-in law come.
    ("UI-CONSENT-GATED-1", TextKinds::MARKUP_AND_DOCS),
    ("UI-DOWNLOAD-NEEDED-CODE-1", TextKinds::MARKUP),
    ("UI-PUBLIC-PAGES-IN-HTML-1", TextKinds::MARKUP),
    // Angular writes its lists in `.html` templates.
    ("UI-STABLE-LIST-KEYS-1", TextKinds::MARKUP),
];

/// The rules whose id names one language and that have to be judged against more than its source
/// files, with the languages and the text kinds. `extra_domains` offers a rule to an app of another
/// language; without a line here none of that app's files would be sent to it.
const LANGUAGE_ROUTES: &[(&str, &[&str], TextKinds)] = &[
    (
        "JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1",
        &["web", "python"],
        TextKinds::NONE,
    ),
    (
        "JAVASCRIPT-TESTING-NO-DISABLED-TESTS-1",
        &["web", "python"],
        TextKinds::NONE,
    ),
    // An Angular template in a file of its own is HTML.
    (
        "JAVASCRIPT-ANGULAR-AVOID-LOGIC-IN-TEMPLATES-1",
        &["web"],
        TextKinds::MARKUP,
    ),
];

/// The kinds of admitted text `rule_id` is judged against, from [`TEXT_ROUTES`].
pub fn text_kinds_for(rule_id: &str) -> TextKinds {
    TEXT_ROUTES
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(rule_id))
        .map_or(TextKinds::NONE, |(_, kinds)| *kinds)
}

/// Map a file extension (lowercase, no dot) to its canonical language key, if known. The one
/// resolver lives in `camerata-rules` so the `applies_to.languages` vocabulary and this cannot
/// drift.
pub fn lang_for_extension(ext: &str) -> Option<&'static str> {
    camerata_rules::applies_to::lang_for_extension(ext)
}

/// The scope key for rules that apply to every JVM language (Java and Kotlin).
const JVM_SCOPE: &str = camerata_rules::rule_names::JVM;

/// Whether a scope's language key covers a file whose own language is `file_lang`: the same
/// language, or the JVM scope over a Java or Kotlin file.
fn language_covers(scope_lang: &str, file_lang: &str) -> bool {
    scope_lang == file_lang || (scope_lang == JVM_SCOPE && matches!(file_lang, "java" | "kotlin"))
}

/// The canonical language a file belongs to, from its path's extension.
fn file_language(path: &str) -> Option<&'static str> {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    lang_for_extension(&ext)
}

/// Classify a rule's scope from its id. Returns [`Scope::Language`] only when the id's leading
/// segment is a recognized single-language token; everything else (architectural, security, SQL,
/// process, or unknown) is [`Scope::All`] so it audits every file. Ignores `applies_to`; see
/// [`scope_of`] for the full classification.
pub fn rule_scope(rule_id: &str) -> Scope {
    if let Some((_, languages, kinds)) = LANGUAGE_ROUTES
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(rule_id))
    {
        return Scope::Languages {
            languages,
            kinds: *kinds,
        };
    }
    if let Some(language) = camerata_rules::rule_names::language_of(rule_id) {
        return Scope::Language(language);
    }
    match text_kinds_for(rule_id) {
        TextKinds::NONE => Scope::All,
        kinds => Scope::AllWith(kinds),
    }
}

/// The full scope of `rule`: its id-prefix language, narrowed by its declared `applies_to` when
/// `applies_to_routing` is on. With the switch off the declared scope is not even read, so the
/// result is exactly [`rule_scope`] of the id (the pre-rank-7 behavior).
pub fn scope_of(rule: &AuditRule, applies_to_routing: bool) -> Scope {
    let by_id = rule_scope(&rule.id);
    match (&rule.applies_to, applies_to_routing) {
        (Some(applies), true) => Scope::Declared {
            language: match by_id {
                Scope::Language(l) => Some(l),
                _ => None,
            },
            applies: applies.clone(),
            kinds: text_kinds_for(&rule.id),
        },
        _ => by_id,
    }
}

/// Whether a file is in a declared scope: its path matches a declared glob, or its text contains
/// a declared marker, or it is in a declared language. A file whose language cannot be
/// determined counts as in scope for the language part (an unknown attribute SENDS the rule); a
/// scope that declares no `languages` has no language part, so an unmatched file is out.
///
/// The text check reads the file content the scan already holds; it is the last test tried, so a
/// file the paths already admit is never lower-cased.
fn declared_scope_matches(path: &str, content: &str, applies: &AppliesTo) -> bool {
    let lower = path.to_ascii_lowercase();
    if applies
        .paths
        .iter()
        .any(|g| camerata_checks::arch_checker::glob_match(&g.to_ascii_lowercase(), &lower))
    {
        return true;
    }
    if !applies.languages.is_empty() {
        match file_language(path) {
            Some(lang) if applies.languages.iter().any(|l| l == lang) => return true,
            None => return true,
            Some(_) => {}
        }
    }
    if applies.contains_any.is_empty() {
        return false;
    }
    let text = content.to_lowercase();
    applies
        .contains_any
        .iter()
        .any(|m| text.contains(m.as_str()))
}

/// Whether a file is in a rule's scope. [`Scope::All`] matches everything; a language scope
/// matches only files of that language. Files of an UNKNOWN language (config/data — toml, json,
/// sql, sh) are matched by [`Scope::All`] but NOT by any id-prefix language scope (a `RUST-` rule
/// has no business in a `.sql` file). A declared scope follows [`declared_scope_matches`].
pub fn file_in_scope(path: &str, content: &str, scope: &Scope) -> bool {
    // An admitted template, document, stylesheet or build runner is in a scope only when the
    // routing table sends the rule to its kind; every other scope is about code and config.
    let kind = text_kind(path);
    match scope {
        Scope::All => kind.is_none(),
        Scope::AllWith(kinds) => kind.is_none_or(|k| kinds.contains(k)),
        Scope::Language(lang) => file_language(path).is_some_and(|f| language_covers(lang, f)),
        Scope::Languages { languages, kinds } => {
            kind.is_some_and(|k| kinds.contains(k))
                || file_language(path)
                    .is_some_and(|f| languages.iter().any(|lang| language_covers(lang, f)))
        }
        Scope::Declared {
            language,
            applies,
            kinds,
        } => {
            kind.is_none_or(|k| kinds.contains(k))
                && language
                    .is_none_or(|l| file_language(path).is_some_and(|f| language_covers(l, f)))
                && declared_scope_matches(path, content, applies)
        }
    }
}

/// The language a build or configuration file belongs to, by file name at any depth: the
/// dependency manifest names the framework and versions (`Cargo.toml`, `package.json`) and the
/// application config holds the settings Spring and Django rules judge (`application.yml`). They
/// have no routed language of their own, so an id-prefix language scope used to skip them. The
/// JVM files carry the `jvm` scope key, which the Java, Kotlin and Spring scopes all take.
fn manifest_language(path: &str) -> Option<&'static str> {
    let basename = path.rsplit('/').next().unwrap_or(path);
    Some(match basename {
        "Cargo.toml" => "rust",
        "package.json" => "web",
        "pom.xml"
        | "build.gradle"
        | "build.gradle.kts"
        | "settings.gradle"
        | "settings.gradle.kts" => JVM_SCOPE,
        "pyproject.toml" | "requirements.txt" | "setup.py" | "settings.py" => "python",
        "go.mod" => "go",
        "Gemfile" => "ruby",
        "composer.json" => "php",
        "Package.swift" => "swift",
        _ if (basename.starts_with("application.") || basename.starts_with("application-"))
            && [".yml", ".yaml", ".properties"]
                .iter()
                .any(|ext| basename.ends_with(ext)) =>
        {
            JVM_SCOPE
        }
        _ if basename.starts_with("requirements") && basename.ends_with(".txt") => "python",
        _ if basename.ends_with(".csproj") => "csharp",
        _ => return None,
    })
}

/// Whether a scope's language key takes a manifest of `manifest_lang`: the same language, or a
/// JVM manifest for the Java, Kotlin and JVM scopes.
fn scope_takes_manifest(scope_lang: &str, manifest_lang: &str) -> bool {
    scope_lang == manifest_lang
        || (manifest_lang == JVM_SCOPE && matches!(scope_lang, "java" | "kotlin"))
}

/// Whether `scope` goes by language, so that it also takes the manifests of its languages.
fn takes_manifests(scope: &Scope) -> bool {
    matches!(scope, Scope::Language(_) | Scope::Languages { .. })
}

/// Whether `path` is a manifest the language scope `scope` takes.
fn is_scope_manifest(path: &str, scope: &Scope) -> bool {
    match (scope, manifest_language(path)) {
        (Scope::Language(lang), Some(manifest)) => scope_takes_manifest(lang, manifest),
        (Scope::Languages { languages, .. }, Some(manifest)) => languages
            .iter()
            .any(|lang| scope_takes_manifest(lang, manifest)),
        _ => false,
    }
}

/// The files of `files` a scope covers, owned (what a group's passes are chunked from).
///
/// H10: a language scope that matched at least one source file also receives the repo's manifest
/// and application config files of that language ([`manifest_language`]). With no source file of
/// its language the group stays empty, so it is still reported as not assessed rather than "ran,
/// found nothing" on a lone `package.json`.
pub fn files_in_scope(files: &[(String, String)], scope: &Scope) -> Vec<(String, String)> {
    let covered: Vec<(String, String)> = files
        .iter()
        .filter(|(p, c)| file_in_scope(p, c, scope))
        .cloned()
        .collect();
    if takes_manifests(scope) && !covered.is_empty() {
        return files
            .iter()
            .filter(|(p, c)| file_in_scope(p, c, scope) || is_scope_manifest(p, scope))
            .cloned()
            .collect();
    }
    covered
}

/// The files a single rule should be audited against (a view into `files`).
pub fn files_for_rule<'a>(
    rule: &AuditRule,
    applies_to_routing: bool,
    files: &'a [(String, String)],
) -> Vec<&'a (String, String)> {
    let scope = scope_of(rule, applies_to_routing);
    let language_hit = files.iter().any(|(p, c)| file_in_scope(p, c, &scope));
    let with_manifests = takes_manifests(&scope) && language_hit;
    files
        .iter()
        .filter(|(p, c)| {
            file_in_scope(p, c, &scope) || (with_manifests && is_scope_manifest(p, &scope))
        })
        .collect()
}

/// A group of rules that share one scope (so they share one file subset), ready to feed the audit
/// engine as a unit.
#[derive(Debug, Clone)]
pub struct RouteGroup {
    pub scope: Scope,
    /// The rules in this group.
    pub rules: Vec<AuditRule>,
}

impl RouteGroup {
    /// The group's `(id, directive)` pairs, in order (what the prompt builders take).
    pub fn rule_pairs(&self) -> Vec<(String, String)> {
        rule_pairs(&self.rules)
    }
}

/// The full routing plan for a scan: rules grouped by scope, plus a chars-audited estimate that
/// quantifies the saving vs. the naive "every rule sees every file".
#[derive(Debug, Clone)]
pub struct RoutePlan {
    pub groups: Vec<RouteGroup>,
    /// Sum over rules of (chars of the files THAT rule will audit) — the routed input volume.
    pub routed_chars: u64,
    /// Sum over rules of (chars of ALL files) — the un-routed input volume (every rule × every file).
    pub full_chars: u64,
}

impl RoutePlan {
    /// Fraction of per-rule input bytes routing avoids (0.0 = no saving, 1.0 = everything skipped).
    pub fn saved_fraction(&self) -> f64 {
        if self.full_chars == 0 {
            return 0.0;
        }
        1.0 - (self.routed_chars as f64 / self.full_chars as f64)
    }
}

/// Build the routing plan for `selected` rules over `files`. Groups rules by scope (deterministic
/// order: id-prefix languages alphabetically, then declared scopes by their canonical key, then
/// `All` last) and computes the chars-audited estimate. `applies_to_routing` is the efficiency
/// switch: off, every rule's declared `applies_to` is ignored.
pub fn plan_routes(
    selected: &[AuditRule],
    files: &[(String, String)],
    applies_to_routing: bool,
) -> RoutePlan {
    let total_chars: u64 = files.iter().map(|(_, c)| c.len() as u64).sum();
    let mut by_scope: BTreeMap<String, RouteGroup> = BTreeMap::new();
    let full_chars = total_chars.saturating_mul(selected.len() as u64);

    for rule in selected {
        let scope = scope_of(rule, applies_to_routing);
        // Group key: "0:<lang>" for id-prefix languages (sort first, alphabetically), "1:..."
        // for declared scopes, "2" for All (last).
        let key = match &scope {
            Scope::Language(l) => format!("0:{l}"),
            Scope::Languages { languages, kinds } => {
                format!("0:{}:{}", languages.join("+"), kinds.0)
            }
            Scope::Declared {
                language,
                applies,
                kinds,
            } => {
                format!(
                    "1:{}:{}:{}",
                    language.unwrap_or("-"),
                    applies.canonical_key(),
                    kinds.0
                )
            }
            Scope::AllWith(kinds) => format!("2:{}", kinds.0),
            Scope::All => "3".to_string(),
        };
        by_scope
            .entry(key)
            .or_insert_with(|| RouteGroup {
                scope: scope.clone(),
                rules: Vec::new(),
            })
            .rules
            .push(rule.clone());
    }

    // Rules in a group share one file subset, so the routed volume is per group.
    let routed_chars = by_scope
        .values()
        .map(|g| {
            let group_chars: u64 = files_in_scope(files, &g.scope)
                .iter()
                .map(|(_, c)| c.len() as u64)
                .sum();
            group_chars.saturating_mul(g.rules.len() as u64)
        })
        .sum();

    RoutePlan {
        groups: by_scope.into_values().collect(),
        routed_chars,
        full_chars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str, n: usize) -> (String, String) {
        (path.to_string(), "x".repeat(n))
    }

    fn r(id: &str) -> AuditRule {
        AuditRule::new(id, "d")
    }

    #[test]
    fn language_prefixed_rules_get_a_language_scope() {
        assert_eq!(rule_scope("RUST-DIOXUS-2"), Scope::Language("rust"));
        assert_eq!(rule_scope("DIOXUS-NO-CLONE-1"), Scope::Language("rust"));
        assert_eq!(
            rule_scope("PY-NO-MUTABLE-DEFAULT-1"),
            Scope::Language("python")
        );
        assert_eq!(rule_scope("REACT-HOOKS-1"), Scope::Language("web"));
        assert_eq!(rule_scope("TS-STRICT-1"), Scope::Language("web"));
        assert_eq!(rule_scope("GO-ERRCHECK-1"), Scope::Language("go"));
    }

    #[test]
    fn cross_cutting_rules_audit_every_file() {
        // The families that can live in ANY language must never be routed away from a file.
        for id in [
            "ARCH-STRICT-LAYERING-1",
            "SEC-NO-RAW-SQL-CONCAT-1",
            "SQL-DB-INDEX-2",
            "API-IDEMPOTENT-1",
            "PROC-CITE-CONVENTION-1",
            "WHATEVER-NEW-1",
        ] {
            assert_eq!(rule_scope(id), Scope::All, "{id} must audit all files");
        }
    }

    #[test]
    fn file_in_scope_respects_language_and_all() {
        assert!(file_in_scope("src/main.rs", "", &Scope::Language("rust")));
        assert!(!file_in_scope("src/app.tsx", "", &Scope::Language("rust")));
        assert!(!file_in_scope("schema.sql", "", &Scope::Language("rust")));
        // All matches everything, including config/data files a language scope would skip.
        assert!(file_in_scope("schema.sql", "", &Scope::All));
        assert!(file_in_scope("src/main.rs", "", &Scope::All));
    }

    #[test]
    fn files_for_rule_filters_a_rust_rule_to_rust_files() {
        let files = vec![f("a.rs", 10), f("b.tsx", 10), f("c.sql", 10)];
        let routed = files_for_rule(&r("RUST-1"), true, &files);
        assert_eq!(routed.len(), 1);
        assert_eq!(routed[0].0, "a.rs");
        // A cross-cutting rule keeps everything.
        assert_eq!(files_for_rule(&r("ARCH-1"), true, &files).len(), 3);
    }

    #[test]
    fn plan_groups_by_scope_and_estimates_savings_on_polyglot() {
        // 1000 chars of Rust, 1000 of web, 200 of sql config.
        let files = vec![f("a.rs", 1000), f("b.tsx", 1000), f("c.sql", 200)];
        // A rust rule, a web rule, and a cross-cutting arch rule.
        let rules = vec![r("RUST-1"), r("REACT-1"), r("ARCH-1")];
        let plan = plan_routes(&rules, &files, true);

        // Full (naive): 3 rules × 2200 chars = 6600.
        assert_eq!(plan.full_chars, 6600);
        // Routed: RUST-1 sees 1000 (rs), REACT-1 sees 1000 (tsx), ARCH-1 sees 2200 (all) = 4200.
        assert_eq!(plan.routed_chars, 4200);
        assert!((plan.saved_fraction() - (1.0 - 4200.0 / 6600.0)).abs() < 1e-9);
        assert!(
            plan.saved_fraction() > 0.0,
            "routing saves input on a polyglot repo"
        );

        // Groups: rust, web, and All (3 distinct scopes).
        assert_eq!(plan.groups.len(), 3);
    }

    #[test]
    fn no_savings_for_single_language_repo_with_cross_cutting_rules() {
        // A pure-Python repo audited by cross-cutting rules: routing changes nothing (safe no-op).
        let files = vec![f("a.py", 500), f("b.py", 500)];
        let rules = vec![r("ARCH-1"), r("SEC-1")];
        let plan = plan_routes(&rules, &files, true);
        assert_eq!(
            plan.routed_chars, plan.full_chars,
            "no language pruning possible"
        );
        assert_eq!(plan.saved_fraction(), 0.0);
    }

    #[test]
    fn python_rule_in_polyglot_skips_non_python() {
        // A Python rule in a repo that also has Rust: the Rust files are pruned for it.
        let files = vec![f("a.py", 300), f("b.rs", 700)];
        let rules = vec![r("PY-1")];
        let plan = plan_routes(&rules, &files, true);
        assert_eq!(
            plan.routed_chars, 300,
            "the PY rule audits only the .py file"
        );
        assert_eq!(plan.full_chars, 1000);
    }

    #[test]
    fn rule_id_with_unusual_separators_and_casing() {
        // Edge case: rule IDs can use dashes, underscores, or colons as separators.
        // Ensure all variants are handled correctly and case-insensitively.
        assert_eq!(
            rule_scope("rust-something-1"),
            Scope::Language("rust"),
            "lowercase prefix with dashes"
        );
        assert_eq!(
            rule_scope("RUST_SOMETHING_1"),
            Scope::Language("rust"),
            "uppercase prefix with underscores"
        );
        assert_eq!(
            rule_scope("Rust:Something:1"),
            Scope::Language("rust"),
            "mixed case prefix with colons (should uppercase and match)"
        );
        assert_eq!(
            rule_scope("RuSt-WeirdCase-1"),
            Scope::Language("rust"),
            "mixed case normalized to uppercase"
        );
    }

    #[test]
    fn polyglot_with_unknown_language_files() {
        // Edge case: repo contains files in unknown languages (e.g., .md, .json, .sql).
        // A RUST-* rule must still NOT match .sql or .md, but Scope::All must match all.
        let files = vec![
            f("a.rs", 100),
            f("b.md", 50),
            f("c.sql", 75),
            f("d.json", 25),
        ];

        let rust_rule = vec![r("RUST-1")];
        let arch_rule = vec![r("ARCH-1")];

        // RUST-1 sees only the .rs file.
        let plan1 = plan_routes(&rust_rule, &files, true);
        assert_eq!(plan1.routed_chars, 100);

        // ARCH-1 sees every code and config file (even unknown languages), but not the admitted
        // Markdown: a README is never judged against a code rule (V1 item 32).
        let plan2 = plan_routes(&arch_rule, &files, true);
        assert_eq!(plan2.routed_chars, 200); // 100 + 75 + 25, not the 50 of b.md

        // Files_for_rule filters correctly.
        let rust_files = files_for_rule(&r("RUST-1"), true, &files);
        assert_eq!(rust_files.len(), 1);
        assert_eq!(rust_files[0].0, "a.rs");

        let arch_files = files_for_rule(&r("ARCH-1"), true, &files);
        assert_eq!(
            arch_files.len(),
            3,
            "the Markdown file is not judged by ARCH-1"
        );
    }

    #[test]
    fn plan_routes_with_all_cross_cutting_set() {
        // Edge case: all rules are cross-cutting (Scope::All). No language pruning.
        // Saved fraction should be exactly 0.0.
        let files = vec![f("a.rs", 200), f("b.py", 300)];
        let rules = vec![r("ARCH-1"), r("SEC-1"), r("API-1")];
        let plan = plan_routes(&rules, &files, true);

        // Full: 3 rules × 500 chars = 1500.
        assert_eq!(plan.full_chars, 1500);
        // Routed: each rule sees all 500 chars = 1500.
        assert_eq!(plan.routed_chars, 1500);
        // No savings.
        assert_eq!(plan.saved_fraction(), 0.0);
        // Only one group (All scope).
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].scope, Scope::All);
        assert_eq!(plan.groups[0].rules.len(), 3);
    }

    #[test]
    fn plan_routes_deterministic_group_ordering() {
        // Edge case: multiple language-scoped groups should be ordered deterministically
        // (languages alphabetically, then All last). This prevents flaky test output.
        let files = vec![f("a.rs", 100), f("b.ts", 100), f("c.py", 100)];
        let rules = vec![
            r("REACT-1"), // web
            r("ARCH-1"),  // All
            r("PY-1"),    // python
            r("RUST-1"),  // rust
        ];
        let plan = plan_routes(&rules, &files, true);

        // Should have 4 groups (rust, python, web, All).
        assert_eq!(plan.groups.len(), 4);

        // Verify order: languages alphabetically (python, rust, web), then All.
        match &plan.groups[0].scope {
            Scope::Language(l) => assert_eq!(*l, "python"),
            _ => panic!("first group should be python"),
        }
        match &plan.groups[1].scope {
            Scope::Language(l) => assert_eq!(*l, "rust"),
            _ => panic!("second group should be rust"),
        }
        match &plan.groups[2].scope {
            Scope::Language(l) => assert_eq!(*l, "web"),
            _ => panic!("third group should be web"),
        }
        assert_eq!(plan.groups[3].scope, Scope::All);
    }

    #[test]
    fn empty_file_list_with_cross_cutting_rules() {
        // Edge case: no files to audit, but cross-cutting rules. Should have 0 routed chars.
        let files: Vec<(String, String)> = vec![];
        let rules = vec![r("ARCH-1"), r("SEC-1")];
        let plan = plan_routes(&rules, &files, true);

        assert_eq!(plan.full_chars, 0);
        assert_eq!(plan.routed_chars, 0);
        // Saved fraction on empty set should be 0.0 (safe default).
        assert_eq!(plan.saved_fraction(), 0.0);
    }

    #[test]
    fn rule_scope_detects_all_recognized_language_prefixes() {
        // Spot check: ensure a sample of prefixes are recognized.
        // Full list is in LANGUAGE_PREFIXES; this verifies the leading ones.
        assert_eq!(rule_scope("SEAORM-QUERY-1"), Scope::Language("rust"));
        assert_eq!(rule_scope("LEPTOS-COMPONENT-1"), Scope::Language("rust"));
        assert_eq!(rule_scope("DJANGO-SETTINGS-1"), Scope::Language("python"));
        assert_eq!(rule_scope("FASTAPI-ROUTE-1"), Scope::Language("python"));
        assert_eq!(rule_scope("NEXTJS-LAYOUT-1"), Scope::Language("web"));
        assert_eq!(rule_scope("ANGULAR-COMPONENT-1"), Scope::Language("web"));
        assert_eq!(rule_scope("SPRING-BOOT-1"), Scope::Language("jvm"));
        assert_eq!(rule_scope("DOTNET-ASYNC-1"), Scope::Language("csharp"));
    }

    // ── Declared scope (`applies_to`, rank 7) ────────────────────────────────────────

    fn scoped(id: &str, paths: &[&str], languages: &[&str]) -> AuditRule {
        AuditRule::new(id, "d").with_applies_to(Some(
            AppliesTo::new(
                paths.iter().map(|p| (*p).to_string()).collect(),
                languages.iter().map(|l| (*l).to_string()).collect(),
                vec![],
            )
            .unwrap(),
        ))
    }

    #[test]
    fn a_declared_path_glob_selects_matching_files_case_insensitively() {
        let rule = scoped("SUPA-1", &["**/*.sql", "supabase/**"], &[]);
        let files = vec![
            f("db/migrations/1.sql", 1),
            f("db/MIGRATIONS/2.SQL", 1),
            f("supabase/config.toml", 1),
            f("src/main.rs", 1),
            f("README.md", 1),
        ];
        let got: Vec<&str> = files_for_rule(&rule, true, &files)
            .iter()
            .map(|f| f.0.as_str())
            .collect();
        assert_eq!(
            got,
            vec![
                "db/migrations/1.sql",
                "db/MIGRATIONS/2.SQL",
                "supabase/config.toml"
            ]
        );
    }

    #[test]
    fn a_declared_scope_is_a_union_of_paths_and_languages() {
        let rule = scoped("X-1", &["**/*.sql"], &["rust"]);
        assert!(file_in_scope("a/b.sql", "", &scope_of(&rule, true)));
        assert!(file_in_scope("a/b.rs", "", &scope_of(&rule, true)));
        assert!(
            !file_in_scope("a/b.py", "", &scope_of(&rule, true)),
            "a file known to be another language, matching no glob, is out"
        );
    }

    #[test]
    fn a_file_with_an_unknown_language_is_sent_a_language_scoped_rule() {
        let rule = scoped("X-1", &[], &["rust"]);
        for unknown in ["Dockerfile", "notes.txt", "config/app.yaml", ".env", ""] {
            assert!(
                file_in_scope(unknown, "", &scope_of(&rule, true)),
                "`{unknown}` has no recognized language: the rule must be sent"
            );
        }
        assert!(!file_in_scope("ui/app.tsx", "", &scope_of(&rule, true)));
    }

    #[test]
    fn a_paths_only_scope_does_not_send_unmatched_unknown_files() {
        let rule = scoped("X-1", &["**/*.sql"], &[]);
        assert!(!file_in_scope("notes.txt", "", &scope_of(&rule, true)));
        assert!(!file_in_scope("Dockerfile", "", &scope_of(&rule, true)));
    }

    #[test]
    fn the_id_prefix_language_and_the_declared_scope_both_must_hold() {
        let rule = scoped("RUST-X-1", &["crates/**"], &[]);
        let s = scope_of(&rule, true);
        assert!(file_in_scope("crates/a/src/lib.rs", "", &s));
        assert!(!file_in_scope("crates/a/Cargo.toml", "", &s), "not Rust");
        assert!(
            !file_in_scope("tools/x.rs", "", &s),
            "outside the declared path"
        );
    }

    #[test]
    fn the_switch_off_ignores_the_declared_scope_entirely() {
        let rule = scoped("SEC-X-1", &["**/*.sql"], &[]);
        assert_eq!(scope_of(&rule, false), Scope::All);
        let files = vec![f("a.sql", 10), f("b.rs", 10)];
        assert_eq!(files_for_rule(&rule, false, &files).len(), 2);
        let rust = scoped("RUST-X-1", &["**/*.sql"], &[]);
        assert_eq!(scope_of(&rust, false), Scope::Language("rust"));
        let plan = plan_routes(&[rule, rust], &files, false);
        assert!(plan
            .groups
            .iter()
            .all(|g| !matches!(g.scope, Scope::Declared { .. })));
    }

    #[test]
    fn rules_sharing_a_declared_scope_share_a_group_whatever_the_authored_order() {
        let a = scoped("A-1", &["x/**", "y/**"], &[]);
        let b = scoped("B-1", &["y/**", "x/**"], &[]);
        let c = scoped("C-1", &["z/**"], &[]);
        let plan = plan_routes(&[a, b, c, r("ARCH-1")], &[f("x/a.rs", 1)], true);
        assert_eq!(plan.groups.len(), 3, "two declared groups + All");
        assert_eq!(plan.groups[0].rules.len(), 2);
        assert_eq!(plan.groups[2].scope, Scope::All, "All stays last");
    }

    #[test]
    fn a_declared_scope_cuts_the_routed_volume() {
        let files = vec![f("a.sql", 100), f("b.rs", 900)];
        let plan = plan_routes(&[scoped("SUPA-1", &["**/*.sql"], &[])], &files, true);
        assert_eq!(plan.full_chars, 1000);
        assert_eq!(plan.routed_chars, 100);
    }

    #[test]
    fn audit_rules_carry_the_corpus_declared_scope_and_default_to_none() {
        let mut set = camerata_rules::RuleSet::default();
        let mut declared = camerata_rules::bare_rule("SUPA-RLS-1", "supabase:rls");
        declared.applies_to =
            Some(AppliesTo::new(vec!["**/*.sql".into()], vec![], vec![]).unwrap());
        set.push(declared);
        set.push(camerata_rules::bare_rule("ARCH-1", "universal"));
        let pairs = vec![
            ("SUPA-RLS-1".to_string(), "d".to_string()),
            ("ARCH-1".to_string(), "d".to_string()),
            ("NOT-IN-CORPUS-1".to_string(), "d".to_string()),
        ];
        let rules = audit_rules(&pairs, Some(&set));
        assert!(rules[0].applies_to.is_some());
        assert!(rules[1].applies_to.is_none());
        assert!(
            rules[2].applies_to.is_none(),
            "an unknown rule gets no scope"
        );
        assert!(audit_rules(&pairs, None)
            .iter()
            .all(|r| r.applies_to.is_none()));
    }

    fn with_markers(id: &str, paths: &[&str], markers: &[&str]) -> AuditRule {
        AuditRule::new(id, "d").with_applies_to(Some(
            AppliesTo::new(
                paths.iter().map(|p| (*p).to_string()).collect(),
                vec![],
                markers.iter().map(|m| (*m).to_string()).collect(),
            )
            .unwrap(),
        ))
    }

    #[test]
    fn a_content_marker_sends_the_rule_with_a_file_whatever_its_path_or_language() {
        let rule = with_markers(
            "SQL-1",
            &["**/*.sql"],
            &["create policy", "security definer"],
        );
        let s = scope_of(&rule, true);
        // A TypeORM migration, a Rails migration and a Python RunSQL, none under a SQL path.
        assert!(file_in_scope(
            "src/data/setup.ts",
            r#"await queryRunner.query("CREATE POLICY p ON t USING (true)")"#,
            &s
        ));
        assert!(file_in_scope(
            "lib/boot.rb",
            "execute <<~SQL\n  create function f() returns int security definer\nSQL",
            &s
        ));
        assert!(file_in_scope("x/y.py", "RunSQL('Create Policy p ...')", &s));
        // The path alone still admits a file with no marker.
        assert!(file_in_scope("db/1.sql", "select 1;", &s));
        // Neither path nor marker: out.
        assert!(!file_in_scope("src/app.tsx", "export const x = 1;", &s));
    }

    #[test]
    fn a_marker_scope_alone_has_no_language_part_so_unmatched_unknown_files_are_out() {
        let rule = with_markers("SQL-1", &[], &["create policy"]);
        assert!(!file_in_scope("notes.txt", "hello", &scope_of(&rule, true)));
        assert!(file_in_scope(
            "notes.txt",
            "see CREATE POLICY",
            &scope_of(&rule, true)
        ));
    }

    #[test]
    fn content_markers_are_ignored_when_the_switch_is_off() {
        let rule = with_markers("SQL-1", &[], &["create policy"]);
        assert_eq!(scope_of(&rule, false), Scope::All);
    }

    #[test]
    fn module_and_razor_extensions_resolve_to_their_languages() {
        for (ext, lang) in [
            ("mjs", "web"),
            ("cjs", "web"),
            ("mts", "web"),
            ("cts", "web"),
            ("cshtml", "csharp"),
            ("razor", "csharp"),
        ] {
            assert_eq!(lang_for_extension(ext), Some(lang), "{ext}");
        }
        let react = r("REACT-1");
        assert!(file_in_scope("src/x.mjs", "", &scope_of(&react, true)));
        assert!(file_in_scope("src/x.cts", "", &scope_of(&react, true)));
        let cs = r("CSHARP-X-1");
        assert!(file_in_scope(
            "Views/Home/Index.cshtml",
            "",
            &scope_of(&cs, true)
        ));
    }

    // ── H10: language scopes that dropped files a rule needs ─────────────────────────────

    #[test]
    fn a_spring_rule_is_routed_to_java_and_kotlin_alike() {
        let spring = r("SPRING-NO-FIELD-INJECTION-1");
        let scope = scope_of(&spring, true);
        assert!(file_in_scope("src/A.java", "", &scope));
        assert!(file_in_scope("src/B.kt", "", &scope));
        assert!(file_in_scope(
            "build.gradle.kts",
            "",
            &scope_of(&r("KOTLIN-1"), true)
        ));
        assert!(!file_in_scope("src/c.py", "", &scope));
        // The corpus names its Spring rules JAVA-SPRING-*: the same JVM scope, not Java alone.
        let corpus_spring = scope_of(&r("JAVA-SPRING-CONSTRUCTOR-INJECTION-1"), true);
        assert_eq!(corpus_spring, Scope::Language("jvm"));
        assert!(file_in_scope("src/B.kt", "", &corpus_spring));
        assert!(file_in_scope("src/A.java", "", &corpus_spring));
        // A plain Java rule stays Java-only.
        assert!(!file_in_scope(
            "src/B.kt",
            "",
            &scope_of(&r("JAVA-1"), true)
        ));
    }

    #[test]
    fn a_language_group_receives_the_manifests_of_its_own_language_only() {
        let files = vec![
            f("src/main.rs", 10),
            f("Cargo.toml", 10),
            f("web/app.ts", 10),
            f("web/package.json", 10),
            f("svc/App.java", 10),
            f("svc/pom.xml", 10),
            f("svc/build.gradle.kts", 10),
            f("svc/src/main/resources/application.yml", 10),
            f("api/main.py", 10),
            f("api/pyproject.toml", 10),
            f("api/requirements-dev.txt", 10),
            f("README.md", 10),
        ];
        let picked = |id: &str| -> Vec<String> {
            files_for_rule(&r(id), true, &files)
                .into_iter()
                .map(|(p, _)| p.clone())
                .collect()
        };
        // Each language group gets its own manifests, not every manifest in the repo.
        assert_eq!(picked("RUST-1"), ["src/main.rs", "Cargo.toml"]);
        assert_eq!(picked("REACT-1"), ["web/app.ts", "web/package.json"]);
        assert_eq!(
            picked("SPRING-1"),
            [
                "svc/App.java",
                "svc/pom.xml",
                "svc/build.gradle.kts",
                "svc/src/main/resources/application.yml"
            ]
        );
        assert_eq!(
            picked("PY-1"),
            [
                "api/main.py",
                "api/pyproject.toml",
                "api/requirements-dev.txt"
            ]
        );
        // The group and the plan agree with the per-rule view.
        let rust = r("RUST-1");
        let group = files_in_scope(&files, &scope_of(&rust, true));
        assert_eq!(group.len(), 2, "{group:?}");
        assert_eq!(plan_routes(&[rust], &files, true).routed_chars, 20);
    }

    #[test]
    fn manifest_names_map_to_their_language() {
        for (path, lang) in [
            ("Cargo.toml", "rust"),
            ("web/package.json", "web"),
            ("pom.xml", "jvm"),
            ("build.gradle", "jvm"),
            ("build.gradle.kts", "jvm"),
            ("src/main/resources/application.properties", "jvm"),
            ("src/main/resources/application-prod.yml", "jvm"),
            ("pyproject.toml", "python"),
            ("requirements.txt", "python"),
            ("requirements-dev.txt", "python"),
            ("setup.py", "python"),
            ("proj/settings.py", "python"),
            ("App/App.csproj", "csharp"),
            ("go.mod", "go"),
            ("Gemfile", "ruby"),
            ("composer.json", "php"),
        ] {
            assert_eq!(manifest_language(path), Some(lang), "{path}");
        }
        for path in ["README.md", "src/main.rs", "notes.txt", "package.json.bak"] {
            assert_eq!(manifest_language(path), None, "{path}");
        }
    }

    #[test]
    fn a_language_group_with_no_source_file_stays_empty_even_with_a_manifest() {
        // A Rust rule in a TypeScript repo must still be "not assessed", not "ran, found nothing"
        // on a lone package.json.
        let files = vec![f("src/app.ts", 10), f("package.json", 10)];
        let scope = scope_of(&r("RUST-1"), true);
        assert!(files_in_scope(&files, &scope).is_empty());
        assert!(files_for_rule(&r("RUST-1"), true, &files).is_empty());
    }

    #[test]
    fn single_file_components_and_more_c_family_extensions_have_a_language() {
        for (ext, lang) in [
            ("vue", "web"),
            ("svelte", "web"),
            ("astro", "web"),
            ("kts", "kotlin"),
            ("cc", "cpp"),
            ("hpp", "cpp"),
            ("cxx", "cpp"),
        ] {
            assert_eq!(lang_for_extension(ext), Some(lang), "{ext}");
        }
    }
    // ── V1 item 32: rule routing for the admitted text kinds ──────────────────────────────

    /// The ids of `rules` that are sent `path` (one table: `TEXT_ROUTES`).
    fn rules_sent<'a>(path: &str, ids: &[&'a str]) -> Vec<&'a str> {
        let file = vec![f(path, 10)];
        ids.iter()
            .copied()
            .filter(|id| !files_for_rule(&r(id), true, &file).is_empty())
            .collect()
    }

    /// One id of every family: code (ARCH, SQL, API, PROC, UI), the language-pinned ones, and the
    /// ids the table names.
    const SAMPLE_IDS: &[&str] = &[
        "ARCH-STRICT-LAYERING-1",
        "ARCH-NO-SECRETS-IN-URL-1",
        "SQL-DB-INDEX-2",
        "RUST-DIOXUS-2",
        "JAVASCRIPT-REACT-HOOKS-1",
        "UI-STATE-SHAPE-1",
        "SEC-NO-RAW-SQL-CONCAT-1",
        "SEC-NO-HARDCODED-SECRETS-1",
        "SEC-NO-UNSAFE-HTML-SINK-1",
        "SEC-CSRF-SERVER-RENDERED-FORMS-1",
        "SEC-NO-COMMAND-INJECTION-1",
        "SEC-NO-AI-REVIEWER-INSTRUCTIONS-1",
        "CICD-LEAST-PRIVILEGE-TOKEN-1",
    ];

    #[test]
    fn a_template_or_html_page_is_judged_by_the_web_and_secret_rules_only() {
        for path in [
            "views/page.ejs",
            "app/views/x.html.erb",
            "public/index.html",
        ] {
            assert_eq!(
                rules_sent(path, SAMPLE_IDS),
                [
                    "ARCH-NO-SECRETS-IN-URL-1",
                    "SEC-NO-HARDCODED-SECRETS-1",
                    "SEC-NO-UNSAFE-HTML-SINK-1",
                    "SEC-CSRF-SERVER-RENDERED-FORMS-1",
                ],
                "{path}"
            );
        }
    }

    #[test]
    fn a_makefile_is_judged_by_the_shell_secret_and_ci_rules_only() {
        for path in ["Makefile", "sub/Procfile", "Justfile"] {
            assert_eq!(
                rules_sent(path, SAMPLE_IDS),
                [
                    "ARCH-NO-SECRETS-IN-URL-1",
                    "SEC-NO-HARDCODED-SECRETS-1",
                    "SEC-NO-COMMAND-INJECTION-1",
                    "CICD-LEAST-PRIVILEGE-TOKEN-1",
                ],
                "{path}"
            );
        }
    }

    #[test]
    fn a_readme_is_never_judged_against_a_code_rule_and_a_stylesheet_only_for_secrets() {
        assert_eq!(
            rules_sent("README.md", SAMPLE_IDS),
            [
                "ARCH-NO-SECRETS-IN-URL-1",
                "SEC-NO-HARDCODED-SECRETS-1",
                "SEC-NO-AI-REVIEWER-INSTRUCTIONS-1",
            ]
        );
        assert_eq!(
            rules_sent("styles/site.scss", SAMPLE_IDS),
            ["ARCH-NO-SECRETS-IN-URL-1", "SEC-NO-HARDCODED-SECRETS-1"]
        );
    }

    #[test]
    fn code_files_keep_every_rule_they_had() {
        let all_code: Vec<&str> = SAMPLE_IDS
            .iter()
            .copied()
            .filter(|id| !id.starts_with("RUST-") && !id.starts_with("JAVASCRIPT-"))
            .collect();
        assert_eq!(rules_sent("src/db.sql", SAMPLE_IDS), all_code);
    }

    #[test]
    fn a_declared_scope_cannot_send_a_rule_to_a_kind_the_table_does_not_name() {
        // A rule that declares a language scope matches a file of unknown language; for an
        // admitted document the table decides first.
        let rule = scoped("X-1", &[], &["rust"]);
        assert!(!file_in_scope("README.md", "", &scope_of(&rule, true)));
        assert!(file_in_scope("notes.txt", "", &scope_of(&rule, true)));
        let table_rule = scoped("SEC-NO-UNSAFE-HTML-SINK-1", &[], &["rust"]);
        assert!(file_in_scope(
            "views/p.ejs",
            "",
            &scope_of(&table_rule, true)
        ));
        assert!(!file_in_scope(
            "README.md",
            "",
            &scope_of(&table_rule, true)
        ));
    }

    #[tokio::test]
    async fn the_routing_table_names_only_corpus_rules() {
        let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
        for (id, kinds) in TEXT_ROUTES {
            assert!(corpus.get_by_id(id).is_some(), "{id} is not a corpus rule");
            assert_ne!(*kinds, TextKinds::NONE, "{id}");
        }
    }
}

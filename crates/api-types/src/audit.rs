//! The five-kind finding taxonomy (Pass-1 W3, requirement A5.6 of
//! the audit findings tracker).
//!
//! The post-inspection table was built on a binary premise: a row is a violation or it is
//! not. That premise no longer holds — an inspection now returns true violations, consistency
//! deviations, suggested conventions with ZERO violations, "no convention adopted"
//! observations, and honesty rows for rules that could not be evaluated at all.
//! [`FindingKind`] is that taxonomy as a FIRST-CLASS structured field on every finding row,
//! populated by whatever produced the row — NEVER derived downstream by scanning model prose
//! (the Fable review's hard constraint: structured identity, never keyword-list adjustment).
//!
//! ## Wire shape
//!
//! The enum is internally tagged on `"kind"` and designed to be `#[serde(flatten)]`ed into a
//! findings row, so the exported JSON reads:
//!
//! ```json
//! { "...row fields...", "kind": "deviation", "deviating_sites": 2, "assessed_sites": 47,
//!   "convention_option_id": "versioned", "convention_label": "URI-versioned endpoints" }
//! ```
//!
//! Every variant carries everything a consumer needs WITHOUT re-deriving it from prose: a
//! `Deviation` row alone is enough to render "all but 2 of your 47 assessed sites follow
//! <convention>; these 2 deviate" — numerator, denominator, and the observed majority
//! convention are structured fields, never parsed out of `detail`.
//!
//! ## Back-compat / the honesty rule for absent kinds
//!
//! The owning row field is `Option<FindingKind>` with `#[serde(default)]` so reports
//! persisted before this field existed still deserialize. `None` is NOT a synonym for
//! `Defect`: an exporter must surface it as its own explicit wire value
//! ([`UNSPECIFIED_KIND_TAG`]) so a legacy/unmapped emission path is VISIBLE as a gap rather
//! than silently counted as a violation (the tracker's backfill rule: nothing may default
//! silently to `Defect`).

use serde::{Deserialize, Serialize};

/// The wire tag an exporter uses for a row whose producer never assigned a [`FindingKind`]
/// (a report persisted before the taxonomy existed, or an emission path missed by the
/// backfill — the latter is a bug to surface, not to paper over). Deliberately NOT a
/// [`FindingKind`] variant: no producer may ever emit it, it exists only as the exporters'
/// honest rendering of an absent kind.
pub const UNSPECIFIED_KIND_TAG: &str = "unspecified";

/// What a finding row IS — the five-kind taxonomy (A5.6). See the module doc comment.
///
/// Internally tagged on `"kind"` (snake_case tags: `defect` / `deviation` /
/// `convention_observed` / `no_convention` / `not_assessed`) so a flattened row carries one
/// flat `"kind"` discriminator plus the variant's own payload fields as siblings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FindingKind {
    /// An objective fault. Arises from a `kind = "defect"` rule, from a `decision` /
    /// `default_with_exceptions` rule whose decided option is flagged `violates` (the
    /// repo was judged to follow the rule's own named degenerate form), or from any
    /// deterministic producer whose whole vocabulary is faults (the content-rule floor,
    /// external-tool previews, the dependency audit, the architectural checkers, the
    /// model's advisory pass). Severity is unconstrained apart from the rule's
    /// `max_severity` ceiling (E2). Carries no payload of its own: provenance (which
    /// producer) is already a structured axis on the row (`preview_tool`, citation tier),
    /// and duplicating it here would create two sources of truth.
    Defect,
    /// A consistency violation against the convention the codebase itself predominantly
    /// follows — "all but 2 of your API endpoints do NOT use API versioning, therefore you
    /// have 2 consistency violations." One row per deviating site; every row for the same
    /// rule carries the same group-level numbers (see [`DeviationKind`]).
    Deviation(DeviationKind),
    /// The codebase consistently follows a convention and there are ZERO violations.
    /// Informational — and it SHIPS in the product (A5.5): the audit derives the decisions,
    /// governance later enforces them. One row per rule.
    ConventionObserved(ConventionObservedKind),
    /// No convention has been adopted: the codebase is inconsistent with no clear majority.
    /// Per A5.3 this is ONE informational row per rule, never N violations — the emission
    /// pipeline severs the per-site violation path for such a rule and synthesizes exactly
    /// one of these from the per-rule recommendation record (see
    /// `camerata_server::ai_audit::audit_repo`).
    NoConvention(NoConventionKind),
    /// The rule was armed but could not be evaluated (tool failed, no files matched, the
    /// model declined). An honesty row, distinguishable from "assessed and clean".
    NotAssessed(NotAssessedKind),
}

impl FindingKind {
    /// The stable wire tag for this kind — exactly the internally-tagged serde
    /// discriminator, exposed so renderers (xlsx cells, PDF labels) never re-derive it.
    pub fn tag(&self) -> &'static str {
        match self {
            FindingKind::Defect => "defect",
            FindingKind::Deviation(_) => "deviation",
            FindingKind::ConventionObserved(_) => "convention_observed",
            FindingKind::NoConvention(_) => "no_convention",
            FindingKind::NotAssessed(_) => "not_assessed",
        }
    }

    /// The wire tag for an `Option<FindingKind>` as the exporters render it: the kind's own
    /// tag, or [`UNSPECIFIED_KIND_TAG`] when the producer never assigned one. Centralized so
    /// "absent is surfaced, never silently `defect`" is a single shared decision.
    pub fn tag_or_unspecified(kind: Option<&FindingKind>) -> &'static str {
        kind.map(FindingKind::tag).unwrap_or(UNSPECIFIED_KIND_TAG)
    }

    /// Whether this kind is an INFORMATIONAL observation (convention observed / no
    /// convention / not assessed) rather than something wrong at a site (defect/deviation).
    /// Informational kinds always ship at `info` severity and live outside the action tiers.
    pub fn is_informational(&self) -> bool {
        matches!(
            self,
            FindingKind::ConventionObserved(_)
                | FindingKind::NoConvention(_)
                | FindingKind::NotAssessed(_)
        )
    }
}

/// WHO can fix a finding — the W33 "ownership" axis, orthogonal to `kind` (what it is),
/// `severity` (how bad), and the disposition (the triage call). It answers: is the fix in the
/// client's OWN first-party code, or does it live somewhere they do not control? A non-
/// `ClientOwned` finding is real and keeps its true severity, but it is routed out of the action
/// tiers into a "Findings outside your direct control" section and excluded from the remediation
/// budget — ranking an unfixable finding beside an actionable one spends the client's attention
/// on something they cannot act on. Derived per finding (see `camerata_server::ownership`), never
/// hand-authored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Ownership {
    /// The fix is in the client's own code — the normal, actionable case (today's default for
    /// every finding). Stays in the action tiers and the remediation budget.
    #[default]
    ClientOwned,
    /// A platform-managed resource the client cannot change (e.g. Supabase `auth.*`/`storage.*`
    /// RLS). Action: accept the risk or escalate to the platform.
    PlatformManaged,
    /// A third-party dependency with NO patched version available yet (a dependency WITH a fix
    /// stays `ClientOwned` — upgrading is the fix). Action: monitor the advisory, accept, or
    /// replace the dependency.
    ExternalDependency,
    /// Generated output — the fix belongs in the generator/source, not the artifact.
    Generated,
    /// Vendored third-party code — the fix belongs upstream.
    Vendored,
}

impl Ownership {
    /// The stable snake_case wire tag, for exporters that render a cell/column rather than
    /// serde (the xlsx, the CSV header value).
    pub fn tag(&self) -> &'static str {
        match self {
            Ownership::ClientOwned => "client_owned",
            Ownership::PlatformManaged => "platform_managed",
            Ownership::ExternalDependency => "external_dependency",
            Ownership::Generated => "generated",
            Ownership::Vendored => "vendored",
        }
    }

    /// Whether the client can fix this in their own code. Only `ClientOwned` is directly
    /// fixable; every other ownership routes to the "outside your control" section and out of
    /// the remediation budget.
    pub fn is_client_fixable(&self) -> bool {
        matches!(self, Ownership::ClientOwned)
    }
}

/// The exporters' ALWAYS-PRESENT wire rendering of an `Option<FindingKind>` (Pass-1 W3,
/// A5.6's backfill rule): a known kind serializes exactly as the kind itself (internally
/// tagged, flat payload), while an ABSENT kind serializes as `{"kind": "unspecified"}` — the
/// `kind` key is therefore present on EVERY exported row, so a consumer can never confuse "a
/// legacy/unmapped row" with "a defect" (or with a row whose producer simply forgot the
/// field). Designed to be `#[serde(flatten)]`ed into an export row struct; serialize-only by
/// design (exports are write-only artifacts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindOnWire(pub Option<FindingKind>);

impl KindOnWire {
    /// The row's wire tag — the kind's own tag, or [`UNSPECIFIED_KIND_TAG`].
    pub fn tag(&self) -> &'static str {
        FindingKind::tag_or_unspecified(self.0.as_ref())
    }
}

impl Serialize for KindOnWire {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Some(kind) => kind.serialize(serializer),
            None => {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("kind", UNSPECIFIED_KIND_TAG)?;
                map.end()
            }
        }
    }
}

/// Payload of [`FindingKind::Deviation`] — the structured sentence. All counts are
/// GROUP-level (per rule, across the whole scan), repeated verbatim on every deviating row
/// for that rule, so any single row suffices to render "N of M sites deviate from
/// <convention>" without joining rows or parsing prose.
///
/// Field-name note: these flatten into the finding row's own JSON object, so every name here
/// must stay disjoint from the row's field names (`severity`, `detail`, `snippet`, …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviationKind {
    /// NUMERATOR: how many sites deviate from the observed convention for this rule, across
    /// the whole scan — computed structurally by the pipeline (rows under the rule plus
    /// each row's absorbed merge sites), never model-counted.
    pub deviating_sites: usize,
    /// DENOMINATOR: how many sites this rule's decision applies to in total (deviating +
    /// conforming), when the producer could establish it — the recommendation pass reports
    /// it as a structured field. `None` means the producer could not count honestly;
    /// renderers then show the numerator alone rather than fabricating a denominator.
    pub assessed_sites: Option<usize>,
    /// The observed majority convention's option id on the rule (structured identity into
    /// the corpus), when the convention corresponds to an authored option. `None` only for
    /// a producer that established a majority convention outside the authored option set.
    pub convention_option_id: Option<String>,
    /// The observed majority convention's human label, verbatim from the AUTHORED corpus
    /// option (never model prose) whenever `convention_option_id` resolves.
    pub convention_label: String,
    /// Where the standard these rows depart from came from (design section 4). `None` reads
    /// as observed, which is what every report saved before the convention model means.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_source: Option<StandardSource>,
    /// The rule's default option label when the standard is a different option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub differs_from_default: Option<String>,
    /// How many places follow the standard's own option (not "assessed minus departing": places of
    /// a third option, and places of the rule's default while the standard is only observed, are
    /// neither). `None` when the producer did not count, and for a report saved before this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub following_sites: Option<usize>,
}

/// Payload of [`FindingKind::ConventionObserved`] — the convention the codebase was judged
/// to consistently follow, as structured corpus identity (A5.5: this set ships in the
/// product as the derived decision set).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConventionObservedKind {
    /// The authored option id the codebase follows.
    pub convention_option_id: String,
    /// The authored option's human label (corpus text, never model prose).
    pub convention_label: String,
    /// Where the standard came from. `None` reads as observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_source: Option<StandardSource>,
    /// The rule's default option label when the standard is a different option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub differs_from_default: Option<String>,
    /// How many of the places checked follow another option. Nothing may say "consistently" or
    /// "no exceptions" about the convention unless this is 0. Places of the rule's own default
    /// count here although they are no departure.
    #[serde(default, skip_serializing_if = "no_places")]
    pub other_places: usize,
    /// How many places somebody listed that could not be checked. Each of them is a question of its
    /// own in the report. They are not among `other_places` and `checked_places`, and nothing may
    /// say "consistently" or "no exceptions" beside them either.
    #[serde(default, skip_serializing_if = "no_places")]
    pub open_places: usize,
    /// How many places were checked, `other_places` among them. `None` when nobody counted, and
    /// for a report saved before this field until it is loaded with its rule's record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_places: Option<usize>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn no_places(n: &usize) -> bool {
    *n == 0
}

/// One authored option's observed usage inside a [`NoConventionKind`] row — which options
/// the codebase was seen using, and (when the producer counted) at how many sites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedOptionUsage {
    /// The authored option id (validated against the rule's real options by the parser —
    /// a usage naming a non-existent option is dropped at parse, never carried).
    pub option_id: String,
    /// The authored option's human label.
    pub label: String,
    /// How many sites were seen using this option, when the producer reported a count as a
    /// structured field. `None` = observed but not counted.
    pub sites: Option<usize>,
}

/// Payload of [`FindingKind::NoConvention`] — the observed split. May be empty when the
/// producer established "no clear majority" without a per-option breakdown; the row is
/// still honest (the `detail` prose explains), just not enumerated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoConventionKind {
    /// The authored options the codebase was observed using, with per-option site counts
    /// when available.
    pub observed_options: Vec<ObservedOptionUsage>,
    /// The reviewer chose "No recommendation, leave it to the client" for this rule.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_to_client: bool,
}

/// Why a [`FindingKind::NotAssessed`] rule could not be evaluated. A closed, structured
/// vocabulary — never free text — so consumers can filter/aggregate without prose-matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotAssessedReason {
    /// The pass that would have evaluated this rule failed or timed out.
    PassFailed,
    /// The rule was armed but no file in the scan matched its scope, so nothing was ever
    /// judged against it.
    NoFilesMatched,
    /// An external tool this rule depends on could not run.
    ToolFailed,
    /// The model declined/omitted a judgment for this rule.
    ModelDeclined,
}

impl NotAssessedReason {
    /// Stable wire string (the serde snake_case tag), for renderers.
    pub fn as_str(self) -> &'static str {
        match self {
            NotAssessedReason::PassFailed => "pass_failed",
            NotAssessedReason::NoFilesMatched => "no_files_matched",
            NotAssessedReason::ToolFailed => "tool_failed",
            NotAssessedReason::ModelDeclined => "model_declined",
        }
    }
}

impl NotAssessedReason {
    /// The heading a reviewer reads over a group of these rows. The model's honest "unsure" is
    /// not a refusal, so it reads "Not settled"; the other classes keep their wire string.
    pub fn heading(self) -> &'static str {
        match self {
            NotAssessedReason::ModelDeclined => "Not settled",
            other => other.as_str(),
        }
    }
}

/// Payload of [`FindingKind::NotAssessed`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotAssessedKind {
    /// The structured reason class — see [`NotAssessedReason`].
    pub reason: NotAssessedReason,
    /// The producer's verbatim detail for the failure (an error message, the unmatched
    /// scope), carried for the human reader. Named `reason_detail` (not `detail`) because
    /// this payload flattens into a row that already has its own `detail` field.
    pub reason_detail: String,
}

/// Where the standard of a rule with options came from (convention model, section 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandardSource {
    /// The reviewer's ruling for this inspection.
    Reviewer,
    /// The convention two thirds of the assessed places follow.
    Observed,
    /// A rule with a default and no ruling and no observed convention: the rule's own default
    /// (also the project's chosen option when that is the default).
    RuleDefault,
    /// A rule with no ruling and no observed convention whose project chose an option earlier
    /// that is not the rule's default.
    EarlierChoice,
    /// A rule with no ruling, no observed convention, no default and no earlier choice: the
    /// option most of the places follow.
    MostCommon,
    /// No standard.
    #[default]
    None,
}

/// Whether a place (or finder row) conforms to the standard of its rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceStatus {
    /// Follows the standard.
    Conforms,
    /// Departs from the standard.
    Departs,
    /// Follows the rule's default while the standard is only observed and differs from it.
    FollowsRuleDefault,
    /// There is no standard, so nothing departs.
    #[default]
    NoStandard,
}

/// How the option of a finder row's place was worked out (never stored as a guess).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionBasis {
    /// A recorded place of an option is inside the row's line range.
    Listed,
    /// No recorded place matched and exactly one option other than the judged one is in use.
    OnlyOther,
    /// Neither.
    #[default]
    Unknown,
}

/// Where a proposal came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalBasis {
    /// The rule's default.
    #[default]
    RuleDefault,
    /// The option the project chose earlier, when it is not the rule's default.
    EarlierChoice,
}

/// One place that follows an option, as recorded by the scan.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CensusPlace {
    pub path: String,
    pub line: usize,
    /// The trimmed line, redacted, at most 200 characters.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub status: PlaceStatus,
}

/// One option of a rule with its honest total and its recorded places.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OptionCensus {
    pub option_id: String,
    pub label: String,
    #[serde(default)]
    pub violates: bool,
    /// The honest total, which may exceed the places listed.
    #[serde(default)]
    pub count: Option<usize>,
    /// At most ten from one inspection. After a rescan, those of the unchanged files and those of
    /// the files read again.
    #[serde(default)]
    pub places: Vec<CensusPlace>,
}

/// A finder row that cites a rule with options, and what the resolver worked out for it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FinderRowRef {
    pub site_key: String,
    pub path: String,
    pub line: usize,
    #[serde(default)]
    pub note: String,
    /// The rule id the row is keyed to now (it may have moved to another rule at scan time).
    #[serde(default)]
    pub keyed_rule_id: String,
    #[serde(default)]
    pub option_id: Option<String>,
    #[serde(default)]
    pub option_basis: OptionBasis,
    #[serde(default)]
    pub status: PlaceStatus,
}

/// A proposal for the standard, shown when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Proposal {
    pub option_id: String,
    #[serde(default)]
    pub basis: ProposalBasis,
}

/// The resolved standard of one rule, written by the resolver.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StandardState {
    #[serde(default)]
    pub option_id: Option<String>,
    #[serde(default)]
    pub source: StandardSource,
    /// The reviewer chose no recommendation.
    #[serde(default)]
    pub left_to_client: bool,
    #[serde(default)]
    pub ruling_id: Option<String>,
    /// The default's label, when the standard is not the default.
    #[serde(default)]
    pub differs_from_default: Option<String>,
    /// Only when `option_id` is None and the rule was not left to the client.
    #[serde(default)]
    pub proposal: Option<Proposal>,
    #[serde(default)]
    pub departing_places: usize,
    #[serde(default)]
    pub conforming_places: usize,
}

/// One record per (repo, rule with options): the facts the resolver turns into rows.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RuleConvention {
    pub repo: String,
    pub rule_id: String,
    /// The rule file's default option.
    #[serde(default)]
    pub default_option_id: Option<String>,
    /// What the finder's directive was.
    #[serde(default)]
    pub judged_option_id: Option<String>,
    /// The option two thirds of the places follow, if any.
    #[serde(default)]
    pub observed_option_id: Option<String>,
    /// None on an upgraded old report.
    #[serde(default)]
    pub assessed_places: Option<usize>,
    /// False on an old report: the overlay says the places were not recorded.
    #[serde(default)]
    pub places_recorded: bool,
    /// Only the files that rescans read are counted: the inspection before them recorded no
    /// places, so nobody knows what the rest of the code does.
    #[serde(default, skip_serializing_if = "is_false")]
    pub read_again_only: bool,
    /// Some of the counts are those of an earlier inspection and can be too high: files changed
    /// since, and not every counted place is listed. Nothing may state them as today's.
    #[serde(default, skip_serializing_if = "is_false")]
    pub counted_earlier: bool,
    #[serde(default)]
    pub options: Vec<OptionCensus>,
    #[serde(default)]
    pub standard: StandardState,
    #[serde(default)]
    pub finder_rows: Vec<FinderRowRef>,
    /// The rule never reports a fault (`note_only` in its file): no place departs, whatever the
    /// standard is. The record only shows which way the app does it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub note_only: bool,
    /// The severity that the engine's own row gets at a place of a way that is always wrong: the
    /// highest one that the rule's text names, as far as the rule's maximum allows. None when the
    /// rule has no such way, when its text names no severity, and in a report from before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_way_severity: Option<String>,
}

/// The reason a file that declares itself generated is not read for the inspection, as every
/// surface states it (Coverage, `camerata count`, the pre-start check). One phrase in one place,
/// so no surface words it differently.
///
/// What each class of file that is never read gets (#619): a file that declares itself generated
/// is searched for secrets by the pattern checks and also goes through the linters, which run
/// over the folder; neither reads it for the inspection or bills it. Generated by name or folder,
/// vendored and lockfile files get the secret search only (`onboard::secret_only`).
///
/// This is the one place the wording lives ("searched", Zach 2026-11-23): flip a word here and
/// every surface follows. The second phrase is for a generated file the secret checks did NOT
/// search (floor off, over the search ceiling, not text), so Coverage never claims a search that
/// did not happen.
pub const GENERATED_FILES_LABEL: &str =
    "generated: searched for secrets and by the linters, not billed";
/// The reason for a generated file that was not searched for secrets either. The linters run over
/// the folder as they do over any file, so it does not claim they skipped it.
pub const GENERATED_UNSEARCHED_LABEL: &str =
    "generated: not billed, not searched for secrets, run through the linters";

/// The reason a hand-written file of a type the inspection does not read yet is not read (GitHub
/// #338, "list now, inspect later"), as every surface states it: Coverage, `camerata count` and
/// the pre-start check. The types are listed in `camerata-server`'s `onboard::files`.
pub const NOT_INSPECTED_TYPE_LABEL: &str = "this file type is not inspected yet";
/// [`NOT_INSPECTED_TYPE_LABEL`] after a count in a list ("2 of a file type not inspected yet").
pub const NOT_INSPECTED_TYPE_IN_A_LIST: &str = "of a file type not inspected yet";
/// The reason for a file of a type not inspected yet that the engine still opens to read its
/// declared runtime or package versions (a project file, a `Gemfile`): never plainly "not read".
pub const NOT_INSPECTED_VERSIONS_LABEL: &str = "this file type is not inspected yet; only its \
     declared runtime and package versions are checked";
/// [`NOT_INSPECTED_VERSIONS_LABEL`] after a count in a list.
pub const NOT_INSPECTED_VERSIONS_IN_A_LIST: &str =
    "of a file type not inspected yet, only its declared runtime and package versions checked";

/// The reason a smart contract file (Solidity, Vyper, Move, Cairo) is not read (#855, #856), as
/// Coverage, `camerata count` and the pre-start check state it: never read, billed or searched for
/// secrets, because smart contract auditing is outside this inspection.
pub const SMART_CONTRACT_LABEL: &str = "Smart contract code (outside this inspection)";
/// [`SMART_CONTRACT_LABEL`] after a count in a list ("1 of smart contract code ...").
pub const SMART_CONTRACT_IN_A_LIST: &str = "of smart contract code (outside this inspection)";
/// The reason a file of a type nothing reads or lists is not read (#855). Coverage and the
/// pre-start check also name each type with its count ("File type not recognized (.zzz, 2
/// files)").
pub const UNRECOGNIZED_TYPE_LABEL: &str = "File type not recognized";
/// [`UNRECOGNIZED_TYPE_LABEL`] after a count in a list ("3 of a file type not recognized").
pub const UNRECOGNIZED_TYPE_IN_A_LIST: &str = "of a file type not recognized";
/// The reason an image, a font or another binary file is not read (#861), as Coverage, `camerata
/// count` and the pre-start check state it. Its own group, so "File type not recognized" is left
/// for types nobody has listed. Each type is named with its count ("Images, fonts and other binary
/// files (not code) (.png, 2 files)").
pub const BINARY_FILE_LABEL: &str = "Images, fonts and other binary files (not code)";
/// [`BINARY_FILE_LABEL`] after a count in a list ("2 of images, fonts and other binary files (not
/// code)").
pub const BINARY_FILE_IN_A_LIST: &str = "of images, fonts and other binary files (not code)";
/// The reason compiled code or a packaged build (`.dll`, `.class`, `.jar`, `.wasm` and the rest)
/// is not read (#996), as Coverage, `camerata count` and the pre-start check state it. They are
/// code, so never under [`BINARY_FILE_LABEL`]; their source is not in the repository as text, so
/// they are not read. Each type is named with its count ("Compiled code and packaged builds (not
/// source code) (.dll, 2 files)").
pub const COMPILED_BUILD_LABEL: &str = "Compiled code and packaged builds (not source code)";
/// [`COMPILED_BUILD_LABEL`] after a count in a list ("2 of compiled code and packaged builds (not
/// source code)").
pub const COMPILED_BUILD_IN_A_LIST: &str = "of compiled code and packaged builds (not source code)";

#[cfg(test)]
mod tests {
    use super::*;

    /// req A5.6: the five kinds serialize to the documented flat, internally-tagged wire
    /// shape — one `"kind"` discriminator plus the payload fields as siblings, nothing
    /// nested, nothing prose-encoded.
    #[test]
    fn req_a5_6_kind_serializes_internally_tagged_with_flat_payload() {
        let k = FindingKind::Deviation(DeviationKind {
            deviating_sites: 2,
            assessed_sites: Some(47),
            convention_option_id: Some("versioned".to_string()),
            convention_label: "URI-versioned endpoints".to_string(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        });
        let v = serde_json::to_value(&k).unwrap();
        assert_eq!(v["kind"], "deviation");
        assert_eq!(v["deviating_sites"], 2);
        assert_eq!(v["assessed_sites"], 47);
        assert_eq!(v["convention_option_id"], "versioned");
        assert_eq!(v["convention_label"], "URI-versioned endpoints");

        let d = serde_json::to_value(FindingKind::Defect).unwrap();
        assert_eq!(d["kind"], "defect");

        let na = serde_json::to_value(FindingKind::NotAssessed(NotAssessedKind {
            reason: NotAssessedReason::NoFilesMatched,
            reason_detail: "no .tsx files in scan scope".to_string(),
        }))
        .unwrap();
        assert_eq!(na["kind"], "not_assessed");
        assert_eq!(na["reason"], "no_files_matched");
    }

    /// req A5.6: a Deviation row alone carries numerator, denominator, and the observed
    /// majority convention — round-tripped losslessly, so the owner's canonical sentence
    /// ("all but 2 of your 47 endpoints…") is renderable from structured fields only.
    #[test]
    fn req_a5_6_deviation_round_trips_numerator_denominator_and_convention() {
        let k = FindingKind::Deviation(DeviationKind {
            deviating_sites: 2,
            assessed_sites: Some(47),
            convention_option_id: Some("versioned".to_string()),
            convention_label: "URI-versioned endpoints".to_string(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        });
        let json = serde_json::to_string(&k).unwrap();
        let back: FindingKind = serde_json::from_str(&json).unwrap();
        assert_eq!(back, k);
        // An honest unknown denominator stays None rather than becoming 0/fabricated.
        let unknown = FindingKind::Deviation(DeviationKind {
            deviating_sites: 3,
            assessed_sites: None,
            convention_option_id: None,
            convention_label: "observed majority".to_string(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        });
        let back2: FindingKind =
            serde_json::from_str(&serde_json::to_string(&unknown).unwrap()).unwrap();
        assert_eq!(back2, unknown);
    }

    /// req A5.6 backfill rule: an absent kind is surfaced as its own explicit
    /// `"unspecified"` tag — NEVER silently rendered as `"defect"`.
    #[test]
    fn req_a5_6_absent_kind_tags_unspecified_never_defect() {
        assert_eq!(FindingKind::tag_or_unspecified(None), "unspecified");
        assert_ne!(FindingKind::tag_or_unspecified(None), "defect");
        assert_eq!(
            FindingKind::tag_or_unspecified(Some(&FindingKind::Defect)),
            "defect"
        );
    }

    /// req A5.3 / A5.5: the informational classification is a property of the KIND itself
    /// (structured), not of severity strings or prose.
    #[test]
    fn req_a5_6_informational_split_is_structural() {
        assert!(!FindingKind::Defect.is_informational());
        assert!(!FindingKind::Deviation(DeviationKind {
            deviating_sites: 1,
            assessed_sites: None,
            convention_option_id: None,
            convention_label: String::new(),
            standard_source: None,
            differs_from_default: None,
            following_sites: None,
        })
        .is_informational());
        assert!(FindingKind::ConventionObserved(ConventionObservedKind {
            convention_option_id: "a".to_string(),
            convention_label: "A".to_string(),
            standard_source: None,
            differs_from_default: None,
            other_places: 0,
            open_places: 0,
            checked_places: None,
        })
        .is_informational());
        assert!(FindingKind::NoConvention(NoConventionKind {
            observed_options: vec![],
            left_to_client: false,
        })
        .is_informational());
        assert!(FindingKind::NotAssessed(NotAssessedKind {
            reason: NotAssessedReason::PassFailed,
            reason_detail: String::new(),
        })
        .is_informational());
    }

    /// req A5.6 back-compat contract: the owning-row pattern is
    /// `#[serde(default, flatten)] kind: Option<FindingKind>`. This test pins the three
    /// serde behaviors `camerata_server::onboard::Finding` depends on: (1) legacy JSON with
    /// NO `kind` key deserializes to `None` (old persisted reports still load); (2) a
    /// present kind round-trips losslessly through the flattened shape next to the row's
    /// own fields; (3) `None` serializes to no `kind` key at all.
    #[test]
    fn req_a5_6_option_kind_flattens_and_legacy_rows_deserialize_as_none() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Row {
            severity: String,
            detail: String,
            line: usize,
            #[serde(default, flatten)]
            kind: Option<FindingKind>,
        }
        // (1) legacy row: no kind key anywhere.
        let legacy: Row =
            serde_json::from_str(r#"{"severity":"high","detail":"d","line":3}"#).unwrap();
        assert_eq!(legacy.kind, None);
        // (2) full round-trip with a payload-carrying variant, next to real row fields.
        let row = Row {
            severity: "medium".to_string(),
            detail: "2 deviating endpoints".to_string(),
            line: 42,
            kind: Some(FindingKind::Deviation(DeviationKind {
                deviating_sites: 2,
                assessed_sites: Some(47),
                convention_option_id: Some("versioned".to_string()),
                convention_label: "URI-versioned endpoints".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            })),
        };
        let v = serde_json::to_value(&row).unwrap();
        assert_eq!(
            v["kind"], "deviation",
            "flat discriminator on the row itself"
        );
        assert_eq!(v["deviating_sites"], 2);
        assert_eq!(
            v["detail"], "2 deviating endpoints",
            "row's own field untouched"
        );
        let back: Row = serde_json::from_value(v).unwrap();
        assert_eq!(back, row);
        // (2b) a legacy row with a STRAY unknown key and no `kind` tag: the flatten
        // remainder is non-empty, which is the one shape where `Option<FindingKind>` could
        // plausibly error instead of yielding None — pinned here so the behavior is a
        // conscious contract, not an accident. (Load paths that deserialize persisted
        // reports are fail-soft `.ok()` readers, but the contract still matters.)
        let stray: Result<Row, _> =
            serde_json::from_str(r#"{"severity":"high","detail":"d","line":3,"bogus":true}"#);
        match stray {
            Ok(row) => assert_eq!(row.kind, None, "stray keys must not conjure a kind"),
            Err(e) => panic!(
                "a legacy row with an unknown sibling key must still deserialize (kind=None), \
                 got: {e}"
            ),
        }
        // (3) None emits no kind key.
        let none_row = Row {
            severity: "low".to_string(),
            detail: String::new(),
            line: 0,
            kind: None,
        };
        let v = serde_json::to_value(&none_row).unwrap();
        assert!(v.get("kind").is_none());
    }

    /// req A5.6 export contract: `KindOnWire` keeps the `kind` key present on EVERY row —
    /// a known kind flattens as itself; an absent kind flattens as the explicit
    /// `"unspecified"` tag (never silently missing, never `"defect"`).
    #[test]
    fn req_a5_6_kind_on_wire_always_emits_a_kind_key() {
        #[derive(Serialize)]
        struct Row {
            severity: String,
            #[serde(flatten)]
            kind: KindOnWire,
        }
        let known = serde_json::to_value(Row {
            severity: "high".to_string(),
            kind: KindOnWire(Some(FindingKind::Deviation(DeviationKind {
                deviating_sites: 2,
                assessed_sites: Some(47),
                convention_option_id: Some("versioned".to_string()),
                convention_label: "URI-versioned endpoints".to_string(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }))),
        })
        .unwrap();
        assert_eq!(known["kind"], "deviation");
        assert_eq!(known["deviating_sites"], 2);

        let legacy = serde_json::to_value(Row {
            severity: "high".to_string(),
            kind: KindOnWire(None),
        })
        .unwrap();
        assert_eq!(
            legacy["kind"], "unspecified",
            "absent kind must be explicit on the wire"
        );
        assert_ne!(legacy["kind"], "defect");
    }

    /// The tags are the serde discriminators — `tag()` can never drift from the wire.
    #[test]
    fn req_a5_6_tag_matches_serde_discriminator_for_every_variant() {
        for k in [
            FindingKind::Defect,
            FindingKind::Deviation(DeviationKind {
                deviating_sites: 1,
                assessed_sites: None,
                convention_option_id: None,
                convention_label: String::new(),
                standard_source: None,
                differs_from_default: None,
                following_sites: None,
            }),
            FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: "x".to_string(),
                convention_label: "X".to_string(),
                standard_source: None,
                differs_from_default: None,
                other_places: 0,
                open_places: 0,
                checked_places: None,
            }),
            FindingKind::NoConvention(NoConventionKind {
                observed_options: vec![ObservedOptionUsage {
                    option_id: "x".to_string(),
                    label: "X".to_string(),
                    sites: Some(3),
                }],
                left_to_client: false,
            }),
            FindingKind::NotAssessed(NotAssessedKind {
                reason: NotAssessedReason::ToolFailed,
                reason_detail: "eslint exited 2".to_string(),
            }),
        ] {
            let v = serde_json::to_value(&k).unwrap();
            assert_eq!(v["kind"], k.tag());
            let back: FindingKind = serde_json::from_value(v).unwrap();
            assert_eq!(back, k);
        }
    }

    /// Convention model design section 4 (step 1): a report saved before the model existed has
    /// no standard fields on its kinds, and every new field reads as its default.
    #[test]
    fn convention_model_old_kind_json_reads_with_defaults() {
        let dev: FindingKind = serde_json::from_str(
            r#"{"kind":"deviation","deviating_sites":2,"assessed_sites":5,
                "convention_option_id":"a","convention_label":"A"}"#,
        )
        .unwrap();
        match dev {
            FindingKind::Deviation(d) => {
                assert_eq!(d.standard_source, None);
                assert_eq!(d.differs_from_default, None);
            }
            other => panic!("expected deviation, got {other:?}"),
        }
        let none: FindingKind =
            serde_json::from_str(r#"{"kind":"no_convention","observed_options":[]}"#).unwrap();
        match none {
            FindingKind::NoConvention(n) => assert!(!n.left_to_client),
            other => panic!("expected no_convention, got {other:?}"),
        }
    }

    /// Convention model design section 4: a `RuleConvention` round-trips with places,
    /// finder rows and the resolved standard, and a record with only its identity reads
    /// with every other field defaulted (an upgraded old report).
    #[test]
    fn convention_model_rule_convention_round_trips_and_defaults() {
        let rc = RuleConvention {
            repo: "r".into(),
            rule_id: "ARCH-X-1".into(),
            default_option_id: Some("par".into()),
            judged_option_id: Some("par".into()),
            observed_option_id: Some("seq".into()),
            assessed_places: Some(5),
            places_recorded: true,
            options: vec![OptionCensus {
                option_id: "seq".into(),
                label: "Sequential".into(),
                violates: false,
                count: Some(4),
                places: vec![CensusPlace {
                    path: "a.ts".into(),
                    line: 3,
                    text: "await x".into(),
                    checked: true,
                    status: PlaceStatus::Conforms,
                }],
            }],
            standard: StandardState {
                option_id: Some("seq".into()),
                source: StandardSource::Observed,
                left_to_client: false,
                ruling_id: None,
                differs_from_default: Some("Parallel".into()),
                proposal: None,
                departing_places: 0,
                conforming_places: 4,
            },
            finder_rows: vec![FinderRowRef {
                site_key: "k".into(),
                path: "b.ts".into(),
                line: 9,
                note: "n".into(),
                keyed_rule_id: "ARCH-X-1".into(),
                option_id: Some("seq".into()),
                option_basis: OptionBasis::OnlyOther,
                status: PlaceStatus::Conforms,
            }],
            ..RuleConvention::default()
        };
        let v = serde_json::to_value(&rc).unwrap();
        assert_eq!(v["standard"]["source"], "observed");
        assert_eq!(v["finder_rows"][0]["option_basis"], "only_other");
        assert_eq!(v["options"][0]["places"][0]["status"], "conforms");
        let back: RuleConvention = serde_json::from_value(v).unwrap();
        assert_eq!(back, rc);
        let bare: RuleConvention = serde_json::from_str(r#"{"repo":"r","rule_id":"R"}"#).unwrap();
        assert!(!bare.places_recorded);
        assert_eq!(bare.assessed_places, None);
        assert_eq!(bare.standard.source, StandardSource::None);
        assert!(bare.options.is_empty());
        let p = Proposal {
            option_id: "git-ref".into(),
            basis: ProposalBasis::EarlierChoice,
        };
        assert_eq!(serde_json::to_value(&p).unwrap()["basis"], "earlier_choice");
    }
}

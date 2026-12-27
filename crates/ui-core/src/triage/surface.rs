use super::*;

/// Which of the curator workbench's four kind surfaces a finding row belongs on
/// (the pass-2 curator UI design notes §1-§2).
///
/// The split is NOT a UI taste: it is the data model's own
/// [`FindingKind::is_informational`](camerata_api_types::audit::FindingKind::is_informational)
/// boundary. The two ACCUSING kinds share one decision shape (is this real, do we act) and so
/// share one burn-down Queue; each informational kind asserts nothing is wrong, has no site to
/// dispose and no severity worth showing, and gets its own list.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum KindSurface {
    /// `Defect` + `Deviation` + every kind-less (`unspecified`) row — the triage Queue.
    Queue,
    /// `ConventionObserved` — the codebase already follows a convention, no departure.
    Conventions,
    /// `NoConvention` — the codebase is inconsistent with no clear majority (one row per rule).
    NoConvention,
    /// `NotAssessed` — the rule was armed but could not be evaluated. An honesty row.
    NotAssessed,
}

impl KindSurface {
    /// The switcher's tab label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Queue => "Queue",
            Self::Conventions => "Conventions",
            Self::NoConvention => "No convention",
            Self::NotAssessed => "Not assessed",
        }
    }

    /// The four surfaces in switcher order (Queue is primary and always first).
    pub fn all() -> [KindSurface; 4] {
        [
            Self::Queue,
            Self::Conventions,
            Self::NoConvention,
            Self::NotAssessed,
        ]
    }
}

/// The surface this row belongs on. Total and structural — it reads the row's own
/// [`FindingKind`](camerata_api_types::audit::FindingKind) and nothing else.
///
/// A kind-less row routes to the Queue DELIBERATELY. It is an alarm (an unmapped emission
/// path), and the Queue is the surface the curator actually looks at; hiding it in an
/// informational list would be exactly the silent bucket the taxonomy's backfill rule
/// forbids. It is flagged there, never silently counted as a `Defect` — see
/// [`is_unspecified_kind`] and [`unspecified_kind_count`].
pub fn kind_surface(f: &FindingView) -> KindSurface {
    surface_of_kind(f.kind.as_ref())
}

/// The surface a row of this kind belongs on, for the rows that are not a [`FindingView`] (the
/// one table's).
pub fn surface_of_kind(kind: Option<&camerata_api_types::audit::FindingKind>) -> KindSurface {
    use camerata_api_types::audit::FindingKind;
    match kind {
        Some(FindingKind::ConventionObserved(_)) => KindSurface::Conventions,
        Some(FindingKind::NoConvention(_)) => KindSurface::NoConvention,
        Some(FindingKind::NotAssessed(_)) => KindSurface::NotAssessed,
        // Defect, Deviation, and the kind-less alarm row all accuse (or need looking at) and
        // all share the dispose-this-row decision shape.
        Some(FindingKind::Defect) | Some(FindingKind::Deviation(_)) | None => KindSurface::Queue,
    }
}

/// The row's kind as its stable wire tag — the kind's own serde discriminator, or
/// `"unspecified"` when the producer never assigned one. Delegates to the api-types helper so
/// the badge text can never drift from the wire.
pub fn kind_tag(f: &FindingView) -> &'static str {
    camerata_api_types::audit::FindingKind::tag_or_unspecified(f.kind.as_ref())
}

/// True when this row reached the UI with NO kind — an unmapped emission path. The curator
/// surface must make this impossible to miss, never fold it into `Defect`.
pub fn is_unspecified_kind(f: &FindingView) -> bool {
    f.kind.is_none()
}

/// How many rows reached the UI with no kind. Drives the Queue tab's red alarm chip.
pub fn unspecified_kind_count(findings: &[FindingView]) -> usize {
    findings.iter().filter(|f| is_unspecified_kind(f)).count()
}

/// Every row routed to `surface`, in input order (the caller sorts).
pub fn findings_on_surface(findings: &[FindingView], surface: KindSurface) -> Vec<FindingView> {
    findings
        .iter()
        .filter(|f| kind_surface(f) == surface)
        .cloned()
        .collect()
}

/// Per-surface row counts for the kind switcher, in [`KindSurface::all`] order.
pub fn surface_counts(findings: &[FindingView]) -> [(KindSurface, usize); 4] {
    let mut out = KindSurface::all().map(|s| (s, 0usize));
    for f in findings {
        let s = kind_surface(f);
        for slot in out.iter_mut() {
            if slot.0 == s {
                slot.1 += 1;
            }
        }
    }
    out
}

/// THE ONE-RULE-ONE-SURFACE INVARIANT (design §8).
///
/// The pipeline guarantees a rule emits deviations OR a convention row OR one no-convention
/// row OR a not-assessed row — never two of those in the same scan. The UI's job is to ASSERT
/// that, not to defend against it: a rule on two surfaces is a pipeline bug, and the honest
/// response is to surface it loudly rather than to pick a winner and hide the conflict.
///
/// Returns `(rule_id, surfaces)` for every offending rule, sorted, so a caller can render the
/// violation verbatim. Empty is the healthy case.
///
/// Scoped per `(repo, rule_id)`, NOT per rule id alone. In a multi-repo scan one repo can
/// honestly follow a convention while another deviates from it — that is two different
/// assessments of two different codebases, not a conflict. Keying on the rule id alone would
/// make a legitimate multi-repo scan ring the alarm permanently, which would train the curator
/// to ignore it.
pub fn rules_on_multiple_surfaces(
    findings: &[FindingView],
) -> Vec<((String, String), Vec<KindSurface>)> {
    let mut seen: std::collections::BTreeMap<
        (String, String),
        std::collections::BTreeSet<KindSurface>,
    > = std::collections::BTreeMap::new();
    for f in findings {
        seen.entry((f.repo.clone(), f.rule_id.clone()))
            .or_default()
            .insert(kind_surface(f));
    }
    seen.into_iter()
        .filter(|(_, surfaces)| surfaces.len() > 1)
        .map(|(k, surfaces)| (k, surfaces.into_iter().collect()))
        .collect()
}

/// What a rule on more than one tab means for the numbers, for the person reading the result, and
/// whose fault it is. [`surface_counts`] puts each row on exactly one tab, so a number of results
/// is right; only rules, not results, would be counted twice.
pub const SURFACE_CONFLICT_MEANING: &str = "Every result is counted once, on the tab that lists it, so the numbers of results are right. Only a count of rules, added up over the tabs, would count such a rule more than once. Read what each tab says about the rule together. This is a fault of Camerata, not of the code it inspected, and it is worth reporting.";

/// What the button beside `conflicts` copies: the fault in one sentence, then each rule with its
/// tabs, for a report of the fault. No repository is named: the report goes to the makers of the
/// app, and the code belongs to a client.
pub fn surface_conflict_report(conflicts: &[((String, String), Vec<KindSurface>)]) -> String {
    let mut lines =
        vec!["Fault of Camerata: results of one rule are listed on more than one tab.".to_string()];
    for ((_, rule_id), surfaces) in conflicts {
        let names: Vec<&str> = surfaces.iter().map(|s| s.label()).collect();
        let line = format!("{rule_id}: {}", names.join(", "));
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// THE RULE HUB (design §8): everything this scan knows about ONE rule, in one place.
///
/// > Rule -> everything about that rule. This is THE join, and it gets the investment.
///
/// The design is explicit that the alternative — point-to-point cross-links between every pair
/// of surfaces — is n-squared noise. So this is the only join built, and it is built once: a
/// pure derivation over the scan's own rows, with no second source and no second ranking.
///
/// ## What it refuses to say
///
/// Two refusals are load-bearing, and both are the design's own words:
///
/// * **Conforming sites are not in the data, only counts.** [`ConformingSites`] is two
///   integers; there is no list, no link, and no field that could grow into one.
/// * **A rule appears in exactly one kind surface per scan.** When it does not, that is a
///   pipeline bug to surface rather than to resolve, so [`RuleHubView::conflict_surfaces`]
///   carries [`rules_on_multiple_surfaces`]'s own verdict verbatim instead of this function
///   re-deciding which surface "really" owns the rule.
#[derive(Clone, PartialEq, Debug)]
pub struct RuleHubView {
    /// `owner/repo` this hub is scoped to.
    pub repo: String,
    pub rule_id: String,
    /// The ONE kind surface this rule's rows reached — and, when the invariant is violated,
    /// the surface of the rule's FIRST row rather than a winner picked by this function.
    pub surface: KindSurface,
    /// The wire tag of the first row's kind, from [`kind_tag`] — never re-derived.
    pub kind_tag: &'static str,
    /// The kind outcome as one sentence. For a deviation this is
    /// [`DeviationHeadline::sentence`] verbatim, the same words the group header carries.
    pub outcome: String,
    /// How many ROWS this rule has in this scan, within this repo.
    pub row_count: usize,
    /// How many SITES those rows touch — [`site_count`] summed, so an absorbed merge site is
    /// counted once as a site and never as an extra row (design §6's conservation rule).
    pub site_count: usize,
    /// The observed convention's authored label, for the two kinds that carry one.
    pub convention_label: Option<String>,
    /// The alternative option the audit evaluated this rule against, when it is multi-option.
    /// Relocated here from the standalone rule alternatives panel (now the Rule options view) (design §9.1).
    pub evaluated_option_id: Option<String>,
    /// Counts only. See [`ConformingSites`].
    pub conforming: Option<ConformingSites>,
    /// Empty in the healthy case. See [`rules_on_multiple_surfaces`].
    pub conflict_surfaces: Vec<KindSurface>,
    /// Where "take me to this rule" goes: the Queue (filtered to the rule) or the panel that
    /// holds it. Exactly one destination, because the rule has exactly one surface.
    pub jump: KindSurface,
    /// The convention record of this rule with options, when the scan has one (convention model
    /// design, section 8). A rule with a record has a hub even with no rows.
    pub convention: Option<camerata_api_types::audit::RuleConvention>,
}

/// Build the hub for one `(repo, rule_id)` out of the scan's rows.
///
/// Scoped per `(repo, rule_id)` — the SAME key [`rules_on_multiple_surfaces`] uses — because
/// in a multi-repo scan one repo can honestly follow a convention while another deviates from
/// it, and merging those two assessments into one "this rule in this scan" strip would state a
/// contradiction as a fact.
///
/// `None` when the rule has no rows in that repo: the hub describes what a scan FOUND, and a
/// rule it never touched has nothing to describe. (That is also why there is no "0 findings"
/// hub — an empty strip is a dead affordance.)
pub fn rule_hub(findings: &[FindingView], repo: &str, rule_id: &str) -> Option<RuleHubView> {
    rule_hub_with_conventions(findings, &[], repo, rule_id)
}

/// [`rule_hub`] with the scan's convention records: the hub carries the record of the rule, and
/// a rule that has a record has a hub even with no rows (its places, standard and controls are
/// worth showing on their own).
pub fn rule_hub_with_conventions(
    findings: &[FindingView],
    conventions: &[camerata_api_types::audit::RuleConvention],
    repo: &str,
    rule_id: &str,
) -> Option<RuleHubView> {
    use camerata_api_types::audit::FindingKind;
    let convention = conventions
        .iter()
        .find(|c| c.repo == repo && c.rule_id == rule_id)
        .cloned();
    let rows: Vec<&FindingView> = findings
        .iter()
        .filter(|f| f.repo == repo && f.rule_id == rule_id)
        .collect();
    let Some(first) = rows.first().copied() else {
        let c = convention?;
        return Some(RuleHubView {
            repo: repo.to_string(),
            rule_id: rule_id.to_string(),
            surface: KindSurface::Conventions,
            kind_tag: "convention_observed",
            outcome: crate::convention_view::engine_line(&c),
            row_count: 0,
            site_count: 0,
            convention_label: None,
            evaluated_option_id: None,
            conforming: None,
            conflict_surfaces: Vec::new(),
            jump: KindSurface::Conventions,
            convention: Some(c),
        });
    };
    let surface = kind_surface(first);
    let conflict_surfaces = rules_on_multiple_surfaces(findings)
        .into_iter()
        .find(|((r, rid), _)| r == repo && rid == rule_id)
        .map(|(_, surfaces)| surfaces)
        .unwrap_or_default();
    let headline = deviation_headline(first);
    let convention_label = match &first.kind {
        Some(FindingKind::Deviation(d)) => Some(d.convention_label.clone()),
        Some(FindingKind::ConventionObserved(c)) => Some(c.convention_label.clone()),
        _ => None,
    }
    .filter(|l| !l.is_empty());
    let row_count = rows.len();
    let site_count: usize = rows.iter().copied().map(site_count).sum();
    let outcome = match &first.kind {
        // The deviation sentence, verbatim. Not a second phrasing of the same numbers: the
        // curator reads this strip right after reading the group header, and two wordings of
        // one claim is how a reader starts wondering which one is the real number.
        Some(FindingKind::Deviation(_)) => headline
            .as_ref()
            .map(DeviationHeadline::sentence)
            .unwrap_or_default(),
        Some(FindingKind::Defect) => {
            if site_count == row_count {
                format!("{row_count} defect row(s)")
            } else {
                // Named separately because the difference is C5's whole point: a three-site
                // defect that exports as one row is exactly the shape that lost two sites.
                format!("{row_count} defect row(s) across {site_count} site(s)")
            }
        }
        Some(FindingKind::ConventionObserved(c)) if c.other_places + c.open_places == 0 => format!(
            "Convention observed with zero violations: \"{}\"",
            c.convention_label
        ),
        Some(FindingKind::ConventionObserved(c)) => format!(
            "Convention observed, {}: \"{}\"",
            crate::adopt::beside_the_convention(c.other_places, c.open_places),
            c.convention_label
        ),
        Some(FindingKind::NoConvention(n)) => format!(
            "No convention \u{2014} the codebase is split across {} observed option(s)",
            n.observed_options.len()
        ),
        Some(FindingKind::NotAssessed(na)) => format!(
            "Not assessed \u{2014} {}{}",
            na.reason.heading(),
            if na.reason_detail.is_empty() {
                String::new()
            } else {
                format!(": {}", na.reason_detail)
            }
        ),
        // The ALARM. Deliberately does not use the word "defect": an unmapped emission path is
        // a pipeline bug, and describing it as the kind it most resembles is precisely the
        // silent backfill the taxonomy's own rule forbids.
        None => format!(
            "UNSPECIFIED \u{2014} {row_count} row(s) reached the UI with no kind. An unmapped \
             emission path upstream, not a finding class."
        ),
    };
    Some(RuleHubView {
        repo: repo.to_string(),
        rule_id: rule_id.to_string(),
        surface,
        kind_tag: kind_tag(first),
        outcome,
        row_count,
        site_count,
        convention_label,
        evaluated_option_id: rows
            .iter()
            .find_map(|f| f.evaluated_option_id.clone())
            .filter(|o| !o.is_empty()),
        conforming: headline.as_ref().and_then(DeviationHeadline::conforming),
        conflict_surfaces,
        jump: surface,
        convention,
    })
}

/// THE DEVIATION SENTENCE, as structured values (design §2/§4, Pass 2 step 2).
///
/// A `Deviation` row carries its whole claim as fields — numerator, denominator, convention
/// label — specifically so a renderer never has to recover any of it from English. This struct
/// is those three values lifted off one row, plus [`DeviationHeadline::sentence`], the single
/// place the words are chosen.
///
/// Why one row suffices: `DeviationKind`'s own doc says the counts are GROUP-level (per rule,
/// across the whole scan) and are "repeated verbatim on every deviating row for that rule", so
/// no join and no aggregation is needed to state the group's claim.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DeviationHeadline {
    /// NUMERATOR: sites that deviate, verbatim from `DeviationKind::deviating_sites`.
    pub deviating_sites: usize,
    /// DENOMINATOR: sites the rule's decision applies to, verbatim from
    /// `DeviationKind::assessed_sites`. `None` = the producer could not count honestly.
    pub assessed_sites: Option<usize>,
    /// The convention's human label, verbatim from `DeviationKind::convention_label` (authored
    /// corpus text). May be empty when the producer established a majority outside the
    /// authored option set.
    pub convention_label: String,
}

impl DeviationHeadline {
    /// Whether a denominator may be PRINTED.
    ///
    /// `None` is the field's own "could not count honestly" signal. `Some(0)` is a producer
    /// contradiction (a rule whose decision applies to nothing cannot have deviating sites),
    /// and "2 of 0" is not a sentence worth putting in front of a curator — so both render the
    /// numerator alone. This is deliberately the SAME rule [`deviation_ratio_ppm`] already
    /// applies when it declines to place such a row in the cheapness ordering; two different
    /// answers to "is this denominator usable" would be a drift waiting to happen.
    fn printable_denominator(&self) -> Option<usize> {
        self.assessed_sites.filter(|m| *m > 0)
    }

    /// The canonical sentence, assembled from the fields above and NOTHING else.
    ///
    /// Three shapes, one per honesty case:
    ///
    /// * denominator known — `2 of 47 sites deviate from "URI-versioned endpoints"`
    /// * denominator absent — `3 sites deviate from "URI-versioned endpoints"`, the numerator
    ///   alone. Never a fabricated total, never a printed zero: the field's doc is explicit
    ///   that `None` means the producer could not count, and inventing 47 or printing 0 would
    ///   both be the UI asserting something no producer said. The workbook's "not counted"
    ///   renders the same refusal.
    /// * convention unnamed — `… deviate from the observed convention`. `convention_label` is
    ///   authored corpus text; when the producer established a majority outside the authored
    ///   option set it arrives empty, and `deviate from ""` would read as a bug. Naming the
    ///   thing generically states exactly what is known (a convention was observed) without
    ///   inventing a name for it.
    ///
    /// The word is **sites**, not "endpoints": the design's worked example happened to be API
    /// endpoints, but the fields count sites and the module doc in `audit.rs` states the
    /// contract as "N of M sites deviate from <convention>". Printing a domain noun the data
    /// does not carry would be the smallest possible version of the prose-invention this whole
    /// taxonomy exists to end.
    pub fn sentence(&self) -> String {
        let n = self.deviating_sites;
        let subject = match self.printable_denominator() {
            // "1 of 47 sites deviates" — the verb agrees with the one, not with the forty-seven.
            Some(m) if n == 1 => format!("1 of {m} sites deviates"),
            Some(m) => format!("{n} of {m} sites deviate"),
            None if n == 1 => "1 site deviates".to_string(),
            None => format!("{n} sites deviate"),
        };
        if self.convention_label.is_empty() {
            format!("{subject} from the observed convention")
        } else {
            format!("{subject} from \"{}\"", self.convention_label)
        }
    }

    /// How many sites CONFORM, when the denominator is printable.
    ///
    /// This is a subtraction over two authored numbers and nothing more. It exists so the rule
    /// hub can state "45 of 47 conform" without re-deriving the denominator rule: the guard is
    /// [`DeviationHeadline::printable_denominator`], the same one [`DeviationHeadline::sentence`]
    /// uses, so the hub and the group header can never disagree about whether a denominator is
    /// usable.
    ///
    /// `None` when the producer could not count (design §4's "never a fabricated denominator")
    /// and also when the numerator EXCEEDS the denominator — that is a producer contradiction,
    /// and an underflowed "conforming" count would be a fabricated number wearing arithmetic's
    /// authority.
    ///
    /// What this deliberately does NOT do is make the conforming sites reachable. Design §8:
    /// "conforming sites are not in the data (only counts), so there is no 'show me the 45
    /// conforming endpoints' link to offer. Do not fabricate one." This returns two integers.
    pub fn conforming(&self) -> Option<ConformingSites> {
        let assessed = self.printable_denominator()?;
        let conforming = assessed.checked_sub(self.deviating_sites)?;
        Some(ConformingSites {
            conforming,
            assessed,
        })
    }
}

/// How many sites of a deviation's assessed total conform, as COUNTS ONLY.
///
/// A deliberately inert pair of integers. The conforming sites themselves are not in the scan
/// data — the pipeline reports the deviating sites and a total, never the conforming set — so
/// this type carries no identifiers, no locations and no handle of any kind. Design §8 names
/// fabricating one as the thing not to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ConformingSites {
    /// `assessed - deviating`.
    pub conforming: usize,
    /// The producer's own denominator.
    pub assessed: usize,
}

/// This row's deviation headline, or `None` for every other kind.
///
/// Reads [`FindingKind::Deviation`](camerata_api_types::audit::FindingKind::Deviation)'s
/// payload fields directly. There is no prose path here and there must never be one.
pub fn deviation_headline(f: &FindingView) -> Option<DeviationHeadline> {
    use camerata_api_types::audit::FindingKind;
    match &f.kind {
        Some(FindingKind::Deviation(d)) => Some(DeviationHeadline {
            deviating_sites: d.deviating_sites,
            assessed_sites: d.assessed_sites,
            convention_label: d.convention_label.clone(),
        }),
        _ => None,
    }
}

/// Separator between the rule id and its sentence on a group header. A middle dot, matching
/// the design's own sketch — and deliberately not a dash of any width.
pub const RULE_GROUP_SEPARATOR: &str = " \u{b7} ";

/// THE GROUP-HEADER LINE for a row: the rule id, plus the deviation sentence when the row is a
/// deviation.
///
/// This is the value the Queue table GROUPS BY, which is what puts the sentence on the header
/// without a parallel rendering mechanism: chorale builds each group header's label from the
/// group-by column's cell value, so making the cell value the full header line makes chorale
/// render it — surviving collapse, manual re-sorts and group reordering for free, because they
/// are all chorale's own machinery operating on its own view.
///
/// Grouping is unaffected. The sentence's values are group-level and identical on every row of
/// a rule, so `rule_id` and `rule_id + sentence` partition the rows identically. If two rows of
/// one rule ever DID disagree, they would split into two visibly-contradictory headers rather
/// than one of the two numbers silently winning — which is the honest failure for a pipeline
/// invariant the UI is told to assert rather than defend against (design §8).
///
/// A defect (or kind-less) row yields the bare rule id, so defect headers stay plain — design
/// §4, and the data's own reason: a defect group is N independent accusations that merely share
/// a rule id, with no group-level claim to state.
pub fn rule_group_label(f: &FindingView) -> String {
    match deviation_headline(f) {
        Some(h) => format!("{}{RULE_GROUP_SEPARATOR}{}", f.rule_id, h.sentence()),
        None => f.rule_id.clone(),
    }
}

/// One deviation rule in the current view: its header line, and the rows a rule-level
/// bulk action would move.
///
/// `rows` is the group as it exists IN THIS VIEW (one triage table, after filtering), because
/// that is exactly the set a bulk button can honestly claim to act on.
#[derive(Clone, PartialEq)]
pub struct DeviationGroup {
    /// The group-by value — identical to [`rule_group_label`] of every row in `rows`, and
    /// therefore identical to the label chorale renders on the group header.
    pub label: String,
    /// The rule id, for the action's own label.
    pub rule_id: String,
    /// The structured claim (see [`DeviationHeadline`]).
    pub headline: DeviationHeadline,
    /// Every row of this group in this view, in view order.
    pub rows: Vec<FindingView>,
}

impl DeviationGroup {
    /// How many rows a bulk action on this group would dispose.
    ///
    /// NOT the same number as `headline.deviating_sites`, and the difference is real rather
    /// than a bug: the headline counts SITES across the whole scan (including sites absorbed
    /// into a merged row, and rows the curator has already moved to another triage table),
    /// while this counts the rows in front of him right now. The button is labelled with THIS
    /// number because it is what the click will actually touch.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }
}

/// The deviation rules in `findings`, in first-occurrence order.
///
/// Keyed on [`rule_group_label`] — the same key chorale partitions on — so a group here is
/// precisely a group there, with the same membership and the same count. Keying on the rule id
/// instead would silently merge two headers chorale shows separately.
///
/// `findings` is expected to be the already-filtered, already-ordered view (what
/// [`TriageModel::visible`] returns), so the groups come out in the order the table shows them.
pub fn deviation_groups(findings: &[FindingView]) -> Vec<DeviationGroup> {
    let mut order: Vec<String> = Vec::new();
    let mut by_label: HashMap<String, DeviationGroup> = HashMap::new();
    for f in findings {
        let Some(headline) = deviation_headline(f) else {
            continue;
        };
        let label = rule_group_label(f);
        let entry = by_label.entry(label.clone()).or_insert_with(|| {
            order.push(label.clone());
            DeviationGroup {
                label: label.clone(),
                rule_id: f.rule_id.clone(),
                headline,
                rows: Vec::new(),
            }
        });
        entry.rows.push(f.clone());
    }
    order
        .into_iter()
        .filter_map(|l| by_label.remove(&l))
        .collect()
}

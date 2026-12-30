//! One site row (review UI spec sections 5 and 8): the same row serves the tree, the queue, the
//! Engine Check card and the detail pane.

use camerata_api_types::decisions::{AppliedDecision, Decision, SeenMember};
use camerata_api_types::edits::{Edit, EditField};
use camerata_api_types::review::EscalationState;
use camerata_api_types::review_view::{
    BreadcrumbItem, CarriedByView, CarriedRuleView, DecisionView, DuplicateView, EditView,
    EscalationStatus, FlaggedByView, Marker, MergedIntoView, MovedFromView, NewSinceDecisionView,
    ReplacedDecisionView, SamePlaceView, SiteRow, Stage1View, Stage2View, StoppedDecisionView,
};

use super::ReviewComposer;
use crate::decisions::SiteStanding;
use crate::onboard::Finding;
use crate::report_export::overlay::{
    current_value, merged_target, PROVENANCE_CAPTURE, REVIEWER_EDITED_CAPTURE, REVIEWER_PROVENANCE,
};
use crate::review_tree::PlaceNode;

fn decision_view(d: &Decision) -> DecisionView {
    DecisionView {
        id: d.id.clone(),
        state: d.state.clone(),
        reason: d.reason.clone(),
        scope: d.scope.clone(),
        inherited_from: d.inherited_from.clone(),
        decided_by: d.decided_by.clone(),
        decided_at: d.decided_at.clone(),
        needed_me: d.needed_me,
        confirmed_by_client: d.confirmed_by_client.clone(),
        replaces: None,
    }
}

fn replaced_view(d: &Decision) -> ReplacedDecisionView {
    ReplacedDecisionView {
        id: d.id.clone(),
        state: d.state.clone(),
        reason: d.reason.clone(),
        decided_at: d.decided_at.clone(),
    }
}

/// Who found a row, as a person reads it after "found by", from its `provenance`.
fn found_by(provenance: &str) -> String {
    use crate::report_export::how_checked as h;
    match provenance.strip_prefix(h::TOOL_PREFIX) {
        // Our own code's rows for a person to judge carry its name; it is no outside tool.
        Some(crate::onboard::ARCH_PREVIEW_TOOL) => "a fixed check",
        Some(tool) => tool,
        None if provenance == h::DETERMINISTIC => "a fixed check",
        None if provenance == h::REVIEWER => "the reviewer",
        None => "the AI reviewer",
    }
    .to_string()
}

/// The package of a dependency row with its version, as a person says it (`lodash 4.17.20`). The
/// row's snippet is the coordinate `name@version`; a scoped name (`@acme/ui`) keeps its own `@`.
fn package_named(f: &Finding) -> Option<String> {
    if f.rule_id != crate::dep_audit::DEP_AUDIT_RULE_ID {
        return None;
    }
    let coordinate = f.snippet.trim();
    Some(match coordinate.rsplit_once('@') {
        Some((name, version)) if !name.is_empty() => format!("{name} {version}"),
        _ => coordinate.to_string(),
    })
}

impl<'a> ReviewComposer<'a> {
    /// The view of a live decision record, by id.
    pub(super) fn decision_by_id(&self, id: &str) -> Option<DecisionView> {
        self.record(id).map(decision_view)
    }

    /// The decision that applies to a site now, as the row shows it, with the earlier decision
    /// it replaced (#798) when that record is still in the file.
    pub(super) fn decision_of(&self, key: &str) -> Option<DecisionView> {
        let applied = self.index.standings.get(key)?.decision.as_ref()?;
        self.applied_view(applied)
    }

    /// The decision its group gave a site, when it does not count for the site any more, and why.
    pub(super) fn stopped_decision_of(&self, key: &str) -> Option<StoppedDecisionView> {
        let stopped = self.index.standings.get(key)?.stopped.as_ref()?;
        Some(StoppedDecisionView {
            decision: self.applied_view(&stopped.decision)?,
            why: stopped.why,
        })
    }

    fn applied_view(&self, applied: &AppliedDecision) -> Option<DecisionView> {
        let record = self.record(&applied.decision_id)?;
        let mut view = decision_view(record);
        view.replaces = record
            .replaces
            .as_deref()
            .and_then(|earlier| self.record(earlier))
            .map(replaced_view);
        Some(view)
    }

    /// What the screen shows of the row `key` as a member of its place: a decision on the place
    /// sends it back, and is refused when it is no longer so (#1215, #1713).
    fn shown_member(&self, key: &str) -> SeenMember {
        let standing = self.index.standings.get(key);
        let decision = standing.and_then(|s| s.in_force());
        let stale = standing.and_then(|s| s.stale.as_ref());
        SeenMember {
            key: key.to_string(),
            held: self.hold_of(key).is_some(),
            decision: decision.map_or(String::new(), |d| d.decision_id.clone()),
            stale: stale.map_or(String::new(), |d| d.decision_id.clone()),
            severity: self.row(key).map_or(String::new(), |f| f.severity.clone()),
        }
    }

    /// Category, rule and sub-group of `f`, as a breadcrumb of node ids and labels.
    pub(super) fn breadcrumb(&self, f: &Finding) -> Vec<BreadcrumbItem> {
        f.group_path
            .iter()
            .map(|id| BreadcrumbItem {
                id: id.clone(),
                label: self
                    .tree
                    .and_then(|t| self.index.node_at.get(id.as_str()).map(|i| &t.nodes[*i]))
                    .map_or_else(|| id.clone(), |n| n.label.clone()),
            })
            .collect()
    }

    /// Where `f` stands against the escalation line under the current settings.
    pub(super) fn escalation_status(&self, f: &Finding) -> EscalationStatus {
        match self.candidate(&f.site_key) {
            None => EscalationStatus::NotCandidate,
            Some(c) if !c.escalated => EscalationStatus::BelowLine {
                rank: c.global_rank,
            },
            Some(c) => match c.over_budget_reason {
                Some(reason) => EscalationStatus::OverBudget {
                    reason,
                    rank: c.global_rank,
                },
                None => EscalationStatus::Escalated {
                    reason: c.reason,
                    rank: c.global_rank,
                },
            },
        }
    }

    /// Stage 1's answer about `f`.
    pub(super) fn stage1_view(&self, f: &Finding) -> Stage1View {
        let record = crate::ai_audit::stage1_of(f);
        // Stage 1 said what the row said before a reviewer's severity edit replaced it.
        let severity = self
            .edits_of(&f.site_key)
            .find(|e| e.field == EditField::Severity && self.stale_edit(&e.id).is_none())
            .map_or_else(|| f.severity.clone(), |e| e.old.clone());
        Stage1View {
            severity,
            real: record
                .as_ref()
                .map(|r| r.real.as_str().to_string())
                .unwrap_or_default(),
            effort: f.effort.clone(),
            confidence: f.confidence.clone(),
            reason: record.map(|r| r.reason).unwrap_or_default(),
        }
    }

    /// What the group reviewer said about `f`, when it said anything.
    pub(super) fn stage2_view(&self, f: &Finding) -> Option<Stage2View> {
        let candidate = self.candidate(&f.site_key);
        if f.review.is_empty() && candidate.is_none() {
            return None;
        }
        let r = &f.review;
        Some(Stage2View {
            state: match candidate {
                None => EscalationState::NotACandidate,
                Some(c) => c.state(),
            },
            reason: candidate.map(|c| c.reason),
            why: candidate.map(|c| c.why.clone()).unwrap_or_default(),
            stage2_rank: candidate.map(|c| c.stage2_rank),
            global_rank: candidate.map(|c| c.global_rank),
            over_budget_reason: candidate.and_then(|c| c.over_budget_reason),
            outlier_reason: r.outlier_reason,
            outlier_why: r.outlier_why.clone(),
            subgroup_label: r.subgroup_label.clone(),
            subgroup_cause: r.subgroup_cause.clone(),
            disagreements: r.stage2_disagreement.clone(),
        })
    }

    fn edit_view(&self, e: &Edit, f: &Finding) -> EditView {
        let stale = self.stale_edit(&e.id);
        EditView {
            id: e.id.clone(),
            field: e.field,
            old: e.old.clone(),
            new: e.new.clone(),
            reason: e.reason.clone(),
            by: e.by.clone(),
            at: e.at.clone(),
            stale: stale.is_some(),
            // A stale edit shown on the row its site moved to compares against that row.
            current_value: stale
                .filter(|_| e.key == f.site_key)
                .map_or_else(|| current_value(f, e.field), |s| s.current_value.clone()),
            reapplied_from: e.reapplied_from.clone(),
        }
    }

    /// The markers of `f`, in precedence order.
    fn markers_of(&self, f: &Finding, has_stale_edit: bool) -> Vec<Marker> {
        let key = f.site_key.as_str();
        let standing = self.index.standings.get(key);
        let candidate = self.candidate(key);
        let mut out = Vec::new();
        if self.hold_of(key).is_some() {
            out.push(Marker::Held);
        }
        if self.inputs.reviewed.open_check(f).is_some() {
            out.push(Marker::CheckOpen);
        }
        if self.possible_false_positive(f).is_some() {
            out.push(Marker::PossibleFalsePositive);
        }
        match candidate {
            Some(c) if c.escalated => {
                out.push(Marker::Escalated);
                if c.over_budget_reason.is_some() {
                    out.push(Marker::OverBudget);
                }
            }
            Some(_) => out.push(Marker::Candidate),
            None => {}
        }
        if self.index.outliers.contains(key) || f.review.outlier_reason.is_some() {
            out.push(Marker::Outlier);
        }
        if standing.is_some_and(|s| s.new_since_decision.is_some()) {
            out.push(Marker::NewSinceDecision);
        }
        if standing.is_some_and(|s| s.stale.is_some()) || has_stale_edit {
            out.push(Marker::Stale);
        }
        if self.inputs.moved.contains_key(key) {
            out.push(Marker::Moved);
        }
        if f.possible_duplicate_of.is_some() || !self.index.dup.of(f).is_empty() {
            out.push(Marker::PossibleDuplicate);
        }
        if self.carried_by_view(key).is_some() {
            out.push(Marker::Carried);
        }
        if f.captures.contains_key(REVIEWER_EDITED_CAPTURE) {
            out.push(Marker::Edited);
        }
        out
    }

    /// The engine's reasons to doubt `f`, for the operator. A row the engine threw out is in no
    /// package and carries none.
    pub(super) fn possible_false_positive(
        &self,
        f: &Finding,
    ) -> Option<camerata_api_types::review::PossibleFalsePositive> {
        if crate::engine_discard::reason_of(f).is_some() {
            return None;
        }
        self.index.fp.of(f)
    }

    /// The other causes with a row at the same place as `f`, for the operator, each with its title.
    pub(super) fn same_place_as(&self, f: &Finding) -> Vec<SamePlaceView> {
        self.index
            .dup
            .of(f)
            .iter()
            .map(|link| SamePlaceView {
                fix_id: link.fix_id.clone(),
                title: self.cause_title(link),
                key: link.key.clone(),
                rule_id: link.rule_id.clone(),
                line: link.line,
                group_id: link.group_id.clone(),
                reason: link.reason.clone(),
            })
            .collect()
    }

    /// The title of the cause a link points at: its rule group's label, or, for a rule's "no
    /// shared cause found" group, the headline of the row the link opens.
    fn cause_title(&self, link: &crate::possible_duplicate::DupLink) -> String {
        let label = self
            .index
            .node_at
            .get(link.group_id.as_str())
            .zip(self.tree)
            .map(|(i, tree)| tree.nodes[*i].label.as_str());
        link.title(label, self.row(&link.key))
    }

    /// Where the row was: in the run of the decision that waits on it, so that what is said to be new
    /// is new to that decision. Without one, in the newest earlier run that had it.
    fn moved_from(&self, key: &str, standing: Option<&SiteStanding>) -> Option<MovedFromView> {
        let all = self.inputs.moved.get(key)?;
        let waits = standing.and_then(|s| s.stale.as_ref());
        let its_own = waits.and_then(|stale| all.iter().find(|m| m.key == stale.from_key));
        its_own.or(all.first()).cloned()
    }

    /// The flagged-by entries of `f`.
    pub(super) fn flagged_by_views(f: &Finding) -> Vec<FlaggedByView> {
        f.flagged_by
            .iter()
            .map(|x| FlaggedByView {
                rule_id: x.rule_id.clone(),
                tool: x.tool.clone(),
                site_key: x.site_key.clone(),
                path: x.path.clone(),
                line: x.line,
            })
            .collect()
    }

    /// The possible duplicate `f` points at, resolved to where it is.
    pub(super) fn duplicate_view(&self, f: &Finding) -> Option<DuplicateView> {
        let link = f.possible_duplicate_of.as_ref()?;
        let target = self.row(&link.key);
        Some(DuplicateView {
            key: link.key.clone(),
            hint: link.hint.clone(),
            rule_id: target.map(|t| t.rule_id.clone()).unwrap_or_default(),
            path: target.map(|t| t.path.clone()).unwrap_or_default(),
            line: target.map_or(0, |t| t.line),
            group_id: target
                .and_then(|t| t.group_path.get(2).cloned())
                .unwrap_or_default(),
        })
    }

    /// The rules the row at `key` carries, when it heads a place.
    fn carried_rule_views(&self, key: &str) -> Vec<CarriedRuleView> {
        let Some(place) = self.place_of(key).filter(|p| self.head_of(p) == key) else {
            return Vec::new();
        };
        self.carried_now(place)
            .iter()
            .filter_map(|k| self.row(k))
            .map(|f| {
                let candidate = self.candidate(&f.site_key);
                CarriedRuleView {
                    rule_id: f.rule_id.clone(),
                    site_key: f.site_key.clone(),
                    node_id: f.group_path.get(2).cloned().unwrap_or_default(),
                    severity: f.severity.clone(),
                    kind: f.kind.clone(),
                    held: self.hold_of(&f.site_key),
                    stage1_real: self.stage1_view(f).real,
                    escalation_reason: candidate.map(|c| c.reason),
                    escalation_rank: candidate.map(|c| c.global_rank),
                    decision: self.decision_of(&f.site_key),
                    stopped_decision: self.stopped_decision_of(&f.site_key),
                    needs_own_decision: self.index.needs_own.contains(&f.site_key),
                    decided_alone: crate::release_gate::needs_decision::decided_alone(
                        f,
                        self.inputs.reviewed,
                    ),
                    severity_set_on: crate::release_gate::needs_decision::severity_set_on(
                        f,
                        self.inputs.reviewed,
                    )
                    .map(str::to_string),
                }
            })
            .collect()
    }

    /// The row that carries the row at `key`, when another row at its place does.
    fn carried_by_view(&self, key: &str) -> Option<CarriedByView> {
        let place = self.place_of(key)?;
        if !self.carried_now(place).iter().any(|k| k == key) {
            return None;
        }
        let carrier = self.row(&self.head_of(place))?;
        Some(CarriedByView {
            site_key: carrier.site_key.clone(),
            node_id: carrier.group_path.get(2).cloned().unwrap_or_default(),
            rule_id: carrier.rule_id.clone(),
            path: carrier.path.clone(),
            line: carrier.line,
            decided: self.decision_of(&carrier.site_key).is_some(),
        })
    }

    /// The framework references the inspection's rule snapshot holds for its rules and rows
    /// (#762), for the screens that read the scan's own rows: the Queue's detail pane, its full
    /// detail modal and the Rule Hub. The same derivation as each [`SiteRow`]'s own.
    pub fn framework_references(
        &self,
    ) -> camerata_api_types::review_view::SnapshotFrameworkReferences {
        crate::framework_refs::snapshot_view(
            self.report.run_id.as_deref().unwrap_or_default(),
            self.report.findings.iter().chain(&self.report.discarded),
            self.inputs.corpus,
        )
    }

    /// One site row.
    pub(super) fn site_row(&self, f: &Finding) -> SiteRow {
        let key = f.site_key.as_str();
        let standing = self.index.standings.get(key);
        let edits: Vec<EditView> = self.edits_of(key).map(|e| self.edit_view(e, f)).collect();
        let has_stale_edit = edits.iter().any(|e| e.stale);
        let carried_by = self.carried_by_view(key);
        let fix = self
            .tree
            .zip(f.group_path.get(2))
            .and_then(|(tree, sub)| tree.fix_of_row(sub, &f.repo, &f.site_key));

        SiteRow {
            site_key: f.site_key.clone(),
            repo: f.repo.clone(),
            path: f.path.clone(),
            line: f.line,
            compared_with: f.compared_with.clone(),
            rule_id: f.rule_id.clone(),
            severity: f.severity.clone(),
            kind: f.kind.clone(),
            category: f.category.clone(),
            headline: current_value(f, EditField::Headline),
            detail: current_value(f, EditField::Detail),
            why_business: current_value(f, EditField::Business),
            fix: current_value(f, EditField::Fix),
            fix_type: current_value(f, EditField::FixType),
            snippet: crate::scan_tools::code_line::shown_code(f).to_string(),
            group_path: f.group_path.clone(),
            group_primary: f.group_role.is_primary(),
            fix_id: fix.map(|x| x.id.clone()).unwrap_or_default(),
            fix_rules: fix.map(|x| x.rules.clone()).unwrap_or_default(),
            fix_siblings: fix.map(|x| x.siblings.clone()).unwrap_or_default(),
            place_id: self
                .place_of(key)
                .map(PlaceNode::node_id)
                .unwrap_or_default(),
            place_members: self
                .place_of(key)
                .map(|p| p.members.iter().map(|m| self.shown_member(m)).collect())
                .unwrap_or_default(),
            carries: self.carried_rule_views(key),
            carried_by_package: carried_by
                .as_ref()
                .and_then(|by| self.row(&by.site_key))
                .and_then(package_named)
                .unwrap_or_default(),
            carried_by,
            stage1: self.stage1_view(f),
            stage2: self.stage2_view(f),
            markers: self.markers_of(f, has_stale_edit),
            decision: self.decision_of(key),
            edits,
            stale_decision: standing
                .and_then(|s| s.stale.as_ref())
                .and_then(|s| self.decision_by_id(&s.decision_id)),
            stale_check: standing
                .and_then(|s| s.stale.as_ref())
                .and_then(|s| self.inputs.reviewed.check_waiting_with(&s.decision_id))
                .map(Into::into),
            check: self
                .inputs
                .reviewed
                .check_on(key)
                .map(|c| c.view(self.inputs.run_id)),
            stopped_decision: self.stopped_decision_of(key),
            new_since_decision: standing
                .and_then(|s| s.new_since_decision.as_ref())
                .map(|n| NewSinceDecisionView {
                    decision_id: n.decision_id.clone(),
                    node_id: n.node_id.clone(),
                    decided_at: n.decided_at.clone(),
                    covered: self
                        .record(&n.decision_id)
                        .map_or(0, |d| d.applies_to.len()),
                    node_state: self.record(&n.decision_id).map(|d| d.state.clone()),
                }),
            moved_from: self.moved_from(key, standing),
            flagged_by: Self::flagged_by_views(f),
            possible_duplicate_of: self.duplicate_view(f),
            merged_into: merged_target(f).map(|target| MergedIntoView {
                key: target.to_string(),
                label: self
                    .row(target)
                    .map_or_else(String::new, |t| format!("{}:{}", t.path, t.line)),
                rule_id: self
                    .row(target)
                    .map(|t| t.rule_id.clone())
                    .unwrap_or_default(),
                group_id: self
                    .row(target)
                    .and_then(|t| t.group_path.get(2).cloned())
                    .unwrap_or_default(),
            }),
            held: self.hold_of(key),
            needs_own_decision: self.index.needs_own.contains(key),
            decided_alone: crate::release_gate::needs_decision::decided_alone(
                f,
                self.inputs.reviewed,
            ),
            severity_set_on: crate::release_gate::needs_decision::severity_set_on(
                f,
                self.inputs.reviewed,
            )
            .map(str::to_string),
            review_level: self.inputs.reviewed.review_level(f).cloned(),
            found_by: found_by(&self.index.ways_checked.provenance(f)),
            added_by_reviewer: f
                .captures
                .get(PROVENANCE_CAPTURE)
                .is_some_and(|v| v == REVIEWER_PROVENANCE),
            thrown_out_reason: crate::engine_discard::reason_of(f).map(str::to_string),
            review_flags: crate::review_flags::words_of(f),
            possible_false_positive: self.possible_false_positive(f),
            same_place_as: self.same_place_as(f),
            severity_bounds: self.severity_bounds(f),
            framework_references: crate::framework_refs::view_of(
                &crate::framework_refs::references_of_finding(f, self.inputs.corpus),
            ),
        }
    }
}

//! One fixture per named gallery state (review UI spec section 12), by id.

use std::collections::BTreeMap;

use camerata_api_types::decisions::DecisionState;
use camerata_api_types::edits::EditField;
use camerata_api_types::review::{EscalationBudget, FpReason, PossibleFalsePositive};
use camerata_api_types::review_view::{
    EscalationBudgetOutcome, EscalationBudgetReq, HeldRow, HoldReason, Marker, SiteRow, TreeLevel,
    SITES_PAGE_SIZE,
};

use super::dataset::{build, EngineMode, Params, ReviewDataSet};
use super::{
    dataset_30k, dataset_base, Body, DetailBody, DetailForm, EngineBody, ExportBody, Loaded,
    QueueBody, SettingsBody, StateFixture, TreeBody, SEED,
};

/// A deterministic rule's own text, as every finding of it carries it for a headline (#1714).
pub const RULE_TEXT: &str = "Every request to another service sets a timeout and checks the \
    verification of its certificate, so that one slow or impersonated service cannot hold the \
    whole application or read what is sent to it during an ordinary working day";

/// Every id this module can build, in the order of the spec's section 12.
pub const FIXTURE_IDS: [&str; 81] = [
    "shell/empty",
    "shell/loading",
    "shell/error",
    "shell/held-count",
    "tree/empty",
    "tree/loading",
    "tree/error",
    "tree/30k",
    "tree/markers",
    "tree/node-prompt",
    "tree/node-decided",
    "tree/not-group-reviewed",
    "tree/narrow",
    "tree/place",
    "tree/rule-text",
    "tree/rule-text-1280",
    "queue/empty",
    "queue/loading",
    "queue/error",
    "queue/at-budget",
    "queue/over-budget",
    "queue/line-lowered",
    "queue/rate-changed-toast",
    "queue/30k",
    "queue/detail-form-open",
    "queue/merge-picker-empty-pool",
    "queue/place",
    "queue/possible-false-positive",
    "queue/possible-false-positive-specific",
    "queue/possible-duplicate",
    "engine/lane-off",
    "engine/loading",
    "engine/card-pending",
    "engine/no-list-open",
    "engine/no-pending-correction",
    "engine/no-corrected",
    "engine/all-verdicts",
    "engine/small-category",
    "engine/thrown-out-held",
    "engine/thrown-out-confirmed",
    "engine/second-look-held",
    "engine/floor-binds",
    "detail/empty",
    "detail/plain",
    "detail/escalated",
    "detail/outlier",
    "detail/edited-field",
    "detail/stale-edit",
    "detail/stale-decision",
    "detail/moved",
    "detail/new-since-decision",
    "detail/held",
    "detail/merged",
    "detail/added",
    "detail/ignored-needs-ack",
    "detail/ignored-acked",
    "detail/edit-open",
    "detail/merge-picker",
    "detail/split-picker",
    "detail/add-form",
    "detail/add-refused",
    "detail/possible-duplicate",
    "detail/merge-picker-duplicate-first",
    "detail/over-budget",
    "detail/viewer-commit",
    "detail/thrown-out",
    "detail/carrier",
    "detail/carried",
    "detail/framework-references",
    "settings/defaults",
    "settings/rate-changed",
    "settings/invalid",
    "settings/saving",
    "settings/error",
    "settings/run-in-flight",
    "export/clear",
    "export/blocked",
    "export/one-line-two-reasons",
    "export/blocked-many",
    "findings/held-rows",
    "findings/held-filter-on",
];

fn params(f: impl FnOnce(&mut Params)) -> Params {
    let mut p = Params::base(SEED);
    f(&mut p);
    p
}

/// A run with nothing in it.
fn empty_params() -> Params {
    params(|p| {
        p.sites = 0;
        p.thrown_out = 0;
        p.candidates = 0;
        p.outliers = 0;
        p.held = 0;
        p.merged_without_decision = 0;
        p.edited = 0;
        p.stale_edits = 0;
        p.stale_decisions = 0;
        p.moved = 0;
        p.duplicates = 0;
        p.decided_subgroups = 0;
        p.fully_decided_subgroups = 0;
        p.decided_rules = 0;
        p.decision_gaps = 0;
        p.new_since_decision = 0;
        p.site_decisions = 0;
        p.added = 0;
        p.counted_lines = 0;
    })
}

fn shell_of(ds: &ReviewDataSet) -> Loaded<camerata_api_types::review_view::ReviewShellView> {
    Loaded::Ready(ds.shell.clone())
}

fn first_row(ds: &ReviewDataSet, pred: impl Fn(&SiteRow) -> bool) -> Option<SiteRow> {
    ds.rows.iter().find(|r| pred(r)).cloned()
}

/// A row with no marker and no decision, read by stage 1.
fn is_plain(r: &SiteRow) -> bool {
    r.markers.is_empty()
        && r.decision.is_none()
        && r.thrown_out_reason.is_none()
        && !r.stage1.real.is_empty()
        && r.stage2
            .as_ref()
            .is_some_and(|s| s.outlier_reason.is_none())
}

fn ancestors(ds: &ReviewDataSet, node: &str) -> Vec<String> {
    let mut chain = vec![node.to_string()];
    let mut at = node.to_string();
    while let Some(parent) = ds
        .tree
        .nodes
        .iter()
        .find(|n| n.id == at)
        .and_then(|n| n.parent.clone())
    {
        chain.insert(0, parent.clone());
        at = parent;
    }
    chain
}

/// Open each sub-group in `subs`: its ancestors and its first page of sites.
fn open_subs(
    ds: &ReviewDataSet,
    subs: &[String],
) -> (
    Vec<String>,
    BTreeMap<String, camerata_api_types::review_view::SitesPage>,
) {
    let mut open: Vec<String> = Vec::new();
    let mut pages = BTreeMap::new();
    for sub in subs {
        for id in ancestors(ds, sub) {
            if !open.contains(&id) {
                open.push(id);
            }
        }
        if let Some(page) = ds.sites_page(sub, None, SITES_PAGE_SIZE) {
            pages.insert(sub.clone(), page);
        }
    }
    (open, pages)
}

fn subgroup_ids(ds: &ReviewDataSet) -> Vec<String> {
    ds.tree
        .nodes
        .iter()
        .filter(|n| n.level == TreeLevel::Subgroup && !n.thrown_out)
        .map(|n| n.id.clone())
        .collect()
}

/// The markers the `tree/markers` page covers: every one but Carried, which a carried row shows
/// beside its carrier and has its own page (`tree/place`).
fn cover_markers() -> impl Iterator<Item = Marker> {
    Marker::PRECEDENCE
        .into_iter()
        .filter(|m| *m != Marker::Carried)
}

/// Where each marker first shows on the first page of `sub`: (marker, row index).
fn marker_rows(ds: &ReviewDataSet, sub: &str) -> Vec<(Marker, usize)> {
    let Some(page) = ds.sites_page(sub, None, SITES_PAGE_SIZE) else {
        return Vec::new();
    };
    cover_markers()
        .filter_map(|m| {
            page.rows
                .iter()
                .position(|r| r.markers.contains(&m))
                .map(|at| (m, at))
        })
        .collect()
}

/// The sub-groups the markers page opens, each with the rows of its first page it shows. The
/// first is the richest sub-group (most distinct markers, then fewest rows): the page focuses it,
/// and it shows every marker it has. Every marker that sub-group lacks is then taken from where
/// it shows soonest, rarest marker first, preferring a sub-group already open; a sub-group shows
/// only as many rows as its markers need (a real first page with a "show next" row under it). So
/// the focused node, drawn in tree order, is not pushed below the fold by rows that carry no chip.
fn markers_cover(ds: &ReviewDataSet) -> Vec<(String, usize)> {
    /// What opening one more sub-group costs, in rows (its head and its table header).
    const OPEN_COST: usize = 3;
    let info: BTreeMap<String, Vec<(Marker, usize)>> = subgroup_ids(ds)
        .into_iter()
        .map(|s| {
            let rows = marker_rows(ds, &s);
            (s, rows)
        })
        .collect();
    let page_len = |sub: &String| {
        ds.sites_page(sub, None, SITES_PAGE_SIZE)
            .map_or(usize::MAX, |p| p.rows.len())
    };
    let Some(richest) = info
        .iter()
        .max_by_key(|(sub, ms)| {
            (
                ms.len(),
                std::cmp::Reverse(page_len(sub)),
                std::cmp::Reverse((*sub).clone()),
            )
        })
        .map(|(sub, _)| sub.clone())
    else {
        return Vec::new();
    };
    let mut plan: Vec<(String, usize)> = vec![(
        richest.clone(),
        info[&richest]
            .iter()
            .map(|(_, at)| at + 1)
            .max()
            .unwrap_or(1),
    )];
    let mut remaining: Vec<Marker> = cover_markers()
        .filter(|m| !info[&richest].iter().any(|(have, _)| have == m))
        .collect();
    // Rarest first: a marker only one sub-group has is decided before one many have.
    remaining.sort_by_key(|m| {
        info.values()
            .filter(|v| v.iter().any(|(h, _)| h == m))
            .count()
    });
    for m in remaining {
        let cost = |sub: &String, at: usize| match plan.iter().find(|(s, _)| s == sub) {
            Some((_, shown)) => (at + 1).saturating_sub(*shown),
            None => at + 1 + OPEN_COST,
        };
        let best = info
            .iter()
            .filter_map(|(sub, ms)| ms.iter().find(|(h, _)| *h == m).map(|(_, at)| (sub, *at)))
            .min_by_key(|(sub, at)| (cost(sub, *at), (*sub).clone()));
        let Some((sub, at)) = best else { continue };
        match plan.iter_mut().find(|(s, _)| s == sub) {
            Some((_, shown)) => *shown = (*shown).max(at + 1),
            None => plan.push((sub.clone(), at + 1)),
        }
    }
    plan
}

fn subs_covering_every_marker(ds: &ReviewDataSet) -> Vec<String> {
    markers_cover(ds).into_iter().map(|(sub, _)| sub).collect()
}

/// The markers page body: the cover's sub-groups open, each trimmed to the rows its chips need.
fn tree_body_of_cover(ds: &ReviewDataSet) -> TreeBody {
    let plan = markers_cover(ds);
    let subs: Vec<String> = plan.iter().map(|(sub, _)| sub.clone()).collect();
    let mut body = tree_body(ds, &subs);
    for (sub, rows) in plan {
        if let Some(short) = ds.sites_page(&sub, None, rows) {
            body.pages.insert(sub, short);
        }
    }
    body
}

fn tree_body(ds: &ReviewDataSet, subs: &[String]) -> TreeBody {
    let (open_nodes, pages) = open_subs(ds, subs);
    TreeBody {
        tree: Loaded::Ready(ds.tree.clone()),
        open_nodes,
        pages,
        selected_site: None,
        prompt_node: None,
        narrow: false,
    }
}

fn detail(ds: &ReviewDataSet, site: Option<SiteRow>, form: Option<DetailForm>) -> StateFixture {
    let siblings = site
        .as_ref()
        .and_then(|s| ds.node_rows.get(&s.group_path[2]))
        .map(|members| {
            members
                .iter()
                .map(|&i| &ds.rows[i])
                .filter(|r| Some(&r.site_key) != site.as_ref().map(|s| &s.site_key))
                .take(8)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    StateFixture {
        shell: shell_of(ds),
        body: Body::Detail(Box::new(DetailBody {
            site,
            form,
            siblings,
            viewer: false,
        })),
    }
}

fn settings_body(ds: &ReviewDataSet) -> SettingsBody {
    SettingsBody {
        view: Loaded::Ready(ds.settings.clone()),
        draft: None,
        preview: None,
        saving: false,
        save_error: None,
        run_in_flight: false,
    }
}

/// The formula changed to `rate`: the data set it would give, the draft and the preview.
fn rate_change(
    base: &ReviewDataSet,
    rate: f32,
) -> (ReviewDataSet, EscalationBudgetReq, EscalationBudgetOutcome) {
    let changed = build(&params(|p| p.rate_per_kloc = rate));
    let before: EscalationBudget = base.shell.budget;
    let after: EscalationBudget = changed.shell.budget;
    let outcome = EscalationBudgetOutcome {
        applied: true,
        before,
        after,
        moved_above: after.escalated.saturating_sub(before.escalated),
        moved_below: before.escalated.saturating_sub(after.escalated),
    };
    let req = EscalationBudgetReq {
        rate_per_kloc: rate,
        floor: changed.settings.escalation.floor,
        over_budget_reasons: changed.settings.escalation.over_budget_reasons.clone(),
    };
    (changed, req, outcome)
}

fn engine_body(ds: &ReviewDataSet, selected: Option<usize>, wrong_list_open: bool) -> StateFixture {
    StateFixture {
        shell: shell_of(ds),
        body: Body::Engine(EngineBody {
            lane: Loaded::Ready(ds.engine.clone()),
            selected_card: selected,
            wrong_list_open,
        }),
    }
}

/// A kept row the engine also links to another as a possible duplicate, with no decision on it.
fn has_open_duplicate(r: &SiteRow) -> bool {
    r.possible_duplicate_of.is_some()
        && r.decision.is_none()
        && r.held.is_none()
        && r.thrown_out_reason.is_none()
}

/// The thrown-out card that carries the verdict.
fn thrown_out_card_with_verdict(ds: &ReviewDataSet) -> Option<usize> {
    ds.engine.cards.iter().position(|c| {
        c.stratum == camerata_api_types::review_view::SampleStratum::ThrownOut
            && c.verdict.is_some()
    })
}

fn card_with_wrong_verdict(ds: &ReviewDataSet) -> Option<usize> {
    ds.engine
        .cards
        .iter()
        .position(|c| c.verdict.as_ref().is_some_and(|v| !v.right))
}

/// The fixture for a named state, or `None` for a name that is not one.
pub fn fixture(id: &str) -> Option<StateFixture> {
    let base = || dataset_base();
    Some(match id {
        // ── shell ──
        "shell/empty" => {
            let ds = build(&empty_params());
            StateFixture {
                shell: shell_of(&ds),
                body: Body::ShellOnly,
            }
        }
        "shell/loading" => StateFixture {
            shell: Loaded::Loading,
            body: Body::ShellOnly,
        },
        "shell/error" => StateFixture {
            shell: Loaded::Failed(
                "The review service did not answer at 127.0.0.1:8787. Check that it is running."
                    .to_string(),
            ),
            body: Body::ShellOnly,
        },
        "shell/held-count" => {
            let ds = base();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::ShellOnly,
            }
        }

        // ── tree ──
        "tree/empty" => {
            let ds = build(&empty_params());
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(tree_body(&ds, &[])),
            }
        }
        "tree/loading" => {
            let ds = base();
            let mut body = tree_body(&ds, &[]);
            body.tree = Loaded::Loading;
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(body),
            }
        }
        "tree/error" => {
            let ds = base();
            let mut body = tree_body(&ds, &[]);
            body.tree = Loaded::Failed("The tree request failed with status 500.".to_string());
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(body),
            }
        }
        "tree/30k" => {
            let ds = dataset_30k();
            let biggest = subgroup_ids(&ds)
                .into_iter()
                .max_by_key(|s| {
                    (
                        ds.node_rows.get(s).map_or(0, Vec::len),
                        std::cmp::Reverse(s.clone()),
                    )
                })
                .into_iter()
                .collect::<Vec<_>>();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(tree_body(&ds, &biggest)),
            }
        }
        "tree/markers" => {
            let ds = base();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(tree_body_of_cover(&ds)),
            }
        }
        "tree/node-prompt" => {
            let ds = base();
            // A sub-group with an outlier and a held row, so the prompt has something to exclude.
            let sub = subgroup_ids(&ds)
                .into_iter()
                .filter(|s| {
                    ds.tree
                        .nodes
                        .iter()
                        .any(|n| n.id == *s && n.decision.is_none())
                })
                .max_by_key(|s| {
                    let n = ds.tree.nodes.iter().find(|n| n.id == *s).map(|n| n.counts);
                    n.map_or((0, 0, 0), |c| {
                        (
                            usize::from(c.outliers > 0 && c.held > 0),
                            c.outliers + c.held,
                            c.sites,
                        )
                    })
                })?;
            let mut body = tree_body(&ds, std::slice::from_ref(&sub));
            body.prompt_node = Some(sub);
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(body),
            }
        }
        "tree/node-decided" => {
            let ds = base();
            let sub = subgroup_ids(&ds)
                .into_iter()
                .filter(|s| {
                    ds.tree
                        .nodes
                        .iter()
                        .any(|n| n.id == *s && n.decision.is_some())
                })
                .max_by_key(|s| {
                    ds.tree
                        .nodes
                        .iter()
                        .find(|n| n.id == *s)
                        .map_or(0, |n| n.counts.new_since_decision)
                })?;
            // A sub-group every site of which is decided, so its green check is on the page.
            let whole = ds
                .tree
                .nodes
                .iter()
                .find(|n| {
                    n.level == TreeLevel::Subgroup
                        && n.id != sub
                        && n.decision.is_some()
                        && n.counts.sites > 0
                        && n.counts.decided == n.counts.sites
                })
                .map(|n| n.id.clone());
            let subs: Vec<String> = std::iter::once(sub).chain(whole).collect();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(tree_body(&ds, &subs)),
            }
        }
        "tree/not-group-reviewed" => {
            let ds = build(&params(|p| p.group_reviewed = false));
            let sub = subgroup_ids(&ds).into_iter().next();
            let subs: Vec<String> = sub.into_iter().collect();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(tree_body(&ds, &subs)),
            }
        }
        "tree/place" => {
            // The sub-groups of a carrier and of the row it carries, open, the carrier focused:
            // its chip, the carried row's pointer and the place decision's prompt.
            let ds = base();
            let carrier = first_row(&ds, |r| !r.carries.is_empty())?;
            let carried = first_row(&ds, |r| r.carried_by.is_some())?;
            let mut subs = vec![carrier.group_path[2].clone()];
            if !subs.contains(&carried.group_path[2]) {
                subs.push(carried.group_path[2].clone());
            }
            let mut body = tree_body(&ds, &subs);
            body.selected_site = Some(carrier.site_key);
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(body),
            }
        }
        "queue/place" => {
            // The first escalated row heads a place that carries a second rule.
            let ds = base();
            let carrier = first_row(&ds, |r| !r.carries.is_empty())?;
            let mut queue = ds.queue(false, 0, 100);
            if let Some(first) = queue.escalated.first_mut() {
                first.site.place_id.clone_from(&carrier.place_id);
                first.site.carries.clone_from(&carrier.carries);
            }
            queue_state(&ds, queue)
        }
        "queue/possible-false-positive" => {
            // "Possible false positives first" on: inside each band the flagged rows lead, each
            // with its chip, and the first of them is focused so the detail lists its reasons.
            let ds = base();
            let mut queue = ds.queue(false, 0, 100);
            for (i, r) in queue.escalated.iter_mut().enumerate() {
                let reasons = match i % 9 {
                    4 => vec![
                        FpReason::ConventionRuleAtMediumOrHigher,
                        FpReason::ModelOnly,
                    ],
                    7 => vec![FpReason::SeverityFromRuleMinimum],
                    _ => continue,
                };
                r.site.possible_false_positive = PossibleFalsePositive::from_reasons(reasons);
                r.site.markers = super::dataset::markers_for(&r.site);
            }
            let focused = queue
                .escalated
                .iter()
                .find(|r| r.site.possible_false_positive.is_some())
                .map(|r| r.candidate.key.clone());
            let mut fx = queue_state(&ds, queue);
            if let Body::Queue(q) = &mut fx.body {
                q.selected_site = focused;
            }
            fx
        }
        "queue/possible-false-positive-specific" => {
            // The flag with the row's own sentences: the finder's reason for being unsure and the
            // group reviewer's own why, each after the reason's standard sentence. The first
            // flagged row is focused so the detail lists them.
            let ds = base();
            let mut queue = ds.queue(false, 0, 100);
            for (i, r) in queue.escalated.iter_mut().enumerate() {
                let flag = match i % 9 {
                    4 => PossibleFalsePositive::from_reasons(vec![
                        FpReason::GroupReviewerDoubt,
                        FpReason::FinderUnsure,
                    ])
                    .map(|f| {
                        f.with_specifics([
                            (
                                FpReason::GroupReviewerDoubt,
                                "It queries a lookup table, not orders.".to_string(),
                            ),
                            (
                                FpReason::FinderUnsure,
                                "The caller may be checked in a layer not shown.".to_string(),
                            ),
                        ])
                    }),
                    7 => PossibleFalsePositive::from_reasons(vec![FpReason::FinderUnsure]),
                    _ => continue,
                };
                r.site.possible_false_positive = flag;
                r.site.markers = super::dataset::markers_for(&r.site);
            }
            let focused = queue
                .escalated
                .iter()
                .find(|r| r.site.possible_false_positive.is_some())
                .map(|r| r.candidate.key.clone());
            let mut fx = queue_state(&ds, queue);
            if let Body::Queue(q) = &mut fx.body {
                q.selected_site = focused;
            }
            fx
        }
        "queue/possible-duplicate" => {
            // "Possible duplicates together" on: two causes with a row at the same place sit side
            // by side inside their band, each with its chip, and the first of them is focused so
            // the detail names the other cause.
            let ds = base();
            let mut queue = ds.queue(false, 0, 100);
            let mut sorted: Vec<&camerata_api_types::review_view::QueueRow> =
                queue.escalated.iter().collect();
            crate::queue::sort_rows(&mut sorted);
            let within: Vec<String> = sorted
                .iter()
                .filter(|r| crate::queue::band_of(r) == crate::queue::Band::WithinBudget)
                .map(|r| r.site.site_key.clone())
                .collect();
            // The first and the last row of the band: far apart in rank order, so the look moves
            // one of them.
            let (a, b) = (within[0].clone(), within[within.len() - 1].clone());
            let view_of = |q: &camerata_api_types::review_view::QueueView, key: &str| {
                let r = q
                    .escalated
                    .iter()
                    .find(|r| r.site.site_key == key)
                    .map(|r| &r.site)
                    .expect("the paired row is in the queue");
                camerata_api_types::review_view::SamePlaceView {
                    fix_id: format!("{:012x}", r.line * 7919 + r.path.len()),
                    title: r.headline.clone(),
                    key: r.site_key.clone(),
                    rule_id: r.rule_id.clone(),
                    line: r.line,
                    group_id: r.group_path.get(2).cloned().unwrap_or_default(),
                    reason: Default::default(),
                }
            };
            // The partner sits at the same place: the same file, two lines on.
            let (path, repo, line) = {
                let first = queue
                    .escalated
                    .iter()
                    .find(|r| r.site.site_key == a)
                    .expect("the first row is in the queue");
                (
                    first.site.path.clone(),
                    first.site.repo.clone(),
                    first.site.line,
                )
            };
            for r in &mut queue.escalated {
                if r.site.site_key == b {
                    r.site.path.clone_from(&path);
                    r.site.repo.clone_from(&repo);
                    let was = r.site.line;
                    r.site.line = line + 2;
                    // The headline names its line ("... at line 321"): it follows the move.
                    r.site.headline = r
                        .site
                        .headline
                        .replace(&format!("line {was}"), &format!("line {}", r.site.line));
                }
            }
            let (to_a, to_b) = (view_of(&queue, &a), view_of(&queue, &b));
            for r in &mut queue.escalated {
                if r.site.site_key == a {
                    r.site.same_place_as = vec![to_b.clone()];
                } else if r.site.site_key == b {
                    r.site.same_place_as = vec![to_a.clone()];
                } else {
                    continue;
                }
                r.site.markers = super::dataset::markers_for(&r.site);
            }
            let mut fx = queue_state(&ds, queue);
            if let Body::Queue(q) = &mut fx.body {
                q.selected_site = Some(a);
            }
            fx
        }
        "detail/carrier" => {
            let ds = base();
            detail(&ds, first_row(&ds, |r| !r.carries.is_empty()), None)
        }
        "detail/carried" => {
            let ds = base();
            detail(&ds, first_row(&ds, |r| r.carried_by.is_some()), None)
        }
        // #762: a plain row whose rule relates to two framework items.
        "detail/framework-references" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, is_plain).map(super::framework_refs::mapped),
                None,
            )
        }
        "tree/narrow" => {
            let ds = base();
            let subs = subs_covering_every_marker(&ds);
            let mut body = tree_body_of_cover(&ds);
            body.narrow = true;
            body.selected_site = subs
                .first()
                .and_then(|s| body.pages.get(s))
                .and_then(|p| p.rows.first())
                .map(|r| r.site_key.clone());
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(body),
            }
        }

        "tree/rule-text" | "tree/rule-text-1280" => {
            // The largest sub-group open, every headline its rule's own text (#1714): what a
            // deterministic rule's findings look like. The second id is drawn 1280px wide.
            let ds = base();
            let (sub, _) = ds
                .node_rows
                .iter()
                .filter(|(node, _)| node.starts_with("sub:"))
                .max_by_key(|(node, rows)| (rows.len(), std::cmp::Reverse((*node).clone())))?;
            let mut body = tree_body(&ds, std::slice::from_ref(sub));
            for row in body.pages.values_mut().flat_map(|p| p.rows.iter_mut()) {
                row.headline = RULE_TEXT.to_string();
            }
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Tree(body),
            }
        }

        // ── queue ──
        "queue/empty" => {
            let ds = build(&empty_params());
            queue_state(&ds, ds.queue(false, 0, 100))
        }
        "queue/loading" => {
            let ds = base();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Queue(QueueBody {
                    queue: Loaded::Loading,
                    selected_site: None,
                    rate_toast: None,
                    form: None,
                }),
            }
        }
        "queue/error" => {
            let ds = base();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Queue(QueueBody {
                    queue: Loaded::Failed("The queue request failed with status 500.".to_string()),
                    selected_site: None,
                    rate_toast: None,
                    form: None,
                }),
            }
        }
        "queue/at-budget" => {
            let ds = build(&params(|p| p.over_budget_reasons.clear()));
            queue_state(&ds, ds.queue(false, 0, 100))
        }
        "queue/over-budget" => {
            let ds = base();
            queue_state(&ds, ds.queue(false, 0, 100))
        }
        "queue/line-lowered" => {
            let ds = base();
            queue_state(&ds, ds.queue(true, 0, 100))
        }
        "queue/rate-changed-toast" => {
            let ds = base();
            let (changed, _, outcome) = rate_change(&ds, 2.0);
            let mut fx = queue_state(&changed, changed.queue(false, 0, 100));
            if let Body::Queue(q) = &mut fx.body {
                q.rate_toast = Some(outcome);
            }
            fx
        }
        "queue/30k" => {
            let ds = dataset_30k();
            queue_state(&ds, ds.queue(false, 0, 100))
        }

        "queue/detail-form-open" => {
            let ds = base();
            let mut fx = queue_state(&ds, ds.queue(false, 0, 100));
            if let Body::Queue(q) = &mut fx.body {
                q.form = Some(DetailForm::Edit(EditField::Fix));
            }
            fx
        }
        "queue/merge-picker-empty-pool" => {
            // One escalated row and nothing below the line: the queue's own pool holds no other
            // site, so the picker says what the pool is and the remedy that works here.
            let ds = build(&params(|p| p.candidates = 1));
            let mut fx = queue_state(&ds, ds.queue(false, 0, 100));
            if let Body::Queue(q) = &mut fx.body {
                q.form = Some(DetailForm::MergePicker);
            }
            fx
        }

        // ── engine ──
        "engine/lane-off" => {
            let ds = build(&params(|p| p.sample_size = 0));
            engine_body(&ds, None, false)
        }
        "engine/loading" => {
            let ds = base();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Engine(EngineBody {
                    lane: Loaded::Loading,
                    selected_card: None,
                    wrong_list_open: false,
                }),
            }
        }
        "engine/card-pending" => engine_body(&base(), Some(0), false),
        "engine/no-list-open" => engine_body(&base(), Some(0), true),
        "engine/no-pending-correction" => {
            let ds = build(&params(|p| p.engine_mode = EngineMode::NoWithoutCorrection));
            let at = card_with_wrong_verdict(&ds);
            engine_body(&ds, at, false)
        }
        "engine/no-corrected" => {
            let ds = build(&params(|p| p.engine_mode = EngineMode::NoCorrected));
            let at = card_with_wrong_verdict(&ds);
            engine_body(&ds, at, false)
        }
        "engine/all-verdicts" => {
            let ds = build(&params(|p| p.engine_mode = EngineMode::AllVerdicts));
            engine_body(&ds, Some(0), false)
        }
        "engine/small-category" => {
            let ds = build(&params(|p| {
                p.sample_size = 24;
                p.engine_mode = EngineMode::AllVerdicts;
            }));
            engine_body(&ds, Some(0), false)
        }

        "engine/thrown-out-held" => {
            let ds = build(&params(|p| p.engine_mode = EngineMode::ThrownOutNo));
            let at = thrown_out_card_with_verdict(&ds);
            engine_body(&ds, at, false)
        }
        "engine/thrown-out-confirmed" => {
            let ds = build(&params(|p| p.engine_mode = EngineMode::ThrownOutConfirmed));
            let at = thrown_out_card_with_verdict(&ds);
            engine_body(&ds, at, false)
        }
        "engine/second-look-held" => {
            // A row the reviewer ruled out while the engine flagged it, drawn into the second
            // look, with a No ("ruled out, but a real problem") that nothing has answered.
            use camerata_api_types::review_view::{
                EngineCheckError, EngineCheckVerdict, HoldReason, SampleStratum, StratumRate,
            };
            let mut ds = build(&params(|p| p.engine_mode = EngineMode::Pending));
            let card = &mut ds.engine.cards[0];
            card.stratum = SampleStratum::RuledOutFlagged;
            card.site.decision = Some(camerata_api_types::review_view::DecisionView {
                replaces: None,
                id: "dec-second-look".to_string(),
                state: camerata_api_types::decisions::DecisionState::FalsePositive,
                reason: "Test code, not production.".to_string(),
                scope: camerata_api_types::decisions::Scope::Site,
                inherited_from: None,
                decided_by: "architect".to_string(),
                decided_at: "2026-11-04T09:00:00Z".to_string(),
                needed_me: None,
                confirmed_by_client: None,
            });
            card.site.held = Some(HoldReason::EngineCheckNoWithoutCorrection);
            card.verdict = Some(EngineCheckVerdict {
                key: card.site.site_key.clone(),
                run_id: ds.engine.run_id.clone(),
                right: false,
                wrong: Some(EngineCheckError::RuledOutRealProblem),
                correction: None,
                by: "architect".to_string(),
                at: "2026-11-04T10:00:00Z".to_string(),
                carried_from: None,
            });
            ds.engine.ruled_out_flagged_total = 9;
            ds.engine.strata.push(StratumRate {
                stratum: SampleStratum::RuledOutFlagged,
                drawn: 1,
                verdicts: 1,
                wrong: 1,
                rate_percent: Some(100.0),
                margin_percent: Some(79.3),
            });
            engine_body(&ds, Some(0), false)
        }
        "engine/floor-binds" => {
            // A sample size of 6 against four categories with a floor of 3 each: the floor wins
            // and the lane header says so.
            let ds = build(&params(|p| {
                p.sample_size = 6;
                p.floor_binds = true;
            }));
            engine_body(&ds, Some(0), false)
        }

        // ── detail ──
        "detail/empty" => detail(&base(), None, None),
        "detail/plain" => {
            let ds = base();
            detail(&ds, first_row(&ds, is_plain), None)
        }
        "detail/escalated" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| {
                    r.markers.contains(&Marker::Escalated)
                        && !r.markers.contains(&Marker::OverBudget)
                        && r.decision.is_none()
                }),
                None,
            )
        }
        "detail/outlier" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| r.markers.contains(&Marker::Outlier)),
                None,
            )
        }
        "detail/edited-field" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| r.markers.contains(&Marker::Edited)),
                None,
            )
        }
        "detail/stale-edit" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| r.edits.iter().any(|e| e.stale)),
                None,
            )
        }
        "detail/stale-decision" => {
            let ds = base();
            detail(&ds, first_row(&ds, |r| r.stale_decision.is_some()), None)
        }
        "detail/moved" => {
            let ds = base();
            detail(&ds, first_row(&ds, |r| r.moved_from.is_some()), None)
        }
        "detail/new-since-decision" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| r.new_since_decision.is_some()),
                None,
            )
        }
        "detail/held" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| {
                    r.held == Some(camerata_api_types::review_view::HoldReason::EvidenceUnverified)
                }),
                None,
            )
        }
        "detail/merged" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| {
                    r.decision
                        .as_ref()
                        .is_some_and(|d| matches!(d.state, DecisionState::MergedInto(_)))
                }),
                None,
            )
        }
        "detail/added" => {
            let ds = base();
            detail(&ds, first_row(&ds, |r| r.added_by_reviewer), None)
        }
        "detail/ignored-needs-ack" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| {
                    r.decision.as_ref().is_some_and(|d| {
                        d.state == DecisionState::Ignored && d.confirmed_by_client.is_none()
                    })
                }),
                None,
            )
        }
        "detail/ignored-acked" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| {
                    r.decision.as_ref().is_some_and(|d| {
                        d.state == DecisionState::Ignored && d.confirmed_by_client.is_some()
                    })
                }),
                None,
            )
        }
        "detail/edit-open" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, is_plain),
                Some(DetailForm::Edit(EditField::Fix)),
            )
        }
        "detail/merge-picker" => {
            let ds = base();
            detail(&ds, first_row(&ds, is_plain), Some(DetailForm::MergePicker))
        }
        "detail/split-picker" => {
            let ds = base();
            detail(&ds, first_row(&ds, is_plain), Some(DetailForm::SplitPicker))
        }
        "detail/add-form" => {
            let ds = base();
            detail(&ds, first_row(&ds, is_plain), Some(DetailForm::AddForm))
        }
        "detail/add-refused" => {
            let ds = base();
            let site = first_row(&ds, is_plain);
            let msg = site.as_ref().map_or_else(String::new, |s| {
                format!(
                    "A finding for {} already exists at {}:{}. Edit that one instead.",
                    s.rule_id, s.path, s.line
                )
            });
            detail(&ds, site, Some(DetailForm::AddRefused(msg)))
        }

        "detail/possible-duplicate" => {
            let ds = base();
            detail(&ds, first_row(&ds, has_open_duplicate), None)
        }
        "detail/merge-picker-duplicate-first" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, has_open_duplicate),
                Some(DetailForm::MergePicker),
            )
        }
        "detail/over-budget" => {
            let ds = base();
            detail(
                &ds,
                first_row(&ds, |r| {
                    r.markers.contains(&Marker::OverBudget) && r.decision.is_none()
                }),
                None,
            )
        }
        "detail/thrown-out" => {
            let ds = base();
            detail(&ds, first_row(&ds, |r| r.thrown_out_reason.is_some()), None)
        }
        "detail/viewer-commit" => {
            let ds = base();
            let mut fx = detail(&ds, first_row(&ds, is_plain), None);
            if let Body::Detail(d) = &mut fx.body {
                d.viewer = true;
            }
            fx
        }

        // ── settings ──
        "settings/defaults" => {
            let ds = base();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Settings(settings_body(&ds)),
            }
        }
        "settings/rate-changed" => {
            let ds = base();
            let (_, req, outcome) = rate_change(&ds, 2.0);
            let mut body = settings_body(&ds);
            body.draft = Some(req);
            body.preview = Some(outcome);
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Settings(body),
            }
        }
        "settings/invalid" => {
            let ds = base();
            let mut body = settings_body(&ds);
            body.draft = Some(EscalationBudgetReq {
                rate_per_kloc: ds.settings.limits.rate_max + 2.5,
                floor: ds.settings.escalation.floor,
                over_budget_reasons: ds.settings.escalation.over_budget_reasons.clone(),
            });
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Settings(body),
            }
        }
        "settings/saving" => {
            let ds = base();
            let (_, req, outcome) = rate_change(&ds, 2.0);
            let mut body = settings_body(&ds);
            body.draft = Some(req);
            body.preview = Some(outcome);
            body.saving = true;
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Settings(body),
            }
        }
        "settings/error" => {
            let ds = base();
            let (_, req, outcome) = rate_change(&ds, 2.0);
            let mut body = settings_body(&ds);
            body.draft = Some(req);
            body.preview = Some(outcome);
            body.save_error =
                Some("The setting was not saved: the project file is read only.".to_string());
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Settings(body),
            }
        }
        "settings/run-in-flight" => {
            let ds = base();
            let mut body = settings_body(&ds);
            body.run_in_flight = true;
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Settings(body),
            }
        }

        // ── export ──
        "export/clear" => {
            let ds = build(&params(|p| {
                p.held = 0;
                p.merged_without_decision = 0;
                p.decision_gaps = 0;
            }));
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Export(ExportBody {
                    gate: ds.gate.clone(),
                }),
            }
        }
        // The triage table with held rows (work order E): the page builds its own findings and
        // gate; the fixture names the state and carries the base shell.
        "export/blocked" | "findings/held-rows" | "findings/held-filter-on" => {
            let ds = base();
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Export(ExportBody {
                    gate: ds.gate.clone(),
                }),
            }
        }
        "export/one-line-two-reasons" => {
            // A row the engine threw out, the reviewer put back and the Engine Check also said No
            // to: two checks refuse it, and the panel draws it as one line naming both.
            let ds = base();
            let mut gate = ds.gate.clone();
            if let Some(first) = gate.held.first().cloned() {
                gate.held.retain(|h| h.key != first.key);
                for reason in [
                    HoldReason::EngineCheckNoWithoutCorrection,
                    HoldReason::RestoredWithoutDecision,
                ] {
                    gate.held.insert(
                        0,
                        HeldRow {
                            reason,
                            detail: reason.phrase().to_string(),
                            ..first.clone()
                        },
                    );
                }
            }
            StateFixture {
                shell: shell_of(&ds),
                body: Body::Export(ExportBody { gate }),
            }
        }
        "export/blocked-many" => {
            // A run with many held rows (work order E): forty rows need a decision. The panel is
            // still one line, whatever the count; the rows are marked in the triage table.
            let ds = base();
            let mut gate = ds.gate.clone();
            let template = gate.held.first().cloned().unwrap_or_else(|| HeldRow {
                key: String::new(),
                path: String::new(),
                line: 1,
                rule_id: "AI-DATA-LEAK-1".to_string(),
                reason: HoldReason::EvidenceUnverified,
                detail: String::new(),
                node_id: String::new(),
                stopped: None,
            });
            gate.held = (0..40usize)
                .map(|i| HeldRow {
                    key: format!(
                        "acme/portal\0src/handlers/h{i:02}.ts\0{:016x}\0{i}",
                        0xA11C_E000_u64 + i as u64
                    ),
                    path: format!("src/handlers/h{i:02}.ts"),
                    line: 10 + i,
                    detail: String::new(),
                    ..template.clone()
                })
                .collect();
            gate.merged_without_decision.clear();
            gate.node_decisions_missing_members.clear();
            // The shell's strip counts the same rows the line does.
            let mut shell = ds.shell;
            shell.counts.held = gate.rows_needing_a_decision();
            shell.export_gate = gate.clone();
            StateFixture {
                shell: Loaded::Ready(shell),
                body: Body::Export(ExportBody { gate }),
            }
        }
        _ => return None,
    })
}

fn queue_state(
    ds: &ReviewDataSet,
    queue: camerata_api_types::review_view::QueueView,
) -> StateFixture {
    StateFixture {
        shell: shell_of(ds),
        body: Body::Queue(QueueBody {
            queue: Loaded::Ready(queue),
            selected_site: None,
            rate_toast: None,
            form: None,
        }),
    }
}

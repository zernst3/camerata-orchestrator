//! The review routes of a stub server, for the click tests of the Inspection page: the shell, the
//! tree and the rows of a test's own inspection, with the decisions the stub holds. A test gives
//! its findings as it writes them in a report; every other field is a plain row's.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use axum07::extract::Query;
use axum07::http::StatusCode;
use axum07::Json;
use camerata_api_types::decisions::{latest_on_row, Decision, DecisionState};
use camerata_api_types::review_view::{
    DecisionView, ReviewCounts, ReviewShellView, SiteRow, SitesPage, TreeView,
};
use camerata_ui_core::test_support::review_fixtures::{dataset_base, ReviewDataSet};
use serde_json::{json, Value};

const RUN: &str = "insp-1";

fn made_up() -> &'static ReviewDataSet {
    static DATA: OnceLock<ReviewDataSet> = OnceLock::new();
    DATA.get_or_init(dataset_base)
}

/// The group of every row of `rule`.
fn path_of(rule: &str) -> [String; 3] {
    [
        "cat:all".to_string(),
        format!("rule:{rule}"),
        format!("sub:{rule}/1"),
    ]
}

/// The rows of `findings` (report rows: `site_key`, `path`, `line`, `rule_id`, `severity`, and
/// more) under the decisions in force.
pub(crate) fn rows(findings: &[Value], decisions: &[Decision]) -> Vec<SiteRow> {
    let plain = made_up()
        .rows
        .iter()
        .find(|r| {
            r.decision.is_none()
                && r.stale_decision.is_none()
                && r.held.is_none()
                && r.markers.is_empty()
                && r.edits.is_empty()
                && r.place_id.is_empty()
                && r.fix_id.is_empty()
                && r.thrown_out_reason.is_none()
        })
        .expect("a plain row");
    let text = |f: &Value, field: &str| f[field].as_str().unwrap_or_default().to_string();
    findings
        .iter()
        .map(|f| {
            let key = text(f, "site_key");
            let decision = latest_on_row(decisions, &key)
                .filter(|d| d.state != DecisionState::EngineRestored)
                .map(|d| DecisionView {
                    id: d.id.clone(),
                    state: d.state.clone(),
                    reason: d.reason.clone(),
                    scope: d.scope.clone(),
                    inherited_from: d.inherited_from.clone(),
                    decided_by: d.decided_by.clone(),
                    decided_at: d.decided_at.clone(),
                    needed_me: None,
                    confirmed_by_client: None,
                    replaces: None,
                });
            SiteRow {
                repo: text(f, "repo"),
                path: text(f, "path"),
                line: usize::try_from(f["line"].as_u64().unwrap_or(1)).unwrap_or(1),
                severity: text(f, "severity"),
                kind: serde_json::from_value(f["kind"].clone()).ok(),
                headline: text(f, "detail"),
                detail: text(f, "detail"),
                snippet: text(f, "snippet"),
                group_path: path_of(&text(f, "rule_id")).to_vec(),
                rule_id: text(f, "rule_id"),
                needs_own_decision: false,
                decision,
                site_key: key,
                ..plain.clone()
            }
        })
        .collect()
}

pub(crate) fn tree(rows: &[SiteRow]) -> TreeView {
    let mut by_rule: BTreeMap<&str, Vec<&SiteRow>> = BTreeMap::new();
    for row in rows {
        by_rule.entry(&row.rule_id).or_default().push(row);
    }
    // One node of each level, as the made-up inspection has them, with nothing decided on it.
    let level = |at: usize| {
        let nodes = &made_up().tree.nodes;
        let mut node = nodes
            .iter()
            .find(|n| {
                let depth = ["cat:", "rule:", "sub:"][at];
                n.id.starts_with(depth) && n.decision.is_none() && !n.thrown_out
            })
            .expect("a node of every level")
            .clone();
        node.summary_edit = None;
        node.why_business_edit = None;
        node.why_technical_edit = None;
        node.flags.clear();
        node
    };
    let counts = |rows: &[&SiteRow]| {
        let decided = rows.iter().filter(|r| r.decision.is_some()).count();
        camerata_api_types::review_view::NodeCountsView {
            sites: rows.len(),
            decided,
            open: rows.len() - decided,
            ..Default::default()
        }
    };
    let mut nodes = Vec::new();
    if !rows.is_empty() {
        let mut root = level(0);
        root.id = "cat:all".to_string();
        root.label = "Everything".to_string();
        root.counts = counts(&rows.iter().collect::<Vec<_>>());
        nodes.push(root);
    }
    for (rule, rows) in by_rule {
        let [root, rule_node, sub_node] = path_of(rule);
        for (at, id, parent, label) in [
            (1, rule_node.clone(), root, rule.to_string()),
            (2, sub_node, rule_node, format!("{rule} everywhere")),
        ] {
            let mut node = level(at);
            node.id = id;
            node.parent = Some(parent);
            node.label = label;
            node.counts = counts(&rows);
            nodes.push(node);
        }
    }
    TreeView {
        run_id: RUN.to_string(),
        group_reviewed: true,
        nodes,
        fix_names: Default::default(),
    }
}

pub(crate) fn shell(rows: &[SiteRow]) -> ReviewShellView {
    let of = |state: DecisionState| {
        let on_row = |r: &&SiteRow| r.decision.as_ref().is_some_and(|d| d.state == state);
        rows.iter().filter(on_row).count()
    };
    let undecided = rows.iter().filter(|r| r.decision.is_none()).count();
    let mut shell = made_up().shell.clone();
    shell.run_id = RUN.to_string();
    shell.counts = ReviewCounts {
        total: rows.len(),
        unresolved: undecided,
        confirmed: of(DecisionState::Confirmed),
        ignored: of(DecisionState::Ignored),
        awaiting_client: rows
            .iter()
            .filter_map(|r| r.decision.as_ref())
            .filter(|d| d.state == DecisionState::Ignored && d.confirmed_by_client.is_none())
            .count(),
        false_positive: of(DecisionState::FalsePositive),
        tech_debt: of(DecisionState::TechDebtNow) + of(DecisionState::TechDebtLater),
        ..ReviewCounts::default()
    };
    shell.lanes.tree_undecided = undecided;
    shell.lanes.escalations = 0;
    shell.lanes.engine_check = 0;
    shell.lanes.engine_check_off = true;
    shell.export_gate = Default::default();
    shell.stale = Default::default();
    shell.audited_shas.clear();
    shell
}

/// The Engine Check with every row of `rows` in its sample, not answered yet.
pub(crate) fn engine_check(rows: &[SiteRow]) -> Value {
    let mut lane = made_up().engine.clone();
    let mut plain = lane.cards[0].clone();
    plain.verdict = None;
    lane.run_id = RUN.to_string();
    lane.off = false;
    lane.drawn = rows.len();
    lane.cards = rows
        .iter()
        .map(|row| camerata_api_types::review_view::EngineCheckCard {
            site: row.clone(),
            ..plain.clone()
        })
        .collect();
    json!(lane)
}

/// The answer to `GET .../review<path>` over `rows`: the shell for a blank path, `/tree` and
/// `/sites?node=`. Anything else is not there.
pub(crate) fn answer(
    path: &str,
    Query(asked): Query<BTreeMap<String, String>>,
    rows: &[SiteRow],
) -> (StatusCode, Json<Value>) {
    let body = match path {
        "" => json!(shell(rows)),
        "tree" => json!(tree(rows)),
        "sites" => {
            let node = asked.get("node").cloned().unwrap_or_default();
            let rows: Vec<SiteRow> = rows
                .iter()
                .filter(|r| r.group_path.contains(&node))
                .cloned()
                .collect();
            json!(SitesPage {
                run_id: RUN.to_string(),
                node,
                total: rows.len(),
                offset: 0,
                rows,
                next_cursor: None,
            })
        }
        _ => return (StatusCode::NOT_FOUND, Json(Value::Null)),
    };
    (StatusCode::OK, Json(body))
}

/// The number on the button or filter with the mark `mark`, such as `data-tab="confirmed"`.
pub(crate) fn number_on(html: &str, mark: &str) -> Option<usize> {
    const COUNT: &str = "-tab-count\">";
    let rest = &html[html.find(mark)?..];
    let digits: String = rest[rest.find(COUNT)? + COUNT.len()..]
        .chars()
        .take_while(|c| *c != '<')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// How many rows the one table has read under a status (`unresolved`, `confirmed`,
/// `false-positive`); `None` while there is no table.
pub(crate) fn under(html: &str, status: &str) -> Option<usize> {
    number_on(html, &format!("data-tab=\"{status}\""))
}

/// The review routes on a `wiremock` server: the shell, the tree and the rows that `rows` gives at
/// the time of the read.
struct Routes<F>(F);

impl<F: Fn() -> Vec<SiteRow> + Send + Sync> wiremock::Respond for Routes<F> {
    fn respond(&self, request: &wiremock::Request) -> wiremock::ResponseTemplate {
        let part = request
            .url
            .path()
            .rsplit("/review")
            .next()
            .unwrap_or_default();
        let asked = Query(request.url.query_pairs().into_owned().collect());
        let (status, Json(body)) = answer(part.trim_start_matches('/'), asked, &(self.0)());
        wiremock::ResponseTemplate::new(status.as_u16()).set_body_json(body)
    }
}

/// Mount [`Routes`] for whichever project is asked for.
pub(crate) async fn serve(
    server: &wiremock::MockServer,
    rows: impl Fn() -> Vec<SiteRow> + Send + Sync + 'static,
) {
    use wiremock::matchers::{method, path_regex};
    wiremock::Mock::given(method("GET"))
        .and(path_regex("^/api/projects/[^/]+/review(/tree|/sites)?$"))
        .respond_with(Routes(rows))
        .mount(server)
        .await;
}

/// Put the cursor on the first row of `rule` with this key.
pub(crate) fn go_to(dom: &dioxus::prelude::VirtualDom, key: &str, rule: &str) {
    super::tree::go_to_row(dom, key, rule, &path_of(rule)[2]);
}

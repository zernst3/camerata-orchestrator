//! A shop, the files that describe its database, and a reviewer that answers from a script.

use std::path::PathBuf;
use std::sync::Arc;

use camerata_api_types::app_database::{Comparison, What};
use serde_json::{json, Value};

use super::super::super::{compare, of_repo, LeftOut};
use super::*;
use crate::ai_audit::agent_finder::run::compare::OfRun;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{PieceAgent, ScriptStep, ScriptedAgent};
use crate::ai_audit::{FailedPass, UsageMeter};
use crate::onboard::Finding;
use crate::review_tree::SubgroupAllocator;
use crate::scan_ledger::{RuleTier, ScanLedger};
use crate::two_ends::sheet::SHEET_PATH;

pub const SHOP: &str = "acme/shop";
pub const APP: &str = "src/orders.ts";
pub const FIRST: &str = "supabase/migrations/20260101000000_start.sql";
pub const SECOND: &str = "supabase/migrations/20260201000000_change.sql";

/// One fault on each line from 3 to 9: renamed, dropped, missing column; missing table; wrong,
/// missing argument; a needed column left out.
const APP_CODE: &str = "import { createClient } from '@supabase/supabase-js';
const db = createClient(process.env.SUPABASE_URL, process.env.SUPABASE_KEY);
export const shipped = () => db.from('orders').select('id, sent_at');
export const notes = () => db.from('orders').select('note');
export const colours = () => db.from('orders').select('colour');
export const invoices = () => db.from('invoices').select('id');
export const close = (day) => db.rpc('close_day', { p_day: day, p_total: 1, p_sum: 2 });
export const closeOpen = (day) => db.rpc('close_day', { p_day: day });
export const add = () => db.from('orders').insert({ shipped_at: null });
";
const FIRST_SQL: &str = "create table orders (
  id uuid primary key default gen_random_uuid(),
  customer text not null,
  sent_at date,
  note text
);
create function close_day(p_day date, p_total int) returns void
  language sql as $$ select 1 $$;
";
const SECOND_SQL: &str = "alter table orders rename column sent_at to shipped_at;
alter table orders drop column note;
";

pub fn files() -> Vec<(String, String)> {
    let all = [(APP, APP_CODE), (FIRST, FIRST_SQL), (SECOND, SECOND_SQL)];
    all.map(|(p, t)| (p.to_string(), t.to_string())).into()
}

/// The same with `from` in one file replaced by `to`.
pub fn changed(path: &str, from: &str, to: &str) -> Vec<(String, String)> {
    let mut all = files();
    for (own, text) in &mut all {
        if own == path {
            assert!(text.contains(from), "{path} has {from}");
            *text = text.replace(from, to);
        }
    }
    all
}

fn query(of: &str, names: &[&str]) -> Value {
    json!({ "of": of, "names": names, "all": true })
}

pub fn schema(path: &str, line: usize, end_line: usize) -> Value {
    json!({ "path": format!("1-shop/{path}"), "line": line, "end_line": end_line })
}

/// What a reviewer that reads the code right writes for a difference.
pub fn right_answer(n: usize, d: &Difference) -> Value {
    let (what, name) = (d.what, d.name.as_deref().unwrap_or(""));
    let (of, there) = (d.of.name.as_str(), &d.schema);
    let query = match (what, name) {
        (What::Table | What::Function, _) => query(of, &["id"]),
        (What::ArgumentLeftOut, _) => query(of, &["p_day"]),
        (What::ColumnLeftOut, _) => query(of, &["shipped_at"]),
        (_, name) => query(of, &["id", name]),
    };
    let there = there.as_ref();
    let schema = there.map(|s| schema(&s.place.path, s.place.line, s.place.end_line));
    json!({
        "n": n, "query": query, "schema": schema, "answer": "differ",
        "why": "the schema files show it", "severity": "high",
    })
}

pub fn read(path: &str) -> ScriptStep {
    ScriptStep::Read {
        path: path.to_string(),
        first_line: 1,
        count: 2000,
    }
}

/// The steps of a careful reviewer that writes `answers`: it reads the questions, searches for
/// each name and answers.
pub fn careful(names: &[&str], answers: &[Value]) -> Vec<ScriptStep> {
    let mut steps = vec![read(SHEET_PATH)];
    steps.extend(names.iter().map(|n| ScriptStep::Grep(n.to_string())));
    steps.push(ScriptStep::Write {
        path: "_camerata/out/answers-1.json".to_string(),
        text: serde_json::to_string(answers).unwrap(),
    });
    steps
}

/// What code finds in `files`.
pub async fn compared(files: &[(String, String)]) -> AppDatabase {
    let none = Vec::new();
    let left_out = LeftOut {
        files: [("not read", &none); 7],
        read_here: Vec::new(),
    };
    let mut both = AppDatabase::default();
    let read = of_repo(files, &[], &left_out).await;
    both.repos.insert(SHOP.to_string(), read);
    compare(&mut both);
    both
}

pub fn done(both: &AppDatabase) -> &Comparison {
    both.comparison.as_ref().unwrap().read().unwrap()
}

/// A careful reviewer of `files` whose answers are right, after `change`.
pub async fn reviewer(files: &[(String, String)], change: impl Fn(&mut [Value])) -> ScriptedAgent {
    let both = compared(files).await;
    let differences = &done(&both).differences;
    let answers = (1..).zip(differences).map(|(n, d)| right_answer(n, d));
    let mut answers: Vec<Value> = answers.collect();
    change(&mut answers);
    let names: Vec<&str> = differences.iter().map(review::name_of).collect();
    ScriptedAgent::new(careful(&names, &answers))
}

/// What the step leaves behind.
pub struct After {
    pub both: AppDatabase,
    pub findings: Vec<Finding>,
    pub failed: Vec<FailedPass>,
    pub ledger: ScanLedger,
}

pub async fn run(
    files: Vec<(String, String)>,
    agent: impl PieceAgent + 'static,
    findings: Vec<Finding>,
) -> After {
    let controls = crate::cost_cap::RunControls::default();
    run_with(files, agent, findings, controls, true, 0.0).await
}

/// The step in a run that has spent `spent` US dollars before it.
pub async fn run_with(
    files: Vec<(String, String)>,
    agent: impl PieceAgent + 'static,
    mut findings: Vec<Finding>,
    controls: crate::cost_cap::RunControls,
    with_rule: bool,
    spent: f64,
) -> After {
    let mut both = compared(&files).await;
    let mut ledger = ScanLedger::new();
    if with_rule {
        ledger.record_rule(SHOP, RULE, RuleTier::Semantic, true, None, 1, 0);
    }
    let repos = [Inspected {
        repo: SHOP.to_string(),
        files,
        root: PathBuf::from("/nowhere"),
    }];
    let meter = Arc::new(UsageMeter::with_controls(controls.clone()));
    if spent > 0.0 {
        crate::two_ends::in_scan::test_support::spend(&meter, spent);
    }
    let llm = crate::llm::Llm::for_backend(crate::llm::Backend::Api, None);
    let (mut failed, mut nodes) = (Vec::new(), Vec::new());
    let mut groups = SubgroupAllocator::new();
    let mut scan = InScan {
        run: OfRun {
            llm: &llm,
            controls: &controls,
            backend: &crate::llm::BackendResolution::Api,
            meter: &meter,
        },
        corpus: None,
        findings: &mut findings,
        ledger: &mut ledger,
        failed: &mut failed,
        nodes: &mut nodes,
        groups: &mut groups,
    };
    with_agent_override(Arc::new(agent), look_again(&mut both, &repos, &mut scan)).await;
    After {
        both,
        findings,
        failed,
        ledger,
    }
}

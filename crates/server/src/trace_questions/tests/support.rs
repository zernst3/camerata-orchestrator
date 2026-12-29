//! Small repositories in which a job, a helper or a route trusts what it is handed, and an agent
//! that answers from a script.

use std::sync::Arc;

use serde_json::{json, Value};

use super::super::in_scan::{trace, Line};
use super::super::record::Traced;
use super::readers::WithSecond;
use crate::ai_audit::agent_finder::reply::{
    FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use crate::ai_audit::agent_finder::run::compare::OfRun;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{PieceAgent, ScriptStep, ScriptedAgent};
use crate::ai_audit::{FailedPass, UsageMeter};
use crate::cost_cap::RunControls;
use crate::llm::{Backend, BackendResolution};
use crate::more_ends::Repo;
use crate::onboard::Finding;
use crate::review_tree::SubgroupAllocator;
use crate::scan_ledger::ScanLedger;
use crate::two_ends::in_scan::InScan;

pub const SHOP: &str = "acme/shop";
pub const JOB: &str = "src/jobs/clean.ts";
/// The job deletes whatever path its event names. The event arrives on line 4, the path is used on
/// line 6.
pub const JOB_CODE: &str = "import { inngest } from '../client';
export const clean = inngest.createFunction(
  { id: 'clean' },
  { event: 'file/uploaded' },
  async ({ event }) => {
    await storage.remove(event.data.path);
  },
);
";
/// Sends the event with a path from the database, on line 3.
pub const SAFE_CODE: &str = "export async function finish(id: string) {
  const row = await db.files.find(id);
  await inngest.send({ name: 'file/uploaded', data: { path: row.path } });
}
";
/// Sends the event with a path from the request, on line 2.
pub const UNSAFE_CODE: &str = "export async function again(req: Request) {
  await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });
}
";

pub type Files<'a> = &'a [(&'a str, &'a str)];

/// An unsure row of the job in the shop.
pub fn open_row() -> Finding {
    open_at(
        JOB,
        6,
        "The senders of this event are outside this part, so whether anybody can choose the path \
         is not settled.",
    )
}

pub fn open_at(path: &str, line: usize, why: &str) -> Finding {
    let mut f = Finding {
        repo: SHOP.to_string(),
        path: path.to_string(),
        line,
        rule_id: "ARCH-BOUNDARY-VALIDATION-1".to_string(),
        severity: "medium".to_string(),
        detail: "The job deletes any path it is handed \u{2014} It passes the path on unchecked."
            .to_string(),
        snippet: "code".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        needs_review: true,
        ..Finding::default()
    };
    for (key, value) in [
        (FINDER_PIECE_CAPTURE, "src#1"),
        (FINDER_PROBLEM_CAPTURE, "1"),
        (FINDER_SURE_CAPTURE, "unsure"),
        (FINDER_UNSURE_WHY_CAPTURE, why),
    ] {
        f.captures.insert(key.to_string(), value.to_string());
    }
    f
}

/// A supplier as the agent writes it.
pub fn supplier(path: &str, line: usize, quote: &str, from: &str) -> Value {
    json!({ "path": path, "line": line, "quote": quote, "from": from,
            "how": "the value it was given there" })
}

/// `supplier` behind a check, a signature or a login at a line of the same file.
pub fn behind(mut supplier: Value, kind: &str, line: usize, quote: &str) -> Value {
    supplier["between"] =
        json!([{ "kind": kind, "path": supplier["path"], "line": line, "quote": quote }]);
    supplier
}

pub fn safe(path: &str) -> Value {
    supplier(path, 3, "data: { path: row.path }", "app")
}

pub fn unsafe_one(path: &str) -> Value {
    supplier(path, 2, "data: { path: req.body.path }", "outside")
}

fn answer(suppliers: &[Value], rest: Value) -> Value {
    let mut answer = json!({
        "n": 1, "value": "the path in the event",
        "reached_by": [{ "kind": "event", "name": "file/uploaded" }],
        "suppliers": suppliers, "others_can_send": "no",
    });
    for (key, value) in rest.as_object().unwrap() {
        answer[key] = value.clone();
    }
    answer
}

pub fn no_fault(suppliers: &[Value]) -> Value {
    let why = "every sender takes the path from the row it stored";
    answer(suppliers, json!({ "answer": "no_fault", "why": why }))
}

pub fn fault(suppliers: &[Value], severity: &str) -> Value {
    let why = "anybody can have a file of somebody else deleted";
    let rest = json!({ "answer": "fault", "why": why, "severity": severity });
    answer(suppliers, rest)
}

pub fn cannot_tell(suppliers: &[Value], high: &str) -> Value {
    let rest = json!({
        "answer": "cannot_tell", "why": "no sender stands in the code",
        "others_can_send": "unknown",
        "to_check": {
            "what": "who may send the event",
            "where": "the keys of the event service in its dashboard",
            "answers": [
                { "when": "somebody outside can send the event",
                  "because": "the job then deletes any file they name", "severity": high },
                { "when": "only the app holds the key", "because": "", "severity": "none" },
            ],
        },
    });
    answer(suppliers, rest)
}

pub fn with(mut answer: Value, key: &str, value: Value) -> Value {
    answer[key] = value;
    answer
}

pub fn writes(answers: &[Value]) -> Vec<ScriptStep> {
    vec![ScriptStep::Write {
        path: "_camerata/out/answers-1.json".to_string(),
        text: serde_json::to_string(answers).unwrap(),
    }]
}

/// An agent that gives these answers, and the same again when it is asked once more.
pub fn says(answers: &[Value]) -> ScriptedAgent {
    ScriptedAgent::new(writes(answers)).with_again(writes(answers))
}

/// What the step leaves behind.
pub struct After {
    pub findings: Vec<Finding>,
    pub discarded: Vec<Finding>,
    pub failed: Vec<FailedPass>,
    pub ledger: ScanLedger,
    pub lines: Vec<Line>,
    pub meter: Arc<UsageMeter>,
}

impl After {
    /// Why the first row stayed open.
    pub fn open(&self) -> &str {
        self.lines[0].rows[0]
            .left
            .as_ref()
            .expect("nothing settled")
    }

    /// What is noted at the row that was thrown out.
    pub fn traced_away(&self) -> Traced {
        Traced::of(&self.discarded[0]).expect("a record")
    }

    pub fn traced(&self) -> &Traced {
        self.lines[0].rows[0].traced.as_ref().expect("settled")
    }
}

pub async fn run(
    files: Files<'_>,
    findings: Vec<Finding>,
    agent: impl PieceAgent + 'static,
) -> After {
    let controls = RunControls::default();
    run_with(&[(SHOP, files)], findings, agent, controls, None, 0.0).await
}

/// The checks that the examples call without showing them. The step counts a check only when it finds
/// its code.
const CHECKS: &[(&str, &str)] = &[
    ("ROOT", "export const ROOT = '/srv/files';"),
    ("KINDS", "export const KINDS = ['a', 'b'];"),
    (
        "bodySchema",
        "export const bodySchema = z.object({ id: z.string().uuid(), path: z.enum(['a', 'b']) });",
    ),
    ("pathSchema", "export const pathSchema = z.string().regex(/^[a-z]+$/);"),
    ("isOwnPath", "export const isOwnPath = (path) => path.startsWith(ROOT);"),
    ("checkPath", "export const checkPath = (path) => path.startsWith(ROOT);"),
    ("isAllowed", "export const isAllowed = (kind) => KINDS.includes(kind);"),
    (
        "assertOwnPath",
        "export function assertOwnPath(path) {\n  if (!path.startsWith(ROOT)) throw new Error('no');\n}",
    ),
    ("KEY", "export const KEY = process.env.HOOK_KEY;"),
    (
        "sign",
        "export const sign = (body) => createHmac('sha256', process.env.HOOK_SECRET).update(body).digest('hex');",
    ),
    (
        "verifySignature",
        "export const verifySignature = (sent, body) => timingSafeEqual(sent, sign(body));",
    ),
];

/// The files with a file of the checks and constants they use and nobody defines.
fn with_checks(files: Vec<(String, String)>) -> Vec<(String, String)> {
    let has = |text: String| files.iter().any(|(_, code)| code.contains(&text));
    // `verifySignature` asks `sign`.
    let signs = has("verifySignature(".to_string());
    let missing = CHECKS.iter().filter(|(name, _)| {
        let is_constant = *name == name.to_uppercase();
        (is_constant
            || signs && *name == "sign"
            || has(format!("{name}("))
            || has(format!("{name}.")))
            && !has(format!("function {name}"))
            && !has(format!("const {name}"))
    });
    let code: Vec<&str> = missing.map(|(_, code)| *code).collect();
    let own = (!code.is_empty()).then(|| ("src/own-checks.ts".to_string(), code.join("\n")));
    files.into_iter().chain(own).collect()
}

pub fn owned(files: Files<'_>) -> Vec<(String, String)> {
    let files = files.iter();
    files.map(|(p, t)| (p.to_string(), t.to_string())).collect()
}

/// The step over several repositories, in a run that has spent `spent` US dollars before it.
pub async fn run_with(
    repos: &[(&str, Files<'_>)],
    findings: Vec<Finding>,
    agent: impl PieceAgent + 'static,
    controls: RunControls,
    corpus: Option<&camerata_rules::RuleSet>,
    spent: f64,
) -> After {
    let api = BackendResolution::Api;
    run_on(&api, repos, findings, agent, controls, corpus, spent).await
}

/// The same on one of the two backends.
pub async fn run_on(
    backend: &BackendResolution,
    repos: &[(&str, Files<'_>)],
    mut findings: Vec<Finding>,
    agent: impl PieceAgent + 'static,
    controls: RunControls,
    corpus: Option<&camerata_rules::RuleSet>,
    spent: f64,
) -> After {
    let repos = repos.iter();
    let repos =
        repos.map(|(name, files)| (name.to_string(), Repo::whole(with_checks(owned(files)))));
    let meter = Arc::new(UsageMeter::with_controls(controls.clone()));
    if spent > 0.0 {
        crate::two_ends::in_scan::test_support::spend(&meter, spent);
    }
    let of_the_model = match backend {
        BackendResolution::Cli => Backend::Cli,
        _ => Backend::Api,
    };
    let llm = crate::llm::Llm::for_backend(of_the_model, None);
    let (mut failed, mut nodes, mut discarded) = (Vec::new(), Vec::new(), Vec::new());
    let mut ledger = ScanLedger::new();
    let mut groups = SubgroupAllocator::new();
    let mut scan = InScan {
        run: OfRun {
            llm: &llm,
            controls: &controls,
            backend,
            meter: &meter,
        },
        corpus,
        findings: &mut findings,
        ledger: &mut ledger,
        failed: &mut failed,
        nodes: &mut nodes,
        groups: &mut groups,
    };
    let step = trace(repos.collect(), &mut discarded, &mut scan);
    let lines = with_agent_override(Arc::new(WithSecond(agent)), step).await;
    After {
        findings,
        discarded,
        failed,
        ledger,
        lines,
        meter,
    }
}

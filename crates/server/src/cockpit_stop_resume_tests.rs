//! The app's path after a stop (#567): a spend-limit stop (the cost checkpoint's pause) and a
//! credit stop of an inspection started from the app, then "Run what remains" through the app's
//! own routes. The agent finder runs on a scripted stand-in agent that charges a fixed amount for
//! each piece and records every piece it is asked to review; the fake `claude` of
//! [`crate::cockpit_resume_tests`] plays the stages after the finder. No live or paid model call.
//!
//! The synthetic repository has three folders of about 216 KB each, so the finder cuts it into
//! three pieces (`alpha`, `beta`, `gamma`) and reviews them one at a time (the command line
//! backend has one piece in flight), then the joints between them.

use std::sync::{Arc, Mutex};

use super::*;
use crate::ai_audit::agent_finder::{
    AgentRun, FollowUp, PieceAgent, PieceLimits, Room, ScriptStep, ScriptedAgent, TurnUsage,
};
use crate::cockpit_resume_tests::{body_json, finished, FAKE_CLAUDE};
use axum::extract::Query;

/// The provider's own words when the account is out of credit.
const CREDIT: &str =
    "Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing.";

/// What one piece costs, and the joints call. A piece costs more than the pre-flight estimate of
/// one (about $3.87 for this repository), so an inspection that passes its pre-flight projection
/// can still be paused by what its first piece cost (#635).
const PIECE_USD: f64 = 6.0;
const JOINTS_USD: f64 = 0.5;

/// A stand-in piece agent that does a complete review of whatever room it is given: it reads
/// every piece file in full, finds nothing, answers every rule of the checklist clean and writes
/// its card. It records the first folder of each piece it is asked to run (`joints` for the joints
/// call). While `credit_out_for` names a folder, a run of that folder's piece fails the way the
/// provider refuses an account with no credit, before anything is paid.
#[derive(Clone, Default)]
pub(crate) struct StandIn {
    seen: Arc<Mutex<Vec<String>>>,
    /// The ways it counts: a rule, one of its options and the text of a line that follows it.
    ways: Vec<(&'static str, &'static str, &'static str)>,
    /// The problem it reports on each line with this text, and the rules it cites it to, each with
    /// whether the rule's own text names the fault.
    problem: Option<(&'static str, Vec<(&'static str, bool)>)>,
    /// Whether it lists the calls and the addresses, and answers what the comparison of the two asks.
    lists_both_ends: bool,
    credit_out_for: Arc<Mutex<Option<String>>>,
    /// The pieces whose brief asks for a text for each place.
    asked_for_texts: Arc<Mutex<Vec<String>>>,
}

impl StandIn {
    pub(crate) fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }

    /// The piece of `folder` fails as a call does once the credit is used up, or none does.
    pub(crate) fn credit_out_for(&self, folder: Option<&str>) {
        *self.credit_out_for.lock().unwrap() = folder.map(str::to_string);
    }

    /// A stand-in that also counts, for `rule`, the lines that follow each option.
    pub(crate) fn counting(rule: &'static str, ways: &[(&'static str, &'static str)]) -> Self {
        let ways = ways.iter().map(|(option, line)| (rule, *option, *line));
        Self {
            ways: ways.collect(),
            ..Self::default()
        }
    }

    /// And, for another `rule`, the lines that follow each of its options.
    pub(crate) fn and_counting(
        mut self,
        rule: &'static str,
        ways: &[(&'static str, &'static str)],
    ) -> Self {
        let ways = ways.iter().map(|(option, line)| (rule, *option, *line));
        self.ways.extend(ways);
        self
    }

    /// And that reports a critical problem on each line with the text `line`, under each of `rules`:
    /// the rule, and whether its own text names the fault.
    pub(crate) fn and_reporting(
        mut self,
        line: &'static str,
        rules: &[(&'static str, bool)],
    ) -> Self {
        self.problem = Some((line, rules.to_vec()));
        self
    }

    /// And that lists each `api.post("/address")` as a call of the app and each
    /// `app.post("/address")` as an address of its server. A call goes to the app's own server or, with
    /// `API_URL` on its line, to the one that this setting names. The names in `({ due })` are what the
    /// call reads and what the server gives. The address of `api.post(address())` is not shown. A call with
    /// `.then(give)` gives the whole answer on, so not all names that the app reads are shown.
    pub(crate) fn and_listing_both_ends(mut self) -> Self {
        self.lists_both_ends = true;
        self
    }

    /// The entries of the lists in the files of the room, and whether each is a call.
    fn both_ends(room: &Room) -> Vec<(bool, serde_json::Value)> {
        let mut found = Vec::new();
        for (path, lines) in room.piece_line_counts() {
            let text = room.read(&path, 1, lines).map(|r| r.text);
            for (i, line) in text.unwrap_or_default().lines().enumerate() {
                // An address that stands in another file.
                let line = line.replace("(paths.remind", "(\"/api/orders/remind\"");
                let line = line.replace("(address(", "(\"/\"");
                for (object, is_call) in [("api.", true), ("app.", false)] {
                    let Some((_, said)) = line.split_once(object) else {
                        continue;
                    };
                    let Some((method, said)) = said.split_once("(\"/") else {
                        continue;
                    };
                    let address = match said.split('"').next().unwrap_or_default() {
                        "" => serde_json::json!({"not_shown": "a helper makes it"}),
                        address => serde_json::json!(format!("/{address}")),
                    };
                    let names = said
                        .split_once("({ ")
                        .and_then(|(_, n)| n.split_once(" })"));
                    let names: Vec<_> = names.map_or(vec![], |(n, _)| n.split(", ").collect());
                    let none = serde_json::json!({"names": [], "all": true});
                    let all = !line.contains(".then(give)");
                    let names = serde_json::json!({"names": names, "all": all});
                    let base = match line.contains("API_URL") {
                        true => serde_json::json!({"setting": "API_URL"}),
                        false => serde_json::json!("same_origin"),
                    };
                    let mut entry = serde_json::json!({
                        "method": method.to_uppercase(), "address": address,
                        "path": path, "line": i + 1, "end_line": i + 1,
                    });
                    let more = match is_call {
                        true => serde_json::json!({
                            "kind": "call", "base": base, "sends": none, "reads": names,
                        }),
                        false => serde_json::json!({
                            "kind": "route", "on": "server", "needs": none, "gives": names,
                        }),
                    };
                    let more = more.as_object().unwrap().clone();
                    entry.as_object_mut().unwrap().extend(more);
                    found.push((is_call, entry));
                }
            }
        }
        found
    }

    /// The line that reads one of the `names` from an order: `order.due`.
    fn read_at(room: &Room, names: &[serde_json::Value]) -> Option<serde_json::Value> {
        let mut names = names.iter().filter_map(|n| n.as_str());
        names.find_map(|name| {
            let read = format!("order.{name}");
            room.piece_line_counts()
                .into_iter()
                .find_map(|(path, lines)| {
                    let text = room.read(&path, 1, lines).ok()?.text;
                    let at = text.lines().position(|line| line.contains(&read))?;
                    Some(serde_json::json!({"path": path, "line": at + 1}))
                })
        })
    }

    /// The second look at each call that no address answers, or that reads a name the server does not
    /// give.
    fn second_look(room: &Room) -> Vec<ScriptStep> {
        let (calls, routes): (Vec<_>, Vec<_>) =
            Self::both_ends(room).into_iter().partition(|(is, _)| *is);
        let names = |list: &serde_json::Value| list["names"].as_array().unwrap().clone();
        let lacks = |call: &serde_json::Value, route: &serde_json::Value| {
            let given = names(&route["gives"]);
            names(&call["reads"]).iter().any(|n| !given.contains(n))
        };
        let differs = |call: &serde_json::Value| {
            let is_same = |r: &serde_json::Value| {
                (&r["method"], &r["address"]) == (&call["method"], &call["address"])
            };
            let there: Vec<_> = routes.iter().filter(|(_, r)| is_same(r)).collect();
            match there.is_empty() {
                true => Some(routes[0].1.clone()),
                false => there
                    .iter()
                    .find(|(_, r)| lacks(call, r))
                    .map(|(_, r)| r.clone()),
            }
        };
        let found = calls.iter();
        let found: Vec<_> = found
            .filter(|(_, call)| call["address"].is_string())
            .filter_map(|(_, call)| Some((call, differs(call)?)))
            .collect();
        assert!(!found.is_empty(), "a call that does not fit");
        let answers: Vec<_> = (1..)
            .zip(&found)
            .map(|(n, (call, server))| {
                let given = names(&server["gives"]);
                let mut lacking = names(&call["reads"]);
                lacking.retain(|n| !given.contains(n));
                serde_json::json!({
                    "n": n, "call": {
                        "method": call["method"], "address": call["address"],
                        "reads": call["reads"], "read_at": Self::read_at(room, &lacking),
                    },
                    "server": server, "answer": "differ", "why": "the server does not have it",
                    "severity": "medium",
                })
            })
            .collect();
        let mut steps = vec![ScriptStep::Read {
            path: crate::two_ends::sheet::SHEET_PATH.to_string(),
            first_line: 1,
            count: 1_000,
        }];
        steps.extend(found.iter().map(|(call, _)| {
            let word = call["address"].as_str().unwrap().rsplit('/').next();
            ScriptStep::Grep(word.unwrap().to_string())
        }));
        steps.push(ScriptStep::Write {
            path: "_camerata/out/answers-1.json".to_string(),
            text: serde_json::Value::Array(answers).to_string(),
        });
        steps
    }

    /// The problems of the room's files, and what they are cited to.
    fn problems_seen(&self, room: &Room) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
        let (mut problems, mut citations) = (Vec::new(), Vec::new());
        let Some((needle, rules)) = &self.problem else {
            return (problems, citations);
        };
        for (path, lines) in room.piece_line_counts() {
            let text = room.read(&path, 1, lines).map(|r| r.text);
            for (i, line) in text.unwrap_or_default().lines().enumerate() {
                let Some(at) = line.find(needle) else {
                    continue;
                };
                let n = problems.len() + 1;
                problems.push(serde_json::json!({
                    "n": n, "path": path, "line": i + 1, "end_line": i + 1,
                    "severity": "critical", "title": "The fault the rule names",
                    "code": &line[at..], "what": "This line does what the rule warns of.",
                    "why": "It harms the people who use the app.", "fix": "Take the line out.",
                    "sure": "yes", "effort": "low", "label": "a named fault",
                }));
                for (rule, is_named) in rules {
                    citations.push(serde_json::json!({
                        "n": n, "rule": rule, "severity": "critical", "named_fault": is_named,
                    }));
                }
            }
        }
        (problems, citations)
    }

    /// The options of `rule` that lines of the room's files follow, with every such line.
    fn options_seen(&self, room: &Room, rule: &str) -> Vec<serde_json::Value> {
        let lines_with = |needle: &str| -> Vec<serde_json::Value> {
            let mut places = Vec::new();
            for (path, lines) in room.piece_line_counts() {
                let text = room.read(&path, 1, lines).map(|r| r.text);
                for (i, line) in text.unwrap_or_default().lines().enumerate() {
                    if line.contains(needle) {
                        places.push(serde_json::json!({"path": path, "line": i + 1}));
                    }
                }
            }
            places
        };
        let of_the_rule = self.ways.iter().filter(|(id, _, _)| *id == rule);
        of_the_rule
            .map(|(_, option, needle)| (option, lines_with(needle)))
            .filter(|(_, places)| !places.is_empty())
            .map(|(option, places)| {
                serde_json::json!({"id": option, "count": places.len(), "places": places})
            })
            .collect()
    }

    fn key(room: &Room) -> String {
        if room.extra_files().is_empty() {
            room.piece_files()
                .first()
                .and_then(|p| p.split('/').next())
                .unwrap_or_default()
                .to_string()
        } else {
            "joints".to_string()
        }
    }

    /// The rule ids the room's checklist asks about (`## RULE-ID: title`).
    fn checklist_rules(room: &Room) -> Vec<String> {
        let text = room
            .read("_camerata/checklist.md", 1, 2_000)
            .map(|r| r.text)
            .unwrap_or_default();
        text.lines()
            .filter_map(|l| l.split_once('\t').map(|(_, rest)| rest))
            .filter_map(|l| l.strip_prefix("## "))
            .filter_map(|l| l.split_once(": ").map(|(id, _)| id.trim().to_string()))
            .collect()
    }

    fn script(&self, room: &Room) -> (Vec<ScriptStep>, f64) {
        let out = |file: &str, text: String| ScriptStep::Write {
            path: format!("_camerata/out/{file}"),
            text,
        };
        let asked = crate::two_ends::sheet::SHEET_PATH;
        if room.extra_files().iter().any(|path| *path == asked) {
            return (Self::second_look(room), JOINTS_USD);
        }
        if !room.extra_files().is_empty() {
            return (
                vec![
                    out("problems-1.json", "[]".to_string()),
                    out("leads-answers.json", "[]".to_string()),
                ],
                JOINTS_USD,
            );
        }
        let mut steps = Vec::new();
        for (path, lines) in room.piece_line_counts() {
            let mut first = 1;
            while first <= lines {
                steps.push(ScriptStep::Read {
                    path: path.clone(),
                    first_line: first,
                    count: 1_000,
                });
                first += 1_000;
            }
        }
        let place = room.piece_files().first().cloned().unwrap_or_default();
        let (problems, citations) = self.problems_seen(room);
        let answers: Vec<serde_json::Value> = Self::checklist_rules(room)
            .iter()
            .map(|id| {
                let of_the_rule = citations.iter().filter(|c| c["rule"] == id.as_str());
                let numbers: Vec<_> = of_the_rule.map(|c| c["n"].clone()).collect();
                let options = self.options_seen(room, id);
                if !numbers.is_empty() {
                    return serde_json::json!({
                        "rule": id, "answer": "problems", "problems": numbers, "options": options,
                    });
                }
                serde_json::json!({
                    "rule": id, "answer": "clean", "places": [{"path": place, "line": 1}],
                    "options": options,
                })
            })
            .collect();
        let problems = serde_json::Value::Array(problems);
        steps.push(out("problems-1.json", problems.to_string()));
        steps.push(out(
            "checklist.json",
            serde_json::json!({"citations": citations, "answers": answers}).to_string(),
        ));
        steps.push(out(
            "card.md",
            "Entry points: none. It trusts its callers.".to_string(),
        ));
        steps.push(out("unread.json", "[]".to_string()));
        if self.lists_both_ends {
            let lists = Self::both_ends(room).into_iter().map(|(_, entry)| entry);
            let lists = serde_json::Value::Array(lists.collect());
            steps.push(out("app-server-1.json", lists.to_string()));
        }
        (steps, PIECE_USD)
    }
}

#[async_trait::async_trait]
impl PieceAgent for StandIn {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let key = Self::key(room);
        self.seen.lock().unwrap().push(key.clone());
        if brief.contains("`left_out`") {
            self.asked_for_texts.lock().unwrap().push(key.clone());
        }
        if self.credit_out_for.lock().unwrap().as_deref() == Some(key.as_str()) {
            anyhow::bail!("{CREDIT}");
        }
        let (steps, cost) = self.script(room);
        ScriptedAgent::new(steps)
            .with_usage(TurnUsage {
                input_tokens: 1_000,
                output_tokens: 100,
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                cost_usd: Some(cost),
            })
            .run(room, brief, limits)
            .await
    }

    async fn follow_up(
        &self,
        room: &Room,
        _prior: &AgentRun,
        turn: &FollowUp,
        _limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        anyhow::bail!(
            "the stand-in did a complete review of {}, so no follow-up was expected: {}",
            Self::key(room),
            turn.message
        )
    }
}

/// An app inspection of the synthetic repository on the agent finder, ready to be started.
pub(crate) struct Rig {
    _root: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
    pub(crate) state: AppState,
    pub(crate) project_id: String,
    pub(crate) agent: StandIn,
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(crate::test_git::DETERMINISTIC_GIT)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
}

/// Three folders of about 216 KB each: more than one piece's target together, so three pieces.
fn stage_repo(dest: &std::path::Path) {
    for folder in ["alpha", "beta", "gamma"] {
        let dir = dest.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let text: String = (1..=2_700)
            .map(|i| format!("pub fn {folder}_item_{i:05}() -> u64 {{ {i} * 7 + 11 }} // acme-fixture line\n"))
            .collect();
        std::fs::write(dir.join("lib.rs"), text).unwrap();
    }
    git(dest, &["init", "-q", "-b", "main"]);
    git(
        dest,
        &["config", "user.email", "stop-resume-test@camerata.local"],
    );
    git(dest, &["config", "user.name", "Stop Resume Test"]);
    git(dest, &["add", "."]);
    git(dest, &["commit", "-q", "-m", "fixture"]);
}

pub(crate) fn rig() -> Rig {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    let state_dir = root.path().join("state");
    let repo = root.path().join("repo");
    for d in [&bin, &state_dir, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    {
        use std::os::unix::fs::PermissionsExt;
        let claude = bin.join("claude");
        std::fs::write(&claude, FAKE_CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    stage_repo(&repo);
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut guards = vec![
        camerata_test_env::EnvGuard::set("PATH", &path),
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &state_dir),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        camerata_test_env::EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
        camerata_test_env::EnvGuard::set("FAKE_LOG", root.path().join("calls.log")),
        camerata_test_env::EnvGuard::set(
            crate::efficiency::EFFICIENCY_ENV,
            "terse_output=off,warm_schedule=off",
        ),
    ];
    // Anything that would leave the machine goes to a closed local port instead.
    guards.extend(camerata_test_env::net::no_way_out());
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Stop and resume", vec!["acme/three".to_string()])
        .unwrap();
    state
        .projects
        .set_backend(&project.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    state
        .projects
        .set_client_engagement(&project.id, false, false)
        .unwrap();
    state
        .settings
        .set_repo_path("acme/three", Some(repo.to_string_lossy().into_owned()));
    let project = state.projects.get(&project.id).unwrap();
    state
        .projects
        .set_review_settings(
            &project.id,
            camerata_api_types::project::ReviewSettings {
                finder: camerata_api_types::project::ProjectFinder::Agent,
                ..project.review
            },
        )
        .unwrap()
        .unwrap();
    Rig {
        _root: root,
        _guards: guards,
        state,
        project_id: project.id,
        agent: StandIn::default(),
    }
}

pub(crate) fn request(max_cost_usd: Option<f64>) -> AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/three"],
        "rules": [{
            "id": "unchecked-input",
            "directive": "Every input must be checked before it is used.",
        }],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": true,
        "run_deterministic": false,
        "max_cost_usd": max_cost_usd,
    }))
    .unwrap()
}

impl Rig {
    fn agent(&self) -> Arc<dyn PieceAgent> {
        Arc::new(self.agent.clone())
    }

    /// Start an inspection from the app, as the scan button does; the job's final state.
    pub(crate) async fn start(&self, max_cost_usd: Option<f64>) -> crate::jobs::JobState {
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            self.agent(),
            start_audit_job(
                &self.state,
                request(max_cost_usd),
                AuditJobOptions::default(),
            ),
        )
        .await;
        finished(&self.state, &job_id).await
    }

    /// `POST /api/inspections/:id/resume`, as the app's Start button sends it. `Ok` is the
    /// resume job's final state; `Err` is the refusal's status and words.
    async fn resume(
        &self,
        run_id: &str,
        max_cost_usd: Option<f64>,
    ) -> Result<crate::jobs::JobState, (StatusCode, String)> {
        let resp = crate::ai_audit::agent_finder::run::with_agent_override(
            self.agent(),
            run_resume_start(
                State(self.state.clone()),
                Path(run_id.to_string()),
                Query(ResumeQuery { max_cost_usd }),
            ),
        )
        .await
        .into_response();
        let status = resp.status();
        let body = body_json(resp).await;
        if status != StatusCode::OK {
            return Err((
                status,
                body["error"].as_str().unwrap_or_default().to_string(),
            ));
        }
        let job_id = body["job_id"].as_str().unwrap().to_string();
        Ok(finished(&self.state, &job_id).await)
    }

    async fn plan(&self, run_id: &str) -> serde_json::Value {
        let resp = run_resume_plan(State(self.state.clone()), Path(run_id.to_string()))
            .await
            .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        body_json(resp).await
    }

    pub(crate) fn last_scan(&self) -> crate::onboard::ScanReport {
        self.state
            .get_last_scan(&self.project_id)
            .expect("the inspection is the project's last scan")
    }
}

/// The stack of a tokio runtime worker (tokio's default, which the app's runtime keeps) and of a
/// spawned Rust thread. Never raised: a test runs on what production gives the job.
pub(crate) const WORKER_STACK: usize = 2 * 1024 * 1024;

/// Run `fut` on a multi-thread runtime whose workers have the 2 MiB stack production gives them,
/// from a waiting thread with the same stack. A job runs the whole pipeline on a worker as one
/// chain of futures; its body and stages are boxed (#738), and the resume path starts the same
/// job body (`start_audit_job`), so a fresh job and "Run what remains" both fit (#991). An
/// overflow aborts the test binary, so a regression shows as a crashed run.
pub(crate) fn on_runtime_workers<F: std::future::Future<Output = ()> + Send + 'static>(fut: F) {
    std::thread::Builder::new()
        .name("runtime-workers".to_string())
        .stack_size(WORKER_STACK)
        .spawn(move || {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_stack_size(WORKER_STACK)
                .enable_all()
                .build()
                .unwrap()
                .block_on(fut);
        })
        .unwrap()
        .join()
        .expect("the work finishes on 2 MiB runtime workers");
}

fn client_export_locked(report: &crate::onboard::ScanReport) -> bool {
    let client = crate::report_export::ReportOptions {
        internal: false,
        ..Default::default()
    };
    crate::report_export::require_complete_run(report, &client).is_err()
}

fn pieces_of(seen: &[String], key: &str) -> usize {
    seen.iter().filter(|s| s.as_str() == key).count()
}

/// A spend-limit stop of an app inspection: the pre-flight projection (three pieces at about
/// $3.87, the joints, the rule fit judge and the duplicate check, about $14.11) is under the $15
/// approved, so the first piece runs; it costs $6, and the cost checkpoint pauses the run before
/// the second piece (spent $6, two pieces left, projected over the $15 approved). The pause keeps the export
/// locked and the plan says what remains. A resume at a raised limit that is still under the
/// projection pauses again before any new piece, as the command line does. A resume at a limit
/// that covers it runs only the two unfinished pieces and the joints, and the lock lifts.
#[test]
#[serial_test::serial(process_env)]
fn an_app_inspection_paused_by_its_spend_limit_resumes_at_a_raised_limit_and_runs_only_what_remains(
) {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("an_app_inspection_paused_by_its_spend_limit") {
            return;
        }
        let rig = rig();

        // ── The inspection, at a $15 limit: paused before the second piece ──────────────────
        let job = rig.start(Some(15.0)).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_eq!(
            rig.agent.seen(),
            vec!["alpha".to_string()],
            "paused before beta"
        );
        // The job says how many parts there are and how many never started.
        assert_eq!((job.done, job.total, job.not_run), (1, 3, 2), "{job:?}");
        let first = rig.last_scan();
        let run_id = first
            .run_id
            .clone()
            .expect("the inspection was saved as a run");
        assert!(client_export_locked(&first), "the export stays locked");
        let reasons = first.incomplete_reasons();
        assert!(
            reasons
                .iter()
                .any(|r| r.contains(crate::cost_checkpoint::CAUSE_PROJECTED)),
            "{reasons:?}"
        );
        let pause = job
            .cost_checkpoint
            .clone()
            .expect("the job shows the checkpoint");
        assert!(pause.stopped, "{pause:?}");
        assert_eq!(pause.pieces_left, 2, "{pause:?}");

        // ── The plan: what remains and its projected cost, with no refusal ──────────────────
        let plan = rig.plan(&run_id).await;
        assert!(plan["refusal"].is_null(), "{plan}");
        assert_eq!(plan["saved_limit_usd"], 15.0, "{plan}");
        let remaining = plan["estimate"]["remaining"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(!remaining.is_empty(), "{plan}");
        assert!(
            plan["text"]
                .as_str()
                .unwrap_or_default()
                .contains("estimated cost of the remaining work"),
            "{plan}"
        );

        // ── A raised limit under the projection ($18): paused again, no new piece ────────────
        let job = rig
            .resume(&run_id, Some(17.5))
            .await
            .unwrap_or_else(|(s, why)| {
                panic!("a raised limit on a paused run is accepted: {s} {why}")
            });
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_eq!(
            rig.agent.seen(),
            vec!["alpha".to_string()],
            "a limit under the projection sends no new piece"
        );
        let second = rig.last_scan();
        assert_eq!(second.run_id.as_deref(), Some(run_id.as_str()));
        assert!(client_export_locked(&second), "the export stays locked");
        let pause = job
            .cost_checkpoint
            .clone()
            .expect("the job shows the checkpoint");
        assert!(pause.stopped, "{pause:?}");
        // The stored $6 counts: $6 spent and two pieces at $6 make $18, and the advised limit adds
        // the hard limit's reserve for the piece in flight.
        let message = pause.pause_message();
        assert!(message.contains("spent $6.00, 2 pieces left"), "{message}");
        assert!(message.contains("New estimate $18.00"), "{message}");
        assert!(
            message.contains("resume with a spend limit of at least $24.00"),
            "{message}"
        );

        // ── A limit that covers it: only beta, gamma and the joints run; the lock lifts ─────
        let job = rig
            .resume(&run_id, Some(30.0))
            .await
            .unwrap_or_else(|(s, why)| panic!("{s} {why}"));
        assert_eq!(job.status, "done", "{:?}", job.message);
        let seen = rig.agent.seen();
        assert_eq!(
            pieces_of(&seen, "alpha"),
            1,
            "alpha was not sent again: {seen:?}"
        );
        assert_eq!(pieces_of(&seen, "beta"), 1, "{seen:?}");
        assert_eq!(pieces_of(&seen, "gamma"), 1, "{seen:?}");
        let last = rig.last_scan();
        assert!(
            last.incomplete_reasons().is_empty(),
            "{:?}",
            last.incomplete_reasons()
        );
        assert!(!client_export_locked(&last), "the export lock lifts");
        assert_eq!(
            crate::run_store::read_record(&run_id).unwrap().status,
            crate::run_store::RunStatus::Complete
        );
    });
}

/// A credit stop of an app inspection: the provider refuses the second piece for billing, the
/// run stops (the third piece and the joints are not sent), the export stays locked and the plan
/// names what remains. A raised limit is refused (the limit did not stop it). Once the credit is
/// back, the resume runs only the two unfinished pieces and the joints, and the lock lifts.
#[test]
#[serial_test::serial(process_env)]
fn an_app_inspection_stopped_for_credit_resumes_only_the_unfinished_parts() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("an_app_inspection_stopped_for_credit") {
            return;
        }
        let rig = rig();
        *rig.agent.credit_out_for.lock().unwrap() = Some("beta".to_string());

        let job = rig.start(None).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_eq!(
            rig.agent.seen(),
            vec!["alpha".to_string(), "beta".to_string()],
            "the run stopped at the credit error: gamma and the joints were not sent"
        );
        let first = rig.last_scan();
        let run_id = first
            .run_id
            .clone()
            .expect("the inspection was saved as a run");
        assert!(
            first.ledger.is_outage_stopped(),
            "a credit error stops the run"
        );
        assert!(client_export_locked(&first), "the export stays locked");

        let plan = rig.plan(&run_id).await;
        assert!(plan["refusal"].is_null(), "{plan}");
        let remaining = plan["estimate"]["remaining"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(!remaining.is_empty(), "{plan}");

        let (status, why) = rig
            .resume(&run_id, Some(50.0))
            .await
            .expect_err("a raised limit is only for a run the limit stopped");
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(why.contains("not stopped by its spend limit"), "{why}");

        // The credit is back.
        *rig.agent.credit_out_for.lock().unwrap() = None;
        let job = rig
            .resume(&run_id, None)
            .await
            .unwrap_or_else(|(s, why)| panic!("{s} {why}"));
        assert_eq!(job.status, "done", "{:?}", job.message);
        let seen = rig.agent.seen();
        assert_eq!(
            pieces_of(&seen, "alpha"),
            1,
            "alpha was not sent again: {seen:?}"
        );
        assert_eq!(pieces_of(&seen, "beta"), 2, "beta is sent again: {seen:?}");
        assert_eq!(pieces_of(&seen, "gamma"), 1, "{seen:?}");
        let last = rig.last_scan();
        assert!(
            last.incomplete_reasons().is_empty(),
            "{:?}",
            last.incomplete_reasons()
        );
        assert!(!client_export_locked(&last), "the export lock lifts");
    });
}

/// A part that is run again and fails again is still not checked, on every surface: "Run what
/// remains" never turns a part into a checked one by having tried it. The run stays unfinished,
/// the part is named on the review's export panel, the rule the model reads for it stays "not
/// fully checked" in the package's rule results, the list of saved inspections does not call the
/// inspection complete and the operator's own package names the part.
#[test]
#[serial_test::serial(process_env)]
fn a_part_that_fails_again_after_run_what_remains_stays_not_checked_everywhere() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("a_part_that_fails_again_after_run_what") {
            return;
        }
        let rig = rig();
        *rig.agent.credit_out_for.lock().unwrap() = Some("beta".to_string());
        assert_eq!(rig.start(None).await.status, "done");
        let first = rig.last_scan();
        let run_id = first.run_id.clone().expect("a saved run");
        let parts = |r: &crate::onboard::ScanReport| -> Vec<String> {
            r.failed_passes
                .iter()
                .filter(|f| !f.scope_note)
                .map(|f| format!("{}, {}", f.repo, f.pass))
                .collect()
        };
        assert!(!parts(&first).is_empty(), "the stop left parts not run");

        // The same part is refused again.
        let job = rig
            .resume(&run_id, None)
            .await
            .unwrap_or_else(|(s, why)| panic!("{s} {why}"));
        assert_eq!(job.status, "done", "{:?}", job.message);
        let seen = rig.agent.seen();
        assert_eq!(pieces_of(&seen, "beta"), 2, "beta was retried: {seen:?}");

        let last = rig.last_scan();
        assert!(
            !parts(&last).is_empty(),
            "the part that failed again is named"
        );
        assert!(!last.incomplete_reasons().is_empty());
        assert!(client_export_locked(&last), "the export stays locked");
        assert_ne!(
            crate::inspection_history::state_of_report(&last),
            crate::inspection_history::HistoryState::Complete
        );

        // The rule results every surface of the package reads.
        let sealed = last.clone().seal();
        let none = std::collections::HashMap::new();
        let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &none);
        let outcomes = reviewed.rule_outcomes();
        let rule = outcomes
            .get("unchecked-input")
            .expect("the rule was selected");
        assert_ne!(rule.result.word(), "clean", "{rule:?}");
        assert!(
            outcomes
                .listed()
                .iter()
                .any(|gap| gap.rule_id == "unchecked-input"),
            "the rule is on the Not checked list"
        );

        // The review's export panel and the operator's own package name it.
        let gate = crate::release_gate::holds::gate_holds(&reviewed);
        assert_eq!(gate.incomplete_run, last.incomplete_reasons());
        let marking = crate::report_export::internal_incomplete_marking(
            &sealed,
            &crate::report_export::ReportOptions {
                internal: true,
                ..Default::default()
            },
        )
        .expect("the package says it is incomplete");
        for part in parts(&last) {
            assert!(marking.contains(&part), "{part} in {marking}");
        }
    });
}

/// `POST` `uri` through the app's router; the status and the JSON body.
async fn post_json(app: axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
    use tower::ServiceExt;
    let resp = app
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    // A route that does not exist answers with an empty body.
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

/// A failed part offers the diagnostic bundle from the app: the route makes the same bundle
/// `camerata diagnose bundle` makes, from the run record and the inspection's own saved report
/// (its ledger and its failure report), writes it to the app's diagnostics folder and answers with
/// its preview and where it went. The bundle holds no client code and no path of the checkout.
#[test]
#[serial_test::serial(process_env)]
fn a_failed_part_of_an_app_inspection_offers_the_diagnostic_bundle() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("a_failed_part_of_an_app_inspection_offers") {
            return;
        }
        let rig = rig();
        let data = tempfile::tempdir().unwrap();
        let _data = camerata_test_env::EnvGuard::set(crate::app_dirs::DATA_DIR_ENV, data.path());
        *rig.agent.credit_out_for.lock().unwrap() = Some("beta".to_string());
        let job = rig.start(None).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        let run_id = rig.last_scan().run_id.expect("the inspection was saved");

        let (status, body) = post_json(
            router(rig.state.clone()),
            &format!("/api/inspections/{run_id}/diagnostic-bundle"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let preview = body["preview"].as_str().unwrap_or_default();
        assert!(preview.contains("Failures"), "{preview}");
        assert!(!preview.contains("no failure report"), "{preview}");
        let written = std::path::PathBuf::from(body["json"].as_str().unwrap_or_default());
        assert!(
            written.starts_with(data.path()),
            "the bundle is in the app's diagnostics folder: {}",
            written.display()
        );
        let text = std::fs::read_to_string(&written).expect("the bundle was written");
        let bundle: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_ne!(
            bundle["ledger"], "absent",
            "the inspection's ledger is in it"
        );
        assert_ne!(bundle["failures"], "absent", "its failure report is in it");
        assert!(!text.contains("acme-fixture line"), "no client code");
        let repo_dir = rig.state.settings.repo_path("acme/three").unwrap();
        assert!(!text.contains(&repo_dir), "no path of the checkout");

        // An id that names no saved inspection is a plain 404.
        let (status, _) = post_json(
            router(rig.state.clone()),
            "/api/inspections/20261126T000000Z-000000/diagnostic-bundle",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    });
}

// ── #942: a job reads its end only once its run's lock is free ──────────────────────────────

/// The runs of the state folder something is working on right now (the run's lock is held).
fn live_runs() -> Vec<String> {
    let mut live: Vec<String> = std::fs::read_dir(crate::run_store::runs_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| crate::run_store::liveness_of(&e.path()) == crate::run_store::Liveness::Live)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    live.sort();
    live
}

/// #942: an app job reads done or failed only once its run's lock is let go, on the way out of a
/// credit stop, of the "Run what remains" that follows it and of a job that fails after its run was
/// saved. The job store's test hook looks at the run folder at the very instant the job reads its
/// end, so nothing here waits or retries: before the fix the job read done while the job's own
/// run store (which holds the lock) was still alive, and the plan of "Run what remains" made at
/// that instant was refused as busy.
#[test]
#[serial_test::serial(process_env)]
fn an_app_job_reads_its_end_only_after_its_run_lock_is_let_go() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("an_app_job_reads_its_end_only_after") {
            return;
        }
        let rig = rig();
        let ends: Arc<Mutex<Vec<String>>> = Arc::default();
        let _hook = {
            let ends = ends.clone();
            rig.state.jobs.on_end_for_tests(Arc::new(move |id, job| {
                ends.lock().unwrap().push(format!(
                    "{id} read {}: runs still locked {:?}",
                    job.status,
                    live_runs()
                ));
            }))
        };

        // A credit stop.
        *rig.agent.credit_out_for.lock().unwrap() = Some("beta".to_string());
        let job = rig.start(None).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        let run_id = rig
            .last_scan()
            .run_id
            .expect("the inspection was saved as a run");
        let plan = rig.plan(&run_id).await;
        assert!(
            plan["refusal"].is_null(),
            "Run what remains is planned at once: {plan}"
        );

        // "Run what remains", with the credit back.
        *rig.agent.credit_out_for.lock().unwrap() = None;
        let job = rig
            .resume(&run_id, None)
            .await
            .unwrap_or_else(|(s, why)| panic!("{s} {why}"));
        assert_eq!(job.status, "done", "{:?}", job.message);

        // A job that fails after its run was saved (after stage 1's model calls).
        {
            let _fail =
                camerata_test_env::EnvGuard::set("CAMERATA_TEST_FAIL_JOB_AFTER_STAGE_ONE", "1");
            let job = rig.start(None).await;
            assert_eq!(job.status, "failed", "{:?}", job.message);
        }

        let ends = ends.lock().unwrap().clone();
        assert_eq!(ends.len(), 3, "one end for each job: {ends:#?}");
        for end in &ends {
            assert!(
                end.ends_with("runs still locked []"),
                "a job read its end while its run was still locked: {ends:#?}"
            );
        }
    });
}

/// The app saves whether an inspection asks for a text for each place, and a resumed one asks as it
/// started, whatever the switch says then.
#[test]
#[serial_test::serial(process_env)]
fn a_resumed_app_inspection_asks_for_a_text_for_each_place_as_it_started() {
    on_runtime_workers(async {
        let test = "a_resumed_app_inspection_asks_for_a_text_for_each_place_as_it_started";
        if !camerata_test_env::python3_on_path_for(test) {
            return;
        }
        let switch = |on: bool| {
            let name = camerata_api_types::features::Feature::TextPerPlace.env_var();
            camerata_test_env::EnvGuard::set(name, if on { "true" } else { "false" })
        };
        for on in [true, false] {
            let rig = rig();
            let _started = switch(on);
            rig.start(Some(15.0)).await;
            let run_id = rig.last_scan().run_id.expect("a saved run");
            let saved = || crate::run_store::read_record(&run_id).unwrap();
            assert_eq!(saved().text_per_place, on);
            assert_eq!(rig.agent.seen(), ["alpha"], "paused by the limit");

            let _now = switch(!on);
            rig.resume(&run_id, Some(30.0)).await.expect("it resumes");
            let seen = rig.agent.seen();
            assert!(seen.len() > 2, "{seen:?}");
            let asked = rig.agent.asked_for_texts.lock().unwrap().clone();
            assert_eq!(asked, if on { seen } else { Vec::new() });
            let word = if on { "on" } else { "off" };
            let note = format!("A text for each place of a finding stays {word}");
            let notes = format!("{:?}", saved());
            assert!(notes.contains(&note), "{notes}");
        }
    });
}

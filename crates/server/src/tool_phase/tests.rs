//! Every external tool runs before the first model call, and the inspection comes out as it did
//! when they ran after the review.
//!
//! On the synthetic repository of [`crate::cockpit_stop_resume_tests`], with a scripted reviewer and
//! fake tools. No live or paid model call, and nothing leaves the machine.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{AgentRun, FollowUp, PieceAgent, PieceLimits, Room};
use crate::cockpit_resume_tests::finished;
use crate::cockpit_stop_resume_tests::{on_runtime_workers, rig, Rig, StandIn};
use crate::jobs::{det_status, JobState};
use crate::onboard::ScanReport;
use crate::pinned_tools::fixtures::{FakeTools, RECORD};
use crate::pinned_tools::Artifact;
use crate::{start_audit_job, AuditJobOptions, AuditReq};

const REPO: &str = "acme/three";
const SECOND_REPO: &str = "acme/four";
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
/// The line both the tool and the reviewer report.
const BOTH: &str = "cur.execute(\"SELECT * FROM a WHERE id = \" + ident)";
/// A CVE of the one vulnerable package, listed as known exploited in the cached feed.
const CVE: &str = "CVE-2030-0001";

/// `ruff` reports the line both see, one more and one that nobody else reports; every start is noted beside it.
fn ruff() -> String {
    format!(
        r#"#!/bin/sh
{RECORD}
if [ "$1" = "--version" ]; then echo "ruff 0.17.5"; exit 0; fi
echo run >> "$(rec scans)"
if [ -e "$CAMERATA_TEST_HOLD_RUFF" ]; then echo held >> "$(rec held)"; fi
while [ -e "$CAMERATA_TEST_HOLD_RUFF" ]; do sleep 0.05; done
cat <<'EOF'
[{{"code":"S608","message":"Possible SQL injection","filename":"src/store.py","location":{{"row":1,"column":1}}}},
 {{"code":"S608","message":"Possible SQL injection","filename":"src/store.py","location":{{"row":2,"column":1}}}},
 {{"code":"S608","message":"Possible SQL injection","filename":"src/store.py","location":{{"row":5,"column":1}}}}]
EOF
exit 1
"#
    )
}

/// `osv-scanner` reports one vulnerable package of the lockfile.
fn osv() -> String {
    format!(
        r#"#!/bin/sh
{RECORD}
if [ "$1" = "--version" ]; then echo "osv-scanner version: 1.9.2"; exit 0; fi
echo run >> "$(rec scans)"
for a in "$@"; do dir="$a"; done
cat <<EOF
{{"results":[{{"source":{{"path":"$dir/package-lock.json","type":"lockfile"}},"packages":[{{"package":{{"name":"lodash","version":"4.17.0","ecosystem":"npm"}},"vulnerabilities":[{{"id":"GHSA-aaaa-bbbb-cccc","aliases":["{CVE}"],"summary":"x","severity":[{{"type":"CVSS_V3","score":"CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:L/I:L/A:N"}}]}}]}}]}}]}}
EOF
exit 1
"#
    )
}

/// The rig with Python, a lockfile and a runtime past its end of life, the fake tools, the cached
/// feeds and a `claude` that keeps every prompt it is given.
struct Stage {
    rig: Rig,
    tools: FakeTools,
    prompts: PathBuf,
    hold: PathBuf,
    _env: Vec<camerata_test_env::EnvGuard>,
    _dir: tempfile::TempDir,
}

fn stage(tools: FakeTools) -> Stage {
    stage_with(tools, &Case::of("one repository"))
}

/// The code the tools and the reviewer report, committed in `repo`.
fn write_code(repo: &Path) {
    let write = |name: &str, text: &str| {
        let path = repo.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "src/store.py",
        &format!("def load(cur, ident):\n    {BOTH}\n\ndef drop(cur, ident):\n    cur.execute(\"DELETE FROM a WHERE id = \" + ident)\n"),
    );
    write("Dockerfile", "FROM node:16\n");
    write(
        "package.json",
        "{\"name\":\"three\",\"dependencies\":{\"lodash\":\"4.17.0\"}}\n",
    );
    write(
        "package-lock.json",
        "{\"name\":\"three\",\"lockfileVersion\":3,\"packages\":{\"node_modules/lodash\":{\"version\":\"4.17.0\"}}}\n",
    );
    crate::test_git::commit_all(repo, "code the tools report on");
}

fn stage_with(tools: FakeTools, case: &Case) -> Stage {
    let mut rig = rig();
    let dir = tempfile::tempdir().unwrap();
    let repo = rig.state.settings.repo_path(REPO).unwrap();
    if !case.plain {
        write_code(Path::new(&repo));
    }
    if case.two_repos {
        let second = dir.path().join("second");
        let lib = "pub fn delta() -> u64 { 4 }\n";
        crate::test_git::init_repo(&second, &[("delta/lib.rs", lib)]);
        write_code(&second);
        let second = second.to_string_lossy().into_owned();
        rig.state.settings.set_repo_path(SECOND_REPO, Some(second));
        let projects = &rig.state.projects;
        projects
            .update(&rig.project_id, |p| p.repos.push(SECOND_REPO.to_string()))
            .unwrap();
    }

    let feeds = crate::app_dirs::camerata_dir().unwrap().join("vuln-intel");
    std::fs::create_dir_all(&feeds).unwrap();
    let now = chrono::Utc::now().to_rfc3339();
    let mut kev = serde_json::Map::new();
    for n in 0..crate::vuln_intel::KEV_MIN_ENTRIES {
        kev.insert(format!("CVE-2029-{n:04}"), "2029-01-01".into());
    }
    kev.insert(CVE.to_string(), "2030-01-02".into());
    let cached = |name: &str, data: serde_json::Value| {
        let text = serde_json::json!({"fetched_at": now, "data": data}).to_string();
        std::fs::write(feeds.join(name), text).unwrap();
    };
    cached(
        "kev.json",
        serde_json::json!({"date_released": "2030-01-03", "entries": kev}),
    );
    cached(
        "eol-nodejs.json",
        serde_json::json!({"cycles": [{"cycle": "16", "eol": {"state": "on", "date": "2023-09-11"}}]}),
    );

    // The rig's `claude`, behind one that keeps what it is asked.
    let bin = dir.path().join("bin");
    let prompts = dir.path().join("prompts");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&prompts).unwrap();
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|d| d.join("claude"))
        .find(|p| p.is_file())
        .unwrap();
    let claude = bin.join("claude");
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\ncase \" $* \" in *\" -p \"*) f=$(mktemp {0}/XXXXXX); cat > \"$f\"; exec {1} \"$@\" < \"$f\";; esac\nexec {1} \"$@\"\n",
            prompts.display(),
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let hold = dir.path().join("hold");
    let env = vec![
        camerata_test_env::EnvGuard::set("PATH", &path),
        camerata_test_env::EnvGuard::remove(crate::dep_audit::DISABLE_ENV_VAR),
        camerata_test_env::EnvGuard::set("CAMERATA_TEST_HOLD_RUFF", &hold),
    ];
    rig.state = rig.state.clone().with_tool_env(tools.env.clone());
    rig.agent = StandIn::default().and_reporting("cur.execute(\"SELECT", &[(RULE, true)]);
    Stage {
        rig,
        tools,
        prompts,
        hold,
        _env: env,
        _dir: dir,
    }
}

fn both_tools() -> FakeTools {
    FakeTools::with_tool_scripts(&[(Artifact::Ruff, &ruff()), (Artifact::OsvScanner, &osv())])
}

fn request(ai: bool) -> AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/three"],
        "rules": [
            {"id": RULE, "directive": "No raw SQL text joined with a value."},
            {"id": "unchecked-input", "directive": "Every input must be checked before it is used."},
        ],
        "mode": "parallel",
        "incremental": false,
        "run_ai_review": ai,
        "run_deterministic": true,
    }))
    .unwrap()
}

impl Stage {
    /// How often the fake `artifact` was started for a scan.
    fn scans(&self, artifact: Artifact) -> usize {
        FakeTools::recorded(&self.tools.entry(artifact), "scans")
            .lines()
            .count()
    }

    async fn begin_on(&self, agent: Arc<dyn PieceAgent>, case: &Case) -> String {
        let mut asked = request(true);
        if case.two_repos {
            asked.repos.push(SECOND_REPO.to_string());
        }
        let job = start_audit_job(&self.rig.state, asked, AuditJobOptions::default());
        with_agent_override(agent, job).await
    }

    async fn begin(&self, agent: Arc<dyn PieceAgent>, ai: bool) -> String {
        let job = start_audit_job(&self.rig.state, request(ai), AuditJobOptions::default());
        with_agent_override(agent, job).await
    }

    async fn inspect(&self) -> (JobState, ScanReport) {
        let id = self.begin(Arc::new(self.rig.agent.clone()), true).await;
        let job = finished(&self.rig.state, &id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        (job, self.rig.last_scan())
    }
}

/// The stand-in reviewer, which first looks at what the tools have done by the time it is asked.
#[derive(Clone)]
struct Looking {
    inner: StandIn,
    state: crate::AppState,
    project: String,
    seen: Arc<Mutex<Option<JobState>>>,
    briefs: Arc<Mutex<Vec<String>>>,
}

impl Looking {
    fn of(stage: &Stage) -> Self {
        Self {
            inner: stage.rig.agent.clone(),
            state: stage.rig.state.clone(),
            project: stage.rig.project_id.clone(),
            seen: Arc::default(),
            briefs: Arc::default(),
        }
    }
}

#[async_trait::async_trait]
impl PieceAgent for Looking {
    async fn run(&self, room: &Room, brief: &str, l: &PieceLimits) -> anyhow::Result<AgentRun> {
        let mut shown = vec![brief.to_string()];
        for file in room.extra_files() {
            shown.push(
                room.read(file, 1, 100_000)
                    .map(|r| r.text)
                    .unwrap_or_default(),
            );
        }
        shown.extend(
            room.read("_camerata/checklist.md", 1, 100_000)
                .map(|r| r.text),
        );
        self.briefs.lock().unwrap().push(shown.join("\n"));
        if let Some(id) = self.state.jobs.running_job_of(&self.project) {
            self.seen
                .lock()
                .unwrap()
                .get_or_insert_with(|| self.state.jobs.get(&id).unwrap());
        }
        self.inner.run(room, brief, l).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.inner.follow_up(room, prior, turn, limits).await
    }
}

/// The stand-in reviewer, which sends nothing once the inspection is stopped, as the real ones.
struct Obeying(StandIn);

#[async_trait::async_trait]
impl PieceAgent for Obeying {
    async fn run(&self, room: &Room, brief: &str, l: &PieceLimits) -> anyhow::Result<AgentRun> {
        let control = crate::operator_stop::current_run_control().expect("the run has a control");
        if control.refuses_sends() {
            return Err(control.refusal());
        }
        self.0.run(room, brief, l).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.0.follow_up(room, prior, turn, limits).await
    }
}

/// When the reviewer is asked for the first time, every tool is over and the live view says how much
/// each found. The count of the findings so far has the dependency row, already labelled as known
/// exploited, and a line that a tool and a built-in check both report only once: the tool's own rows
/// join with the report, where the two are merged.
#[test]
#[serial_test::serial(process_env)]
fn every_tool_is_over_before_the_first_model_call_and_no_line_counts_twice() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("every_tool_is_over") {
            return;
        }
        let stage = stage(both_tools());
        let agent = Looking::of(&stage);
        let id = stage.begin(Arc::new(agent.clone()), true).await;
        let job = finished(&stage.rig.state, &id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);

        let seen = agent.seen.lock().unwrap().clone().expect("it was asked");
        for (tool, found) in [("ruff", 3), ("dep-audit", 1)] {
            let row = seen.deterministic.tools.iter().find(|t| t.tool == tool);
            let row = row.unwrap_or_else(|| panic!("{tool}: {:?}", seen.deterministic));
            assert_eq!(row.status, det_status::DONE, "{row:?}");
            assert_eq!(row.findings, found, "{row:?}");
        }
        for line in [2, 5] {
            let on = |f: &&crate::onboard::Finding| f.path == "src/store.py" && f.line == line;
            let rows: Vec<_> = seen.findings.iter().filter(on).collect();
            assert_eq!(rows.len(), 1, "line {line} counts once: {rows:#?}");
        }
        let dependency: Vec<_> = seen
            .findings
            .iter()
            .filter(|f| f.rule_id == crate::dep_audit::DEP_AUDIT_RULE_ID)
            .collect();
        assert_eq!(dependency.len(), 1, "{dependency:?}");
        assert_eq!(dependency[0].severity, "critical");
        assert!(dependency[0].detail.contains("Known exploited"));
        // And each tool ran once in the whole inspection.
        assert_eq!(stage.scans(Artifact::Ruff), 1);
        assert_eq!(stage.scans(Artifact::OsvScanner), 1);
    });
}

/// `value` without what differs from one run to the next: the times, the ids and the folders.
fn settled(report: &ScanReport) -> serde_json::Value {
    fn clean(value: &mut serde_json::Value) {
        const OF_THE_RUN: [&str; 9] = [
            "run_id",
            "inspection_started_at",
            "started_at",
            "finished_at",
            "model_sessions",
            "elapsed_ms",
            "wall_ms",
            "busy_ms",
            // Digests under a key each run draws for itself.
            "key_values",
        ];
        // The commit of the synthetic repository, which each of the two runs makes anew.
        const COMMIT: &str = "sha";
        match value {
            serde_json::Value::Object(map) => {
                map.retain(|key, _| {
                    !OF_THE_RUN.contains(&key.as_str())
                        && key != COMMIT
                        && !key.ends_with("_unix_ms")
                });
                map.values_mut().for_each(clean);
            }
            serde_json::Value::Array(all) => all.iter_mut().for_each(clean),
            serde_json::Value::String(text) => {
                let clock = regex::Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?(Z|\+00:00)")
                    .unwrap();
                *text = clock.replace_all(text, "(time)").into_owned();
            }
            _ => {}
        }
    }
    let mut value = serde_json::to_value(report).unwrap();
    clean(&mut value);
    value
}

/// Each place where `now` and `was` differ, with both values.
fn differences(at: &str, now: &serde_json::Value, was: &serde_json::Value, out: &mut Vec<String>) {
    use serde_json::Value::{Array, Object};
    match (now, was) {
        (Object(a), Object(b)) if a.keys().eq(b.keys()) => {
            for (key, value) in a {
                differences(&format!("{at}/{key}"), value, &b[key], out);
            }
        }
        (Array(a), Array(b)) if a.len() == b.len() => {
            for (i, (value, other)) in a.iter().zip(b).enumerate() {
                differences(&format!("{at}/{i}"), value, other, out);
            }
        }
        _ if now == was => {}
        _ => out.push(format!("{at}: {now} was {was}")),
    }
}

/// Every prompt, without the delimiters a run draws for itself, in a fixed order.
fn prompts(stage: &Stage, agent: &Looking) -> Vec<String> {
    let nonce = regex::Regex::new(r"UNTRUSTED \S+").unwrap();
    let kept = std::fs::read_dir(&stage.prompts).unwrap();
    let mut all: Vec<String> = kept
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .chain(agent.briefs.lock().unwrap().iter().cloned())
        .map(|text| nonce.replace_all(&text, "UNTRUSTED").into_owned())
        .collect();
    all.sort();
    all
}

/// One made-up inspection that is run in both orders.
struct Case {
    what: &'static str,
    ruff: String,
    osv: String,
    /// A second repository, with a line, a package and a runtime of its own.
    two_repos: bool,
    /// The repository has none of the code the tools and the reviewer report.
    plain: bool,
    ends: Ends,
    /// The tool that does not get to its end, so the report has to name it.
    unfinished: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ends {
    Whole,
    /// The person stops the review once every part has been read; then **Run what remains**.
    StoppedThenResumed,
    /// The credit runs out in one part; then **Run what remains**.
    OutOfCreditThenResumed,
}

impl Case {
    fn of(what: &'static str) -> Self {
        Self {
            what,
            ruff: ruff(),
            osv: osv(),
            two_repos: false,
            plain: false,
            ends: Ends::Whole,
            unfinished: None,
        }
    }
}

/// A tool that starts, says something and fails.
fn failing() -> String {
    format!("#!/bin/sh\n{RECORD}\nif [ \"$1\" = \"--version\" ]; then echo \"1.0.0\"; exit 0; fi\necho run >> \"$(rec scans)\"\necho \"the made-up tool broke\" >&2\nexit 2\n")
}

/// A tool that is still running when its time is over.
fn too_slow() -> String {
    format!("#!/bin/sh\n{RECORD}\nif [ \"$1\" = \"--version\" ]; then echo \"1.0.0\"; exit 0; fi\necho run >> \"$(rec scans)\"\nsleep 600\n")
}

fn cases() -> Vec<Case> {
    vec![
        Case::of("one repository"),
        Case {
            two_repos: true,
            ..Case::of("two repositories")
        },
        Case {
            plain: true,
            ..Case::of("nothing to report")
        },
        Case {
            ruff: failing(),
            unfinished: Some("ruff"),
            ..Case::of("the linter fails")
        },
        Case {
            osv: failing(),
            unfinished: Some("osv-scanner"),
            ..Case::of("the dependency scan fails")
        },
        Case {
            osv: too_slow(),
            unfinished: Some("osv-scanner"),
            ..Case::of("the dependency scan runs over its time")
        },
        Case {
            ends: Ends::StoppedThenResumed,
            ..Case::of("stopped, then resumed")
        },
        Case {
            ends: Ends::StoppedThenResumed,
            ruff: failing(),
            osv: too_slow(),
            two_repos: true,
            unfinished: Some("ruff"),
            ..Case::of("two repositories, both tools fail, stopped, then resumed")
        },
        Case {
            ends: Ends::OutOfCreditThenResumed,
            ..Case::of("out of credit, then resumed")
        },
    ]
}

/// The reviewer, with the person who presses Stop when the parts are read and the comparison across
/// them begins. By then every part is stored, so both orders stop at the same place.
struct StoppedAtTheJoints(Looking);

#[async_trait::async_trait]
impl PieceAgent for StoppedAtTheJoints {
    async fn run(&self, room: &Room, brief: &str, l: &PieceLimits) -> anyhow::Result<AgentRun> {
        let control = crate::operator_stop::current_run_control().expect("the run has a control");
        if !room.extra_files().is_empty() {
            if let Some(id) = self.0.state.jobs.running_job_of(&self.0.project) {
                self.0.state.jobs.cancel(&id);
                // The run looks for a press every 200 ms, and until then it still sends.
                until("the run knows of the stop", || control.refuses_sends()).await;
            }
        }
        if control.refuses_sends() {
            return Err(control.refusal());
        }
        self.0.run(room, brief, l).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.0.follow_up(room, prior, turn, limits).await
    }
}

/// What one inspection came to: each saved report on its way, the last one at the end, and every
/// prompt.
struct Outcome {
    reports: Vec<ScanReport>,
    prompts: Vec<String>,
    scans: [usize; 2],
    linter_was_over: bool,
}

async fn inspect_case(case: &Case) -> Outcome {
    let tools = FakeTools::with_tool_scripts(&[
        (Artifact::Ruff, &case.ruff),
        (Artifact::OsvScanner, &case.osv),
    ]);
    let stage = stage_with(tools, case);
    let _limit = camerata_test_env::EnvGuard::set(super::DEP_AUDIT_LIMIT_MS, "3000");
    let (state, project) = (&stage.rig.state, &stage.rig.project_id);
    let agent = Looking::of(&stage);
    let mut reports = Vec::new();
    let id = match case.ends {
        Ends::StoppedThenResumed => {
            let agent = StoppedAtTheJoints(agent.clone());
            stage.begin_on(Arc::new(agent), case).await
        }
        Ends::OutOfCreditThenResumed => {
            stage.rig.agent.credit_out_for(Some("beta"));
            stage.begin_on(Arc::new(agent.clone()), case).await
        }
        Ends::Whole => stage.begin_on(Arc::new(agent.clone()), case).await,
    };
    until("the inspection is saved", || {
        !state.inspections.list(project).is_empty()
    })
    .await;
    // The report is saved a moment before the job is over, and until then a second start is refused.
    let end = finished(state, &id).await;
    let first = state.inspections.list(project)[0].report.clone();
    let run = first.run_id.clone().unwrap();
    reports.push(first);
    if case.ends == Ends::Whole {
        assert_eq!(end.status, "done", "{}", case.what);
    } else {
        assert!(
            !reports[0].incomplete_reasons().is_empty(),
            "{}: something remains",
            case.what
        );
        stage.rig.agent.credit_out_for(None);
        let end = resume_with(&stage, &run, Arc::new(agent.clone())).await;
        assert_eq!(end.status, "done", "{}: {:?}", case.what, end.message);
        let last = stage.rig.last_scan();
        assert_eq!(last.run_id.as_deref(), Some(run.as_str()));
        assert!(
            last.incomplete_reasons().is_empty(),
            "{}: {:?}",
            case.what,
            last.incomplete_reasons()
        );
        reports.push(last);
    }
    let seen = agent.seen.lock().unwrap().clone().expect("it was asked");
    let ruff = seen
        .deterministic
        .tools
        .iter()
        .find(|t| t.tool.ends_with("ruff"));
    Outcome {
        linter_was_over: ruff.is_some_and(|t| {
            [det_status::DONE, det_status::NOT_CHECKED].contains(&t.status.as_str())
        }),
        scans: [
            stage.scans(Artifact::Ruff),
            stage.scans(Artifact::OsvScanner),
        ],
        prompts: prompts(&stage, &agent),
        reports,
    }
}

/// Each made-up inspection, with the tools before the review and, as it was, after it: the same
/// report, row for row, with its severities, merges, ledger and notes, and the same prompts. Also
/// after a stop and **Run what remains**, with a tool that fails and with one that runs over its
/// time. The tool, the reviewer and the built-in checks report the same line, so a merge has
/// something to decide.
#[test]
#[serial_test::serial(process_env)]
fn the_report_and_the_prompts_are_those_of_the_old_order() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("the_report_and_the_prompts") {
            return;
        }
        let mut wrong = Vec::new();
        for case in cases() {
            let what = case.what;
            let new = {
                let _order = camerata_test_env::EnvGuard::remove(super::AFTER_THE_REVIEW);
                inspect_case(&case).await
            };
            let old = {
                let _order = camerata_test_env::EnvGuard::set(super::AFTER_THE_REVIEW, "1");
                inspect_case(&case).await
            };
            if !case.plain {
                // The switch really changes the order, and the reports are not empty ones.
                assert!(new.linter_was_over && !old.linter_was_over, "{what}");
                let rows = &new.reports.last().unwrap().findings;
                let on = |path: &str| rows.iter().filter(|f| f.path == path).count();
                assert!(on("src/store.py") >= 1, "{what}: {rows:#?}");
                assert!(on("Dockerfile") >= 1, "{what}: {rows:#?}");
            }
            if let Some(tool) = case.unfinished {
                let notes = serde_json::to_string(&new.reports.last().unwrap().coverage_notes);
                assert!(
                    notes.unwrap().contains(tool),
                    "{what}: the report names {tool}"
                );
            }
            assert_eq!(new.scans, old.scans, "{what}: each tool ran as often");
            assert!(!new.prompts.is_empty(), "{what}");
            assert_eq!(new.reports.len(), old.reports.len(), "{what}");
            for (i, (now, was)) in new.reports.iter().zip(&old.reports).enumerate() {
                let mut apart = Vec::new();
                differences("", &settled(now), &settled(was), &mut apart);
                wrong.extend(apart.iter().map(|d| format!("{what}, report {i}: {d}")));
            }
            if new.prompts != old.prompts {
                wrong.push(format!("{what}: the prompts differ"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    });
}

/// What joins the report, in which order and into what, as text. The comparison above uses one join
/// for both orders, so it would not see two stages change places. This text was made by the code from
/// before the tools ran first.
#[test]
#[serial_test::serial(process_env)]
fn the_tools_join_the_report_at_the_places_they_always_did() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("the_tools_join_the_report") {
            return;
        }
        let stage = stage(both_tools());
        let (_, report) = stage.inspect().await;
        let stages = report
            .ledger
            .stages()
            .iter()
            .map(|s| format!("{}: {} to {}", s.stage, s.rows_in, s.rows_out));
        let rows = report.findings.iter().map(|f| {
            format!(
                "{} {}:{} {} {}",
                f.rule_id,
                f.path,
                f.line,
                f.severity,
                f.also_matches.join("+")
            )
        });
        let text: Vec<String> = stages.chain(rows).map(|l| l.trim().to_string()).collect();
        let was = [
            "agent-finder: 1 to 1",
            "ai-location-merge: 1 to 1",
            "collapse-identical: 3 to 3",
            "group: 3 to 3",
            "external-tool-preview-merge: 3 to 4",
            "runtime-audit-merge: 4 to 5",
            "dependency-audit-merge: 5 to 6",
            "ai-group-review: 6 to 6",
            "SEC-NO-RAW-SQL-CONCAT-1 src/store.py:2 critical S608",
            "SEC-NO-RAW-SQL-CONCAT-1 src/store.py:5 critical S608",
            "SEC-NO-RAW-SQL-CONCAT-1 src/store.py:2 critical",
            "S608 src/store.py:1 medium",
            "SEC-NO-END-OF-LIFE-RUNTIME-1 Dockerfile:1 high",
            "DEP-AUDIT-1 package-lock.json:0 critical",
        ];
        assert_eq!(text, was);
    });
}

/// A tool that cannot be provisioned while the tools run ends the inspection in the words it always
/// had, and the reviewer is never asked.
#[test]
#[serial_test::serial(process_env)]
fn a_tool_that_cannot_be_provisioned_ends_the_run_before_any_model_call() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("a_tool_that_cannot_be_provisioned") {
            return;
        }
        // The scanner's install goes away while the linter runs, and nothing can be downloaded.
        let stage = stage(both_tools());
        std::fs::write(&stage.hold, "").unwrap();
        let id = stage.begin(Arc::new(stage.rig.agent.clone()), true).await;
        until_the_linter_runs(&stage).await;
        stage.tools.source.fail_everything("no network (fixture)");
        let install = stage.tools.entry(Artifact::OsvScanner);
        std::fs::remove_dir_all(install.parent().unwrap()).unwrap();
        std::fs::remove_file(&stage.hold).unwrap();
        let job = finished(&stage.rig.state, &id).await;
        assert_eq!(job.status, "failed");
        let why = job.message.unwrap_or_default();
        assert!(why.starts_with("the inspection stopped: osv-scanner could not be provisioned while inspecting acme/three"), "{why}");
        assert!(stage.rig.agent.seen().is_empty(), "nothing was paid for");
        assert_eq!(std::fs::read_dir(&stage.prompts).unwrap().count(), 0);
    });
}

async fn until(what: &str, is_so: impl Fn() -> bool) {
    for _ in 0..2_400 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not reached: {what}");
}

async fn until_the_linter_runs(stage: &Stage) {
    let ruff = stage.tools.entry(Artifact::Ruff);
    until("the linter runs", || {
        !FakeTools::recorded(&ruff, "held").is_empty()
    })
    .await;
}

/// Stop while a tool runs: the tool ends at once, no model is asked, and what is left is a stopped
/// inspection that **Run what remains** finishes with every tool row there once.
#[test]
#[serial_test::serial(process_env)]
fn a_stop_during_the_tools_ends_them_and_a_resume_has_every_row_once() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("a_stop_during_the_tools") {
            return;
        }
        let stage = stage(both_tools());
        let (state, project) = (&stage.rig.state, &stage.rig.project_id);
        let (_, whole) = stage.inspect().await;
        let asked = stage.rig.agent.seen().len();

        std::fs::write(&stage.hold, "").unwrap();
        let agent = Arc::new(Obeying(stage.rig.agent.clone()));
        let id = stage.begin(agent, true).await;
        until_the_linter_runs(&stage).await;
        let pressed = std::time::Instant::now();
        assert_eq!(state.jobs.cancel(&id), crate::jobs::Stopped::Yes);
        until("the stopped inspection is saved", || {
            state.inspections.list(project).len() == 2
        })
        .await;
        assert!(
            pressed.elapsed() < Duration::from_secs(120),
            "it waited for the tool"
        );
        assert_eq!(stage.rig.agent.seen().len(), asked, "no model was asked");
        assert_eq!(
            stage.scans(Artifact::OsvScanner),
            1,
            "no tool started after it"
        );
        let list = state.inspections.list(project);
        let stopped = list
            .iter()
            .find(|e| e.report.run_id != whole.run_id)
            .unwrap();
        assert!(!stopped.report.incomplete_reasons().is_empty());
        let said = stopped
            .report
            .failed_passes
            .iter()
            .any(|f| f.pass == super::PASS);
        assert!(said, "{:?}", stopped.report.failed_passes);

        std::fs::remove_file(&stage.hold).unwrap();
        // Until the job is over a second start is refused.
        finished(state, &id).await;
        let run = stopped.report.run_id.clone().unwrap();
        let end = resume(&stage, &run).await;
        assert_eq!(end.status, "done", "{:?}", end.message);
        let again = stage.rig.last_scan();
        assert_eq!(again.run_id.as_deref(), Some(run.as_str()));
        assert!(
            again.incomplete_reasons().is_empty(),
            "{:?}",
            again.incomplete_reasons()
        );
        assert_eq!(places(&again), places(&whole));
    });
}

/// Stopped in the same way with **Deterministic checks only**: it is not a finished inspection.
#[test]
#[serial_test::serial(process_env)]
fn a_stop_during_the_tools_alone_is_not_a_finished_inspection() {
    on_runtime_workers(async {
        let stage = stage(both_tools());
        let (state, project) = (&stage.rig.state, &stage.rig.project_id);
        std::fs::write(&stage.hold, "").unwrap();
        let id = stage.begin(Arc::new(stage.rig.agent.clone()), false).await;
        until_the_linter_runs(&stage).await;
        state.jobs.cancel(&id);
        until("the stopped inspection is saved", || {
            !state.inspections.list(project).is_empty()
        })
        .await;
        let saved = &state.inspections.list(project)[0].report;
        assert!(!saved.incomplete_reasons().is_empty());
        assert!(saved.failed_passes.iter().any(|f| f.pass == super::PASS));
        assert!(saved.findings.iter().all(|f| f.preview_tool.is_none()));
    });
}

fn places(report: &ScanReport) -> Vec<(String, String, usize, String)> {
    let mut all: Vec<_> = report
        .findings
        .iter()
        .map(|f| {
            (
                f.rule_id.clone(),
                f.path.clone(),
                f.line,
                f.severity.clone(),
            )
        })
        .collect();
    all.sort();
    all
}

async fn resume(stage: &Stage, run: &str) -> JobState {
    resume_with(stage, run, Arc::new(stage.rig.agent.clone())).await
}

async fn resume_with(stage: &Stage, run: &str, agent: Arc<dyn PieceAgent>) -> JobState {
    use axum::response::IntoResponse;
    let state = &stage.rig.state;
    let answer = with_agent_override(
        agent,
        crate::run_resume_start(
            axum::extract::State(state.clone()),
            axum::extract::Path(run.to_string()),
            axum::extract::Query(crate::ResumeQuery::default()),
        ),
    )
    .await
    .into_response();
    let body = crate::cockpit_resume_tests::body_json(answer).await;
    let id = body["job_id"].as_str().unwrap_or_else(|| panic!("{body}"));
    finished(state, id).await
}

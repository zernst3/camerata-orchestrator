//! `camerata prove-rule` end to end with a scripted model: the command's own function builds the
//! case, inspects both sides through the real finder transport over a scripted wire, judges and
//! keeps the result. A good case passes. It fails when the key points to a wrong place, when the
//! fault stands in `right/` too, and when nothing is reported. No text of a key and neither of the
//! words that name the two sides of a case reaches a model call.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arch_proof_kit::{Answer, Playback, Seen};
use async_trait::async_trait;
use camerata::prove_rule::judge::Verdict;
use camerata::prove_rule::record::{self, SeverityProof, Standing};
use camerata::prove_rule::{case, choose, prove_with, status, Outcome, ProveArgs, Seams};
use camerata::prove_rule::{EXIT_CANNOT_JUDGE, EXIT_FAILED, EXIT_PASSED};
use camerata_server::ai_audit::agent_finder::run::{
    with_agent_factory_override, AgentFactoryOverride,
};
use camerata_server::ai_audit::agent_finder::PieceAgent;
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};
use rehearsal::Spend;

const RULE: &str = "PYTHON-NO-BLOCKING-IO-ASYNC-1";
/// The case of [`RULE`] that these tests use, alone in the rule's folder ([`Cases::of`]).
const CASE: &str = "price-from-another-company";
const FILE: &str = "acme-parcels/parcels/main.py";
/// The line of the planted fault.
const FAULTY: &str = "price = carrier_price(parcel.postcode, parcel.weight_grams)";
/// The line of the correct look-alike.
const ALIKE: &str = "tracking_code = await asyncio.to_thread(order_pickup, parcel, body.day)";

/// The stand-in for every model call that is not the finder's. It keeps what it was sent.
struct Recording {
    model: rehearsal::Model,
    sent: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl LlmPort for Recording {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.sent.lock().unwrap().push(format!(
            "{}\n{}",
            req.system.clone().unwrap_or_default(),
            req.prompt
        ));
        self.model.complete(req).await
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let reply = self.complete(req).await?;
        on_delta(&reply.text);
        Ok(reply)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// What the finder writes: a problem on the line `code` of the case's file on `side`.
fn answer(side: &str, code: &str, label: &str) -> Answer {
    Answer {
        app: format!("{side}/acme-parcels"),
        path: "parcels/main.py".to_string(),
        code: code.to_string(),
        quote: None,
        label: label.to_string(),
        severity: "high".to_string(),
        title: "Every other request waits for the carrier".to_string(),
        what: "The route calls a function that waits for the carrier.".to_string(),
        why: "While it waits, the process answers nobody.".to_string(),
        business: "Customers see a slow site when the carrier is slow.".to_string(),
        fix: "Hand the call to a thread and await it.".to_string(),
        ways: None,
        unsure_why: None,
    }
}

/// A copy of a rule's folder of cases that a test may change.
struct Cases(tempfile::TempDir, &'static str);

impl Cases {
    fn new() -> Self {
        Self::of(RULE)
    }
    fn of(rule: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut from = case::cases_root().join(rule);
        if rule == RULE {
            from.push(CASE);
        }
        for (name, bytes) in case::files_under(&from).unwrap() {
            let to = dir.path().join(rule).join(name);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, bytes).unwrap();
        }
        Self(dir, rule)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.path().join(self.1).join(name)
    }
    fn edit(&self, name: &str, change: impl Fn(&str) -> String) {
        let path = self.file(name);
        let old = std::fs::read_to_string(&path).unwrap();
        let new = change(&old);
        assert_ne!(old, new, "the test changes {name}");
        std::fs::write(path, new).unwrap();
    }
}

fn args(cases: &Path) -> ProveArgs {
    ProveArgs {
        rules: vec![RULE.to_string()],
        cases: Some(cases.to_path_buf()),
        runs: 1,
        control: false,
        backend: ProjectBackend::Api,
        finder_model: None,
        max_cost_usd: Some(500.0),
        client_engagement: true,
    }
}

/// What a command left.
struct Done {
    result: Result<Outcome, String>,
    /// Everything any model call was sent.
    sent: Vec<String>,
    estimate: String,
}

impl Done {
    fn outcome(&self) -> &Outcome {
        self.result.as_ref().expect("the command ran")
    }
    fn verdicts(&self) -> Vec<Verdict> {
        self.outcome()
            .rules
            .iter()
            .flat_map(|r| &r.runs)
            .map(|e| e.judgement.verdict)
            .collect()
    }
    fn refusal(&self) -> &str {
        assert!(self.sent.is_empty(), "a refusal comes before any call");
        self.result.as_ref().expect_err("refused")
    }
}

/// Run the command in the state folder that is set, the finder writing `answers`.
async fn command(args: ProveArgs, answers: Vec<Answer>) -> Done {
    command_at(1, args, answers).await
}

/// The same with every reply charged `price` times its base price.
async fn command_at(price: u64, args: ProveArgs, answers: Vec<Answer>) -> Done {
    command_while(&|_| {}, price, args, answers).await
}

/// The same, with `progress` told before each inspection.
async fn command_while(
    progress: &(dyn Fn(&str) + Sync),
    price: u64,
    args: ProveArgs,
    answers: Vec<Answer>,
) -> Done {
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let _dead_api = camerata_server::api_base::DeadApiGuard::set();
    let cases = args.cases.clone().unwrap();
    let mut folders = args.rules.iter().map(|rule| cases.join(rule));
    let root = folders
        .find(|folder| folder.is_dir())
        .unwrap_or_else(|| cases.join(RULE));
    let mut files = std::collections::BTreeMap::new();
    let mut folders = vec![String::new()];
    if !root.join(case::KEY_FILE).exists() {
        let inside = std::fs::read_dir(&root).unwrap().flatten();
        folders = inside
            .map(|e| format!("{}/", e.file_name().to_string_lossy()))
            .collect();
    }
    for side in folders
        .iter()
        .flat_map(|f| [case::FAULT, case::RIGHT].map(|side| format!("{f}{side}")))
        .filter(|side| root.join(side).is_dir())
    {
        for (repo, held) in arch_proof_kit::app_files(&root.join(&side)) {
            files.insert(format!("{side}/{repo}"), held);
        }
    }
    let spend = Arc::new(Spend::default());
    spend.set_price(price);
    let seen = Arc::new(Seen {
        bodies: Mutex::new(Vec::new()),
        written: Mutex::new(BTreeSet::new()),
        spend: spend.clone(),
        turns: AtomicUsize::new(0),
        other: AtomicBool::new(false),
    });
    let factory: AgentFactoryOverride = {
        let (seen, answers, files) = (seen.clone(), Arc::new(answers), Arc::new(files));
        Arc::new(move |meter| {
            Arc::new(Playback {
                meter,
                seen: seen.clone(),
                answers: answers.clone(),
                root: root.clone(),
                apps: files.clone(),
                compared: Arc::default(),
                kept: Mutex::new(HashMap::new()),
            }) as Arc<dyn PieceAgent>
        })
    };
    let sent = Arc::new(Mutex::new(Vec::new()));
    let model = Recording {
        model: rehearsal::Model {
            spend,
            calls: AtomicUsize::new(0),
        },
        sent: sent.clone(),
    };
    let tools = camerata_server::pinned_tools::fixtures::FakeTools::new();
    let estimate = Mutex::new(String::new());
    let result = Box::pin(with_agent_factory_override(
        factory,
        prove_with(
            args,
            true,
            &rehearsal::store(),
            Seams {
                llm: Some(&model),
                estimate_sink: &|text| estimate.lock().unwrap().push_str(text),
                progress,
                tools: Some(&tools.env),
            },
        ),
    ))
    .await;
    let mut all = seen.bodies.lock().unwrap().clone();
    all.extend(sent.lock().unwrap().iter().cloned());
    Done {
        result,
        sent: all,
        estimate: estimate.into_inner().unwrap(),
    }
}

/// No text of the keys, neither word for a side and no path of the cases is in any call.
fn no_key_was_sent(done: &Done, cases: &Cases, keys: &[&str]) {
    let mut forbidden: Vec<String> = [
        "fault/",
        "right/",
        "/fault",
        "/right",
        "key.toml",
        "lowest_severity",
        "highest_severity",
    ]
    .map(str::to_string)
    .to_vec();
    forbidden.push(cases.0.path().display().to_string());
    for file in keys {
        // The name of a case's own folder tells what the case is about.
        forbidden.extend(file.strip_suffix("/key.toml").map(str::to_string));
        let text = std::fs::read_to_string(cases.file(file)).unwrap();
        let key: toml::Value = toml::from_str(&text).unwrap();
        for c in key["case"].as_array().unwrap() {
            forbidden.push(c["id"].as_str().unwrap().to_string());
            forbidden.push(c["note"].as_str().unwrap().to_string());
        }
    }
    for body in &done.sent {
        for text in &forbidden {
            assert!(!body.contains(text.as_str()), "a call was sent `{text}`");
        }
    }
}

/// Run a test's body in a state folder of its own.
fn in_a_state_folder<F, Fut>(body: F)
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    rehearsal::on_a_big_stack(async move {
        let state = tempfile::tempdir().unwrap();
        let _guards = rehearsal::zero_token_env(state.path());
        body().await;
        assert!(
            camerata_server::run_store::list_runs().is_empty(),
            "no command saves a run that could be listed, resumed or exported as an inspection"
        );
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_good_case_passes_and_three_of_three_prove_the_rule() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let right_answer = || vec![answer("fault", FAULTY, RULE)];
        let done = command(args(cases.0.path()), right_answer()).await;
        let o = done.outcome();
        assert_eq!(done.verdicts(), [Verdict::Passed], "{o:#?}");
        assert_eq!(o.exit_code, EXIT_PASSED);
        assert_eq!(
            o.rules[0].standing,
            Standing::NotProven {
                passed: 1,
                needed: 3
            }
        );
        // Tokens and cost of the two inspections, for the rule and in the text.
        let used = &o.rules[0].usage;
        assert_eq!(used.inspections, 2);
        assert!(used.input_tokens > 0 && used.cost_usd > 0.0, "{used:?}");
        let text = camerata::prove_rule::report::text(o);
        assert!(text.contains("2 inspections, "), "{text}");
        // How the rule was read, and the tokens of each side apart.
        let sides = &o.rules[0].runs[0].sides;
        assert_eq!(sides.len(), 2);
        assert!(
            sides.iter().all(record::Side::alone_in_one_part),
            "{sides:?}"
        );
        assert_eq!(
            sides.iter().map(|s| s.usage.input_tokens).sum::<u64>(),
            used.input_tokens
        );
        assert!(
            text.contains("`fault`: rule read alone in one part"),
            "{text}"
        );
        assert!(
            text.contains("`right`: rule read alone in one part"),
            "{text}"
        );
        assert!(
            done.estimate.contains("2 inspections in all"),
            "{}",
            done.estimate
        );

        // The model was sent the rule's own text and the code, and nothing that gives the case away.
        assert!(done.sent.iter().any(|b| b.contains(RULE)));
        assert!(done.sent.iter().any(|b| b.contains("def carrier_price")));
        no_key_was_sent(&done, &cases, &["key.toml"]);

        // Two more in one command: three of three.
        let done = command(
            ProveArgs {
                runs: 2,
                ..args(cases.0.path())
            },
            right_answer(),
        )
        .await;
        assert_eq!(done.verdicts(), [Verdict::Passed, Verdict::Passed]);
        assert_eq!(done.outcome().rules[0].standing, Standing::Proven);
        let listed = status(&[], Some(cases.0.path().to_path_buf()))
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].standing, Standing::Proven);
        assert_eq!(listed[0].usage.inspections, 6);
        // How the fault got to the rule, and the settings that go with the result.
        assert!(
            text.contains("filed under the rule by the finder"),
            "{text}"
        );
        let kept = std::fs::read_to_string(record::folder().join(format!("{RULE}.jsonl"))).unwrap();
        assert!(kept.contains("\"efficiency\":{"), "{kept}");

        // A changed case makes the proof out of date. (A changed rule text: `record`'s tests.)
        cases.edit("right/acme-parcels/requirements.txt", |t| format!("{t}\n"));
        let listed = status(&[], Some(cases.0.path().to_path_buf()))
            .await
            .unwrap();
        assert_eq!(
            listed[0].standing,
            Standing::OutOfDate {
                changed: "the case".to_string()
            }
        );
    });
}

#[test]
#[serial_test::serial(process_env)]
fn it_fails_when_the_key_points_to_a_wrong_place() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        cases.edit("key.toml", |key| {
            key.lines()
                .filter(|l| !l.contains("answer = requests.get("))
                .map(|l| l.replace(FAULTY, "async def health() -> dict[str, str]:"))
                .collect::<Vec<_>>()
                .join("\n")
        });
        let done = command(args(cases.0.path()), vec![answer("fault", FAULTY, RULE)]).await;
        assert_eq!(done.verdicts(), [Verdict::Failed]);
        assert_eq!(done.outcome().exit_code, EXIT_FAILED);
        let judged = &done.outcome().rules[0].runs[0].judgement;
        assert_eq!(judged.found_severity, None);
        assert_eq!(judged.wrong.len(), 1, "{judged:?}");
        assert_eq!(judged.wrong[0].on, "elsewhere");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn it_fails_when_the_fault_is_in_right_too() {
    in_a_state_folder(|| async {
        // Copied over the fixed code, the key no longer fits: refused before any call is paid.
        let cases = Cases::new();
        std::fs::copy(
            cases.file(&format!("fault/{FILE}")),
            cases.file(&format!("right/{FILE}")),
        )
        .unwrap();
        let done = command(args(cases.0.path()), vec![answer("fault", FAULTY, RULE)]).await;
        let said = done.refusal();
        assert!(
            said.contains(RULE) && said.contains("cannot be used"),
            "{said}"
        );

        // Copied beside the fixed code, only the inspection of `right` can show it.
        let cases = Cases::new();
        cases.edit(&format!("right/{FILE}"), |text| {
            format!(
                "{text}\n\n@app.get(\"/parcels/{{parcel_id}}/price\")\nasync def price_of_parcel(\n    \
                 parcel_id: UUID,\n    customer: UUID = Depends(current_customer),\n    \
                 conn: asyncpg.Connection = Depends(connection),\n) -> dict:\n    \
                 parcel = await load_parcel(conn, customer, parcel_id)\n    {FAULTY}\n    return price\n"
            )
        });
        let both = vec![answer("fault", FAULTY, RULE), answer("right", FAULTY, RULE)];
        let done = command(args(cases.0.path()), both).await;
        assert_eq!(done.verdicts(), [Verdict::Failed]);
        let judged = &done.outcome().rules[0].runs[0].judgement;
        assert!(judged.found_severity.is_some());
        assert_eq!(judged.wrong.len(), 1, "{judged:?}");
        assert_eq!(judged.wrong[0].side, "right");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn it_fails_when_nothing_or_the_look_alike_is_reported() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let done = command(args(cases.0.path()), Vec::new()).await;
        assert_eq!(done.verdicts(), [Verdict::Failed]);
        assert_eq!(done.outcome().exit_code, EXIT_FAILED);
        let text = camerata::prove_rule::report::text(done.outcome());
        assert!(text.contains("missed"), "{text}");
        // `right` can no longer make it a pass, so it is not paid for, and that is said.
        assert_eq!(done.outcome().usage.inspections, 1);
        assert!(text.contains("`right` was not inspected"), "{text}");

        let both = vec![answer("fault", FAULTY, RULE), answer("fault", ALIKE, RULE)];
        let done = command(args(cases.0.path()), both).await;
        assert_eq!(done.verdicts(), [Verdict::Failed]);
        let judged = &done.outcome().rules[0].runs[0].judgement;
        assert_eq!(judged.wrong[0].on, "look-alike", "{judged:?}");
        // What the finder wrote is in the kept record, and printed for the wrong one.
        let kept = record::read(RULE).unwrap();
        let kept = &kept.last().unwrap().judgement;
        assert_eq!(kept.found.len(), 1, "{kept:?}");
        for (place, code) in [(&kept.found[0], FAULTY), (&kept.wrong[0], ALIKE)] {
            let words = place.words.as_ref().expect("the words are kept");
            assert_eq!(words.title, "Every other request waits for the carrier");
            assert!(
                words.explanation.contains("the process answers nobody"),
                "{words:?}"
            );
            assert_eq!(words.ai_severity.as_deref(), Some("high"));
            assert_eq!(words.code.as_deref(), Some(code));
        }
        let text = camerata::prove_rule::report::text(done.outcome());
        assert!(
            text.contains("      title: Every other request waits for the carrier"),
            "{text}"
        );
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_row_without_a_rule_is_listed_and_decides_nothing() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let named = "acme-carrier-key-in-a-header";
        let line = "return {\"Authorization\": f\"Bearer {CARRIER_KEY}\", \"Accept\": \"application/json\"}";
        let both = vec![answer("fault", FAULTY, RULE), answer("fault", line, named)];
        let done = command(args(cases.0.path()), both).await;
        assert_eq!(done.verdicts(), [Verdict::Passed]);
        let judged = &done.outcome().rules[0].runs[0].judgement;
        assert_eq!(judged.others.len(), 1, "{judged:?}");
        assert_eq!(judged.others[0].on, "elsewhere");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn the_control_run_replaces_the_rule_text() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let control = || ProveArgs {
            control: true,
            ..args(cases.0.path())
        };
        let done = command(control(), Vec::new()).await;
        assert_eq!(done.verdicts(), [Verdict::NotFound]);
        assert_eq!(done.outcome().exit_code, EXIT_PASSED);
        assert_eq!(done.outcome().usage.inspections, 1, "only `fault`");
        let holds = |text: &str| done.sent.iter().any(|b| b.contains(text));
        assert!(holds("year, month and day"), "the unrelated text is sent");
        let library = camerata_rules::load_corpus(Path::new(camerata_rules::DEFAULT_CORPUS_PATH))
            .await
            .unwrap();
        let rule = library.get_by_id(RULE).unwrap();
        assert!(!holds(&rule.title), "the rule's title is not sent");
        assert!(!holds(rule.options[0].directive.lines().next().unwrap()));
        assert!(choose::refusal(&library, RULE).is_none());

        // The fault is reported under a name of the model's own: said, and no failure.
        let own_name = vec![answer("fault", FAULTY, "acme-slow-route")];
        let done = command(control(), own_name).await;
        assert_eq!(done.verdicts(), [Verdict::SeenWithoutTheRule]);
        assert_eq!(done.outcome().exit_code, EXIT_PASSED);
        let text = camerata::prove_rule::report::text(done.outcome());
        assert!(
            text.contains("the finder sees this fault without the rule"),
            "{text}"
        );

        // It is filed under the rule although the rule's text was gone: the control failed.
        let done = command(control(), vec![answer("fault", FAULTY, RULE)]).await;
        assert_eq!(done.verdicts(), [Verdict::PulledToTheRule]);
        assert_eq!(done.outcome().exit_code, EXIT_FAILED);

        // A control run is kept and never counts.
        assert_eq!(done.outcome().rules[0].standing, Standing::NoResult);
        let kept = record::read(RULE).unwrap();
        assert!(kept.iter().all(|e| e.control));
        let names: Vec<Verdict> = kept.iter().map(|e| e.judgement.verdict).collect();
        assert_eq!(
            names,
            [
                Verdict::NotFound,
                Verdict::SeenWithoutTheRule,
                Verdict::PulledToTheRule
            ]
        );
    });
}

#[test]
#[serial_test::serial(process_env)]
fn it_refuses_before_any_call() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let with = |change: &dyn Fn(&mut ProveArgs)| {
            let mut a = args(cases.0.path());
            change(&mut a);
            a
        };
        let done = command(with(&|a| a.max_cost_usd = None), Vec::new()).await;
        assert!(done.refusal().contains("--max-cost-usd"));
        assert!(done.estimate.contains("Estimated cost"), "printed first");

        let done = command(with(&|a| a.max_cost_usd = Some(0.01)), Vec::new()).await;
        assert!(done.refusal().contains("more than --max-cost-usd"));

        // Every refused rule is named at once.
        let done = command(
            with(&|a| {
                a.rules = vec![
                    "ACME-NOT-A-RULE-1".to_string(),
                    "SEC-NO-END-OF-LIFE-RUNTIME-1".to_string(),
                    "SEC-NO-OPEN-REDIRECT-1".to_string(),
                ]
            }),
            Vec::new(),
        )
        .await;
        let said = done.refusal();
        for part in ["is not a rule", "free tests cover it", "has no case yet"] {
            assert!(said.contains(part), "{part}: {said}");
        }

        let done = command(
            with(&|a| {
                a.backend = ProjectBackend::Cli;
                a.client_engagement = true;
            }),
            Vec::new(),
        )
        .await;
        assert!(done.refusal().contains("--internal"));
        assert!(record::rules().is_empty(), "nothing was kept");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn results_that_cannot_be_read_or_written_refuse_before_any_call() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let file = record::folder().join(format!("{RULE}.jsonl"));
        std::fs::create_dir_all(record::folder()).unwrap();
        std::fs::write(&file, "{ damaged\n").unwrap();
        let done = command(args(cases.0.path()), Vec::new()).await;
        assert!(done.refusal().contains("line 1 does not read"));
        // No file can be made in a place that is no folder.
        std::fs::remove_dir_all(record::folder()).unwrap();
        std::fs::write(record::folder(), "").unwrap();
        let done = command(args(cases.0.path()), Vec::new()).await;
        assert!(done.refusal().contains("rule-proofs"));
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_paid_result_that_cannot_be_kept_is_still_printed() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        // The file turns into a folder once the first inspection starts.
        let break_it = |_: &str| {
            let file = record::folder().join(format!("{RULE}.jsonl"));
            std::fs::remove_file(&file).ok();
            std::fs::create_dir_all(&file).unwrap();
        };
        let two = ProveArgs {
            runs: 2,
            ..args(cases.0.path())
        };
        let good = vec![answer("fault", FAULTY, RULE)];
        let done = command_while(&break_it, 1, two, good).await;
        let o = done.outcome();
        assert_eq!(done.verdicts(), [Verdict::Passed], "no second one is paid");
        assert_eq!(o.exit_code, EXIT_CANNOT_JUDGE);
        assert!(o.usage.cost_usd > 0.0);
        let text = camerata::prove_rule::report::text(o);
        assert!(text.contains("could not be kept"), "{text}");
        assert!(text.contains(&format!("{RULE}.jsonl")), "{text}");
        assert!(text.contains("the fault was found"), "{text}");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_failed_result_that_cannot_be_kept_says_that_status_will_not_know_it() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let break_it = |_: &str| {
            let file = record::folder().join(format!("{RULE}.jsonl"));
            std::fs::remove_file(&file).ok();
            std::fs::create_dir_all(&file).unwrap();
        };
        let nothing = Vec::new();
        let done = command_while(&break_it, 1, args(cases.0.path()), nothing).await;
        let o = done.outcome();
        assert_eq!(o.exit_code, EXIT_FAILED);
        let text = camerata::prove_rule::report::text(o);
        assert!(text.contains("a later `--status` does not know"), "{text}");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn status_refuses_an_unknown_id() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let ids = [RULE.to_string(), "ACME-NOT-A-RULE-1".to_string()];
        let said = status(&ids, Some(cases.0.path().to_path_buf()))
            .await
            .expect_err("refused");
        assert!(said.contains("ACME-NOT-A-RULE-1 is not a rule"), "{said}");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_repetition_the_limit_has_no_room_for_is_not_started() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let good = || vec![answer("fault", FAULTY, RULE)];
        let one = command(args(cases.0.path()), good()).await;
        let (estimate, spent) = (one.outcome().estimate_usd, one.outcome().usage.cost_usd);
        // The limit holds the estimate of three repetitions, and the first one alone costs 2.2
        // times its estimate: then no second one fits.
        let price = (2.2 * estimate / spent).round() as u64;
        let done = command_at(
            price,
            ProveArgs {
                runs: 3,
                max_cost_usd: Some(estimate * 3.0 + 0.01),
                ..args(cases.0.path())
            },
            good(),
        )
        .await;
        let o = done.outcome();
        assert_eq!(done.verdicts(), [Verdict::Passed], "{o:#?}");
        let why = o.stopped.as_deref().expect("it says why it stopped");
        assert!(why.contains("before repetition 2"), "{why}");
        assert_eq!(o.exit_code, EXIT_CANNOT_JUDGE);
    });
}

/// One repetition whose `fault` costs `times` its estimate, under a limit that just holds the
/// estimate of the repetition.
async fn with_a_fault_that_costs(times: f64, cases: &Cases) -> Done {
    let good = || vec![answer("fault", FAULTY, RULE)];
    let one = command(args(cases.0.path()), good()).await;
    let o = one.outcome();
    let of_fault = o.rules[0].runs[0].sides[0].usage.cost_usd;
    let price = (times * o.estimate_usd / 2.0 / of_fault).round() as u64;
    let limited = ProveArgs {
        max_cost_usd: Some(o.estimate_usd + 0.01),
        ..args(cases.0.path())
    };
    command_at(price, limited, good()).await
}

#[test]
#[serial_test::serial(process_env)]
fn right_is_not_started_when_the_limit_has_no_room_for_it() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        // The smallest limit the command takes is enough for a cost the estimate expects.
        let done = with_a_fault_that_costs(0.7, &cases).await;
        assert_eq!(done.verdicts(), [Verdict::Passed], "{:#?}", done.outcome());

        let done = with_a_fault_that_costs(1.3, &cases).await;
        let o = done.outcome();
        assert_eq!(o.usage.inspections, 1, "{o:#?}");
        assert!(o.usage.cost_usd < o.limit_usd, "{o:#?}");
        let why = o.stopped.as_deref().expect("it says why it stopped");
        assert!(why.contains("`right` was not started"), "{why}");
        // What was paid for is judged as far as it goes and kept, and it is no pass.
        assert_eq!(done.verdicts(), [Verdict::NotJudged]);
        assert_eq!(o.exit_code, EXIT_CANNOT_JUDGE);
        assert_eq!(record::read(RULE).unwrap().len(), 4, "two each time");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn an_inspection_stops_part_way_when_its_real_cost_reaches_the_limit() {
    in_a_state_folder(|| async {
        let cases = Cases::new();
        let done = with_a_fault_that_costs(4.0, &cases).await;
        let o = done.outcome();
        assert_eq!(o.usage.inspections, 1, "{o:#?}");
        assert_eq!(done.verdicts(), [Verdict::NotJudged]);
        let why = o.rules[0].runs[0].judgement.not_judged.join("; ");
        assert!(why.contains("spend limit"), "{why}");
        assert!(
            o.usage.cost_usd < 1.8 * o.estimate_usd,
            "it did not go on to all of its cost, twice the limit: {o:#?}"
        );
        assert_eq!(o.exit_code, EXIT_CANNOT_JUDGE);
    });
}

/// The rule with a pair of cases: the server only passes the card on, or it keeps the number too.
const CARD_RULE: &str = "ARCH-NO-PAN-STORAGE-1";
const CARD_KEYS: [&str; 2] = ["card-kept/key.toml", "card-passed-on/key.toml"];
const KEPT: (&str, &str) = (
    "card-kept",
    "[booking.id, intent.id, booking.due_cents, method.card?.brand, form.data.number],",
);
const PASSED_ON: (&str, &str) = (
    "card-passed-on",
    "const method = await stripe.paymentMethods.create({ type: \"card\", card: form.data });",
);

/// The fault of one case of the pair, rated `severity` by the finder.
fn card((case, code): (&str, &str), severity: &str) -> Answer {
    Answer {
        app: format!("{case}/fault/acme-ferry-bookings"),
        path: "src/bookings.ts".to_string(),
        code: code.to_string(),
        quote: None,
        label: CARD_RULE.to_string(),
        severity: severity.to_string(),
        title: "The server handles full card numbers".to_string(),
        what: "The payment route takes the full number and the security code.".to_string(),
        why: "Whoever reads them can pay with the card.".to_string(),
        business: "The business has to answer for lost cards.".to_string(),
        fix: "Let the browser hand the card to Stripe and take a payment method id.".to_string(),
        ways: None,
        unsure_why: None,
    }
}

fn card_args(cases: &Cases) -> ProveArgs {
    ProveArgs {
        rules: vec![CARD_RULE.to_string()],
        ..args(cases.0.path())
    }
}

#[test]
#[serial_test::serial(process_env)]
fn a_pair_of_cases_proves_that_the_severity_follows_the_code() {
    in_a_state_folder(|| async {
        let cases = Cases::of(CARD_RULE);
        let good = || vec![card(KEPT, "critical"), card(PASSED_ON, "high")];
        let done = command(card_args(&cases), good()).await;
        let o = done.outcome();
        assert_eq!(
            done.verdicts(),
            [Verdict::Passed, Verdict::Passed],
            "{o:#?}"
        );
        assert_eq!(o.exit_code, EXIT_PASSED);
        assert_eq!(o.usage.inspections, 4, "two cases, two sides each");
        assert_eq!(o.rules.len(), 1, "one rule");
        assert_eq!(o.rules[0].severity, SeverityProof::NotProven);
        assert!(
            done.estimate
                .contains("1 rule, 2 cases, 1 repetition each, 4 inspections in all"),
            "{}",
            done.estimate
        );
        no_key_was_sent(&done, &cases, &CARD_KEYS);

        let twice = ProveArgs {
            runs: 2,
            ..card_args(&cases)
        };
        let done = command(twice, good()).await;
        let rule = &done.outcome().rules[0];
        assert_eq!(rule.standing, Standing::Proven);
        assert_eq!(rule.severity, SeverityProof::Proven);
        let listed = status(&[], Some(cases.0.path().to_path_buf()))
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].severity, SeverityProof::Proven);
        let text = camerata::prove_rule::report::status_text(&listed);
        for part in [
            "ARCH-NO-PAN-STORAGE-1: PROVEN",
            "  severity: proven",
            "case card-kept, at least critical expected: PROVEN",
            "case card-passed-on, high expected: PROVEN",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_serious_case_rated_too_low_and_a_mild_one_rated_too_severe_fail() {
    in_a_state_folder(|| async {
        let cases = Cases::of(CARD_RULE);
        let same = vec![card(KEPT, "medium"), card(PASSED_ON, "critical")];
        let done = command(card_args(&cases), same).await;
        let o = done.outcome();
        assert_eq!(
            done.verdicts(),
            [Verdict::RatedTooLow, Verdict::RatedTooSevere],
            "{o:#?}"
        );
        assert_eq!(o.exit_code, EXIT_FAILED);
        assert_eq!(o.usage.inspections, 2, "`right` can change nothing");
        let text = camerata::prove_rule::report::text(o);
        for part in [
            // The engine raises the answer to the minimum of the rule, which is still too low here.
            "case card-kept, repetition 1: FAILED on the severity: found, but rated high, at \
             least critical expected",
            "found, high (the AI itself rated it medium)",
            "case card-passed-on, repetition 1: FAILED on the severity: found, but rated \
             critical, too severe: at most high expected",
            "severity: not proven",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(!text.contains("missed"), "{text}");
    });
}

#[test]
#[serial_test::serial(process_env)]
fn the_severity_that_reaches_triage_counts_and_the_ais_own_stands_beside_it() {
    in_a_state_folder(|| async {
        let cases = Cases::of(CARD_RULE);
        // The engine raises an answer to the minimum of its rule, which is high here. This one goes
        // further, because its reason says that anybody can read card numbers.
        let raised = Answer {
            why: "Anybody can read every card number without logging in.".to_string(),
            ..card(KEPT, "medium")
        };
        let done = command(card_args(&cases), vec![raised, card(PASSED_ON, "high")]).await;
        let o = done.outcome();
        assert_eq!(
            done.verdicts(),
            [Verdict::Passed, Verdict::Passed],
            "{o:#?}"
        );
        let judged = &o.rules[0].runs[0].judgement;
        assert_eq!(judged.found_severity.as_deref(), Some("critical"));
        assert_eq!(judged.ai_severity.as_deref(), Some("medium"));
        let text = camerata::prove_rule::report::text(o);
        assert!(
            text.contains("found, critical (the AI itself rated it medium)"),
            "{text}"
        );
    });
}

#[test]
#[serial_test::serial(process_env)]
fn the_model_is_asked_the_same_whatever_severity_the_key_expects() {
    in_a_state_folder(|| async {
        let cases = Cases::of(CARD_RULE);
        let good = || vec![card(KEPT, "critical"), card(PASSED_ON, "high")];
        let stated = command(card_args(&cases), good()).await;
        for key in CARD_KEYS {
            cases.edit(key, |text| {
                let kept = text.lines().filter(|l| !l.contains("est_severity = "));
                kept.collect::<Vec<_>>().join("\n")
            });
        }
        let silent = command(card_args(&cases), good()).await;
        assert_eq!(silent.outcome().rules[0].severity, SeverityProof::NoCase);
        assert_eq!(stated.sent.len(), silent.sent.len());
        assert!(!stated.sent.is_empty());
        // Each request has a random delimiter token of its own; everything else is compared.
        let plain = |body: &String| match body.split_once("delimiter token is ") {
            Some((_, rest)) => body.replace(rest.split('.').next().unwrap(), "TOKEN"),
            None => body.clone(),
        };
        for (a, b) in stated.sent.iter().zip(&silent.sent) {
            let (a, b) = (plain(a), plain(b));
            assert!(a == b, "the key changed what a call was sent");
        }
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_folder_that_is_a_case_and_holds_another_is_refused() {
    in_a_state_folder(|| async {
        let cases = Cases::of(CARD_RULE);
        std::fs::copy(cases.file("card-kept/key.toml"), cases.file("key.toml")).unwrap();
        let done = command(card_args(&cases), Vec::new()).await;
        assert!(done.refusal().contains("give each case a folder"));
    });
}

/// Put another finder model into the kept results of `case`, or of every case.
fn made_by_another_model(rule: &str, case: Option<&str>) {
    let file = record::folder().join(format!("{rule}.jsonl"));
    let kept = record::read(rule).unwrap();
    let lines = kept.into_iter().map(|mut e| {
        if case.is_none_or(|c| c == e.case) {
            e.models[0] = "finder: acme-model".to_string();
        }
        serde_json::to_string(&e).unwrap() + "\n"
    });
    std::fs::write(file, lines.collect::<String>()).unwrap();
}

#[test]
#[serial_test::serial(process_env)]
fn status_says_in_one_line_that_a_proof_is_of_another_model() {
    in_a_state_folder(|| async {
        let cases = Cases::of(CARD_RULE);
        let three = ProveArgs {
            runs: 3,
            ..card_args(&cases)
        };
        let good = vec![card(KEPT, "critical"), card(PASSED_ON, "high")];
        let done = command(three, good).await;
        let rule = &done.outcome().rules[0];
        assert_eq!(rule.severity, SeverityProof::Proven);
        let now = rule.runs[0].models[0].clone();
        let shown = || async {
            let listed = status(&[], Some(cases.0.path().to_path_buf()));
            let listed = listed.await.unwrap();
            let text = camerata::prove_rule::report::status_text(&listed);
            (listed, text)
        };
        let (_, text) = shown().await;
        assert!(!text.contains("another model"), "{text}");

        // One model passed one case and another the other: no model passed both.
        made_by_another_model(CARD_RULE, Some("card-kept"));
        let (listed, text) = shown().await;
        assert_ne!(listed[0].standing, Standing::Proven, "{text}");
        assert_eq!(listed[0].severity, SeverityProof::NotProven, "{text}");
        assert!(!text.contains("severity: proven"), "{text}");

        made_by_another_model(CARD_RULE, None);
        let (listed, text) = shown().await;
        assert_eq!(listed[0].standing, Standing::Proven, "{text}");
        let other =
            format!("by another model than the one set now (finder: acme-model; now {now})");
        for start in [
            "ARCH-NO-PAN-STORAGE-1: PROVEN",
            "  severity: proven",
            "  case card-kept, at least critical expected: PROVEN",
        ] {
            let line = text.lines().find(|l| l.starts_with(start));
            assert!(line.is_some_and(|l| l.contains(&other)), "{start}: {text}");
        }
    });
}

/// A critical fault of a real case: the finder names the line of `code` and quotes `quote`.
struct Quoted {
    rule: &'static str,
    case: &'static str,
    app: &'static str,
    path: &'static str,
    code: &'static str,
    quote: &'static str,
}

impl Quoted {
    fn answer(&self, quote: &str) -> Answer {
        Answer {
            app: format!("{}/fault/{}", self.case, self.app),
            path: self.path.to_string(),
            code: self.code.to_string(),
            quote: Some(quote.to_string()),
            label: self.rule.to_string(),
            severity: "critical".to_string(),
            title: "Everybody can read what belongs to others".to_string(),
            what: "The rights are given to every signed-in user.".to_string(),
            why: "Each of them reads the entries of all the others.".to_string(),
            business: "The school has to report the leak.".to_string(),
            fix: "Let each user read only their own entries.".to_string(),
            ways: None,
            unsure_why: None,
        }
    }
}

/// Two quotes as a model wrote them: over several lines away from the line it named, and with
/// parts left out. Each was held for review although the code is in the file.
const QUOTED: [Quoted; 2] = [
    Quoted {
        rule: "SUPABASE-RLS-ENABLED-1",
        case: "table-of-the-children",
        app: "acme-swim-school",
        path: "supabase/migrations/20261103090000_swim_school.sql",
        code: "create table public.children (",
        quote: "revoke all on public.children from anon, authenticated;\n\
                grant select, insert, update on public.children to authenticated;",
    },
    Quoted {
        rule: "SUPABASE-FUNC-DEFINER-CROSS-TENANT-READ-1",
        case: "papers-of-the-learners",
        app: "acme-driving-school",
        path: "supabase/migrations/20260803120000_driving_school.sql",
        code: "create function public.papers_for_test(p_learner uuid)",
        quote: "create function public.papers_for_test(p_learner uuid)\n\
                ...\n\
                security definer\n\
                ...\n   \
                where t.learner_id = p_learner;\n\
                $$;\n\n\
                revoke execute on function public.papers_for_test(uuid) from public;\n\
                grant execute on function public.papers_for_test(uuid) to anon, authenticated;",
    },
];

#[test]
#[serial_test::serial(process_env)]
fn a_finding_whose_quote_covers_several_lines_is_found_and_an_altered_one_is_held() {
    in_a_state_folder(|| async {
        for real in QUOTED {
            let cases = Cases::of(real.rule);
            let args = || ProveArgs {
                rules: vec![real.rule.to_string()],
                ..args(cases.0.path())
            };
            let verdict = |done: &Done| {
                let mut runs = done.outcome().rules.iter().flat_map(|r| &r.runs);
                let of_the_case = runs.find(|run| run.case == real.case).unwrap();
                of_the_case.judgement.verdict
            };
            let done = command(args(), vec![real.answer(real.quote)]).await;
            assert_eq!(verdict(&done), Verdict::Passed, "{:#?}", done.result);
            // The last line gives the right to somebody else than the file does.
            let altered = real.quote.replace("authenticated;", "everybody_else;");
            assert_ne!(altered, real.quote);
            let done = command(args(), vec![real.answer(&altered)]).await;
            assert_eq!(verdict(&done), Verdict::FoundButHeld, "{}", real.case);
        }
    });
}

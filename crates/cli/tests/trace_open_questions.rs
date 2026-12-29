//! The step that traces open questions, in a whole inspection and by itself on a saved run, with no
//! model. The app has two jobs that each trust their event. The reviewer of the part leaves both
//! open. One event is only sent with a path the app reads from its own row, the other one's payload
//! holds a link that confirms an address and goes to the log.
#![allow(clippy::unwrap_used)]

mod arch_proof_kit;
mod rehearsal;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arch_proof_kit::{play_compared, Answer, Compared, Played};
use camerata::trace_questions_cmd::{trace_questions, TraceArgs};
use camerata_server::ai_audit::agent_finder::api_agent::ApiPieceAgent;
use camerata_server::ai_audit::agent_finder::run::{
    with_agent_factory_override, AgentFactoryOverride,
};
use camerata_server::ai_audit::agent_finder::PieceAgent;
use camerata_server::llm::ProjectBackend;
use serde_json::{json, Value};

const APP: &str = "acme-files";
const SWITCH: &str = "CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS";
const PATH_RULE: &str = "ARCH-BOUNDARY-VALIDATION-1";
const LOG_RULE: &str = "SEC-NO-SENSITIVE-DATA-IN-LOGS-1";
const OUTSIDE_THE_PART: &str = "are outside this part, so it is not settled.";

fn apps() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/open-questions")
}

/// What the reviewer of the part reports about one job.
fn reported(path: &str, code: &str, label: &str, title: &str, open: &str) -> Answer {
    Answer {
        app: APP.to_string(),
        path: path.to_string(),
        code: code.to_string(),
        quote: None,
        label: label.to_string(),
        severity: "medium".to_string(),
        title: title.to_string(),
        what: "The job uses what its event holds as it comes in.".to_string(),
        why: "Nothing in this file looks at it first.".to_string(),
        business: "A stranger could reach the data of other people.".to_string(),
        fix: "Look at the value before it is used.".to_string(),
        ways: None,
        unsure_why: Some(format!(
            "The senders of this event, {open}, {OUTSIDE_THE_PART}"
        )),
    }
}

fn both_jobs() -> Vec<Answer> {
    let (clear, mail) = ("src/jobs/clear-copy.ts", "src/jobs/send-mail.ts");
    vec![
        reported(
            clear,
            "await storage.remove(event.data.path);",
            PATH_RULE,
            "The job removes any path it is handed",
            "who choose the path",
        ),
        reported(
            mail,
            "console.log(\"mail requested\", event.data);",
            LOG_RULE,
            "The job logs the whole event",
            "who choose what is logged",
        ),
    ]
}

/// What the agent finds for both, in the order of the questions.
fn found() -> Vec<Value> {
    let one = |n: u32, event: &str, place: (&str, usize, &str), rest: Value| {
        let (path, line, quote) = place;
        let mut answer = json!({
            "n": n, "value": "what the event holds", "others_can_send": "no",
            "reached_by": [{ "kind": "event", "name": event }],
            "suppliers": [{ "path": format!("1-{APP}/{path}"), "line": line, "quote": quote,
                            "from": "app", "how": "built by the app itself" }],
        });
        let rest = rest.as_object().unwrap().clone();
        answer.as_object_mut().unwrap().extend(rest);
        answer
    };
    vec![
        one(
            1,
            "file/replaced",
            ("src/routes/replace.ts", 6, "data: { path: row.oldPath }"),
            json!({ "answer": "no_fault", "why": "the only sender takes the path from its own row" }),
        ),
        one(
            2,
            "mail/requested",
            ("src/routes/sign-up.ts", 9, "data: { to: email, link }"),
            json!({ "answer": "fault", "severity": "high",
                    "why": "the log holds a link with which anybody can confirm the address" }),
        ),
    ]
}

async fn inspected(traced: Vec<Value>) -> (Value, Played) {
    let compared = Compared {
        traced,
        ..Compared::default()
    };
    let played = play_compared(&apps(), &[APP], both_jobs(), compared).await;
    (report_of(&played), played)
}

fn report_of(played: &Played) -> Value {
    let report = std::fs::read_to_string(played.run.join("report.json")).unwrap();
    serde_json::from_str(&report).unwrap()
}

fn rows<'a>(report: &'a Value, list: &str, rule: &str) -> Vec<&'a Value> {
    let rows = report[list].as_array().unwrap().iter();
    rows.filter(|f| f["rule_id"] == rule).collect()
}

#[test]
#[serial_test::serial(process_env)]
fn an_inspection_settles_what_a_part_left_open() {
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let state = tempfile::tempdir().unwrap();
        let _guards = rehearsal::zero_token_env(state.path());
        let _on = camerata_test_env::EnvGuard::set(SWITCH, "true");
        let (report, _played) = inspected(found()).await;

        assert!(rows(&report, "findings", PATH_RULE).is_empty());
        let [aside] = rows(&report, "discarded", PATH_RULE)[..] else {
            panic!("one row is set aside: {:#?}", report["failed_passes"]);
        };
        let kept = aside["captures"]["traced-question"].as_str().unwrap();
        assert!(kept.contains("src/routes/replace.ts"), "{kept}");

        let [fault] = rows(&report, "findings", LOG_RULE)[..] else {
            panic!("the other row stays");
        };
        assert_eq!(fault["severity"], "high");
        assert_ne!(fault["captures"]["finder-sure"], "unsure", "{fault:#?}");
        let detail = fault["detail"].as_str().unwrap();
        assert!(detail.contains("src/routes/sign-up.ts"), "{detail}");
    });
}

/// An agent for every call that traces with `answers`, on the machinery of the real API backend.
fn tracer(answers: Vec<Value>) -> AgentFactoryOverride {
    let seen = Arc::new(arch_proof_kit::Seen {
        bodies: Mutex::default(),
        written: Mutex::default(),
        spend: Arc::default(),
        turns: 0.into(),
        other: false.into(),
    });
    Arc::new(move |meter| {
        Arc::new(arch_proof_kit::Playback {
            meter,
            seen: seen.clone(),
            answers: Arc::default(),
            root: PathBuf::new(),
            apps: Arc::default(),
            compared: Arc::new(Compared {
                traced: answers.clone(),
                ..Compared::default()
            }),
            kept: Mutex::<std::collections::HashMap<String, Arc<ApiPieceAgent>>>::default(),
        }) as Arc<dyn PieceAgent>
    })
}

fn args(played: &Played, limit: Option<f64>) -> TraceArgs {
    let run = played.run.file_name().unwrap().to_str().unwrap();
    TraceArgs {
        run: run.to_string(),
        backend: ProjectBackend::Api,
        model: None,
        max_cost_usd: limit,
        json: false,
        client_engagement: true,
    }
}

async fn by_itself(args: TraceArgs) -> (Result<(String, i32), String>, String) {
    let told = Mutex::new(String::new());
    let before = |text: &str| told.lock().unwrap().push_str(text);
    let creds = rehearsal::store();
    let step = Box::pin(trace_questions(&args, &creds, true, None, &before));
    let result = with_agent_factory_override(tracer(found()), step).await;
    let told = told.lock().unwrap().clone();
    (result, told)
}

#[test]
#[serial_test::serial(process_env)]
fn the_command_traces_a_saved_run_and_changes_nothing_in_it() {
    rehearsal::on_a_big_stack(async move {
        let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
        let state = tempfile::tempdir().unwrap();
        let _guards = rehearsal::zero_token_env(state.path());
        // The inspection was made with the step switched off.
        let _off = camerata_test_env::EnvGuard::set(SWITCH, "false");
        let (report, played) = inspected(Vec::new()).await;
        assert_eq!(rows(&report, "findings", PATH_RULE).len(), 1);
        assert_eq!(rows(&report, "findings", LOG_RULE).len(), 1);

        let (refused, told) = by_itself(args(&played, None)).await;
        assert!(refused.unwrap_err().contains("--max-cost-usd"));
        assert!(told.contains("left 2 questions open"), "{told}");
        let (refused, _) = by_itself(args(&played, Some(0.01))).await;
        assert!(refused.unwrap_err().contains("above --max-cost-usd"));

        let (done, _) = by_itself(args(&played, Some(50.0))).await;
        let (text, code) = done.unwrap();
        assert_eq!(code, 0, "{text}");
        for part in [
            "who choose the path",
            "src/routes/replace.ts:6: data: { path: row.oldPath }",
            "answer: no fault: the only sender takes the path from its own row",
            "src/jobs/clear-copy.ts:8 ARCH-BOUNDARY-VALIDATION-1: medium -> no problem",
            "src/routes/sign-up.ts:9: data: { to: email, link }",
            "answer: a fault:",
            "src/jobs/send-mail.ts:8 SEC-NO-SENSITIVE-DATA-IN-LOGS-1: medium -> high",
            "2 of 2 questions settled",
        ] {
            assert!(text.contains(part), "{part} is in:\n{text}");
        }
        let as_json = TraceArgs {
            json: true,
            ..args(&played, Some(50.0))
        };
        let (text, _) = by_itself(as_json).await.0.unwrap();
        let answers: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(answers["questions"][1]["rows"][0]["now"], "high");
        assert_eq!(report_of(&played), report, "the saved run is as it was");

        // Other code says nothing about these findings.
        let record = std::fs::read_to_string(played.run.join("run.json")).unwrap();
        let record: Value = serde_json::from_str(&record).unwrap();
        let folder = Path::new(record["repos"][0]["dir"].as_str().unwrap());
        std::fs::write(folder.join("src/routes/replace.ts"), "export {};\n").unwrap();
        let (refused, _) = by_itself(args(&played, Some(50.0))).await;
        assert!(refused.is_err(), "{refused:?}");
    });
}

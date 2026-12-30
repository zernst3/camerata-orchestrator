//! The store and its routes: what is kept, where a late answer lands, what a write that fails
//! leaves, and where a conversation stands after another inspection.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_secrets::fixtures::planted;
use camerata_secrets::SecretShape;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::inspections::{InspectionEntry, InspectionKind};
use crate::onboard::{AuditedRef, Finding, ScanReport};
use crate::{router, AppState};

const REPO: &str = "acme/app";
const SAID: &str = "PRIVATE-WORDS-OF-THE-REVIEWER";

/// A project over a data folder on disk.
struct Rig {
    dir: tempfile::TempDir,
    state: AppState,
    pid: String,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().expect("a folder");
    let state = AppState::from_data_dir(dir.path());
    let project = state.projects.create("Acme", vec![REPO.to_string()]);
    let pid = project.expect("a project").id;
    Rig { dir, state, pid }
}

/// `(rule, path, line, code)` of a row.
type Row<'a> = (&'a str, &'a str, usize, &'a str);
const A: Row = ("SEC-1", "src/a.rs", 10, "let a = secret();");
const B: Row = ("SEC-2", "src/b.rs", 40, "run(user_input)");
/// [`B`] after its code was edited: another key, the same finding.
const B_EDITED: Row = ("SEC-2", "src/b.rs", 41, "run(sanitize_badly(user_input))");

impl Rig {
    /// Record an inspection with `rows`. Returns their keys.
    fn inspect(&self, day: u32, rows: &[Row]) -> Vec<String> {
        let mut report = ScanReport::gated(&[REPO.to_string()]);
        report.gated = false;
        let finding = |(rule, path, line, code): &Row| Finding {
            repo: REPO.to_string(),
            path: path.to_string(),
            line: *line,
            rule_id: rule.to_string(),
            severity: "high".to_string(),
            snippet: code.to_string(),
            detail: "d".to_string(),
            ..Finding::default()
        };
        report.findings = rows.iter().map(finding).collect();
        report.provenance.audited_refs = vec![AuditedRef {
            repo: REPO.to_string(),
            sha: None,
            branch: None,
            origin_url: None,
            default_branch: None,
            dirty: false,
        }];
        report.provenance.started_at = format!("2026-11-{day:02}T10:00:00Z");
        report.provenance.finished_at = format!("2026-11-{day:02}T10:30:00Z");
        let entry = InspectionEntry::from_report(&self.pid, report, InspectionKind::Full);
        let entry = self.state.inspections.append(entry).expect("recorded");
        let key = |(rule, ..): &Row| {
            let mut rows = entry.report.findings.iter();
            let row = rows.find(|f| f.rule_id == *rule).expect("the row");
            row.site_key.clone()
        };
        rows.iter().map(key).collect()
    }

    async fn call(&self, method: &str, rest: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/projects/{}{rest}", self.pid))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a request");
        let answer = router(self.state.clone()).oneshot(request).await;
        let answer = answer.expect("an answer");
        let status = answer.status();
        let bytes = answer.into_body().collect().await.expect("a body");
        let body = serde_json::from_slice(&bytes.to_bytes()).expect("json");
        (status, body)
    }

    async fn ok(&self, method: &str, rest: &str, body: Value) -> Value {
        let (status, body) = self.call(method, rest, body).await;
        assert_eq!(status, StatusCode::OK, "{method} {rest}: {body}");
        body
    }

    /// Ask on the row `key`, on its conversation when `chat` names one.
    async fn ask(&self, key: &str, chat: &Value, question: &str) -> Value {
        let body = json!({ "chat": chat, "key": key, "question": question });
        self.ok("POST", "/chats/ask", body).await
    }

    async fn answer(&self, asked: &Value, text: &str) -> (StatusCode, Value) {
        let chat = asked["chat"].as_str().expect("a chat");
        let body = json!({ "exchange": asked["exchange"], "answer": { "text": text } });
        self.call("POST", &format!("/chats/{chat}/answer"), body)
            .await
    }

    async fn open(&self, key: &str) -> Value {
        let key: String = key.bytes().map(|b| format!("%{b:02X}")).collect();
        self.ok("GET", &format!("/chats/open?key={key}"), Value::Null)
            .await
    }

    async fn list(&self) -> Value {
        self.ok("GET", "/chats", Value::Null).await
    }

    fn file(&self) -> PathBuf {
        self.state.row_chats.file_for(&self.pid).expect("on disk")
    }
}

/// The questions and answers of an opened conversation.
fn said(opened: &Value) -> Vec<(String, Option<String>)> {
    let exchanges = opened["chat"]["exchanges"].as_array().expect("a chat");
    let text = |v: &Value| v.as_str().map(str::to_string);
    exchanges
        .iter()
        .map(|e| {
            let question = text(&e["question"]).expect("a question");
            (question, text(&e["answer"]["text"]))
        })
        .collect()
}

fn pair(question: &str, answer: Option<&str>) -> (String, Option<String>) {
    (question.to_string(), answer.map(str::to_string))
}

/// The files under `root` that hold `needle`.
fn holding(root: &Path, needle: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(root).expect("a folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(holding(&path, needle));
        } else if std::fs::read(&path)
            .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
        {
            out.push(path);
        }
    }
    out
}

#[tokio::test]
async fn an_answer_lands_on_the_row_its_question_was_asked_on() {
    let rig = rig();
    let keys = rig.inspect(2, &[A, B]);
    assert_eq!(rig.open(&keys[0]).await["chat"], Value::Null, "none yet");

    let on_a = rig.ask(&keys[0], &Value::Null, "Is A reachable?").await;
    let on_b = rig.ask(&keys[1], &Value::Null, "Is B reachable?").await;
    assert_ne!(on_a["chat"], on_b["chat"]);
    // B is answered first, and A long after the person went to B.
    rig.answer(&on_b, "B is.").await;
    rig.answer(&on_a, "A is not.").await;
    let more = rig.ask(&keys[0], &on_a["chat"], "Why not?").await;
    assert_eq!(more["chat"], on_a["chat"], "it goes on");

    let (a, b) = (rig.open(&keys[0]).await, rig.open(&keys[1]).await);
    assert_eq!(
        said(&a),
        [
            pair("Is A reachable?", Some("A is not.")),
            pair("Why not?", None)
        ]
    );
    assert_eq!(said(&b), [pair("Is B reachable?", Some("B is."))]);
    assert_eq!(a["place"]["row"]["key"], keys[0].as_str());
    assert_eq!(a["place"]["earlier"], Value::Null);

    // The list: newest first, with how many questions.
    let list = rig.list().await;
    let lines = list["chats"].as_array().expect("lines");
    let of = |l: &Value| (l["row"]["path"].clone(), l["questions"].clone());
    assert_eq!(
        lines.iter().map(of).collect::<Vec<_>>(),
        [(json!("src/a.rs"), json!(2)), (json!("src/b.rs"), json!(1))]
    );
}

#[tokio::test]
async fn the_conversations_are_there_after_a_restart_and_a_question_can_be_asked_again() {
    let mut rig = rig();
    let keys = rig.inspect(2, &[A, B]);
    let first = rig.ask(&keys[0], &Value::Null, "Is A reachable?").await;
    rig.answer(&first, "A is not.").await;
    let lost = rig.ask(&keys[0], &first["chat"], "Why not?").await;

    rig.state = AppState::from_data_dir(rig.dir.path());
    let back = rig.open(&keys[0]).await;
    let whole = [
        pair("Is A reachable?", Some("A is not.")),
        pair("Why not?", None),
    ];
    assert_eq!(said(&back), whole);

    let again = json!({ "chat": first["chat"], "again": lost["exchange"], "key": keys[0],
        "question": "Why not?" });
    let again = rig.ok("POST", "/chats/ask", again).await;
    assert_ne!(again["exchange"], lost["exchange"]);
    assert_eq!(
        said(&rig.open(&keys[0]).await),
        whole,
        "asked once, not twice"
    );
    // The answer to the first try comes after all: that question is not there any more.
    let (status, _) = rig.answer(&lost, "Too late.").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    rig.answer(&again, "Nothing calls it.").await;
    let whole = [
        pair("Is A reachable?", Some("A is not.")),
        pair("Why not?", Some("Nothing calls it.")),
    ];
    assert_eq!(said(&rig.open(&keys[0]).await), whole);
}

#[tokio::test]
async fn a_write_that_fails_is_said_and_leaves_what_was_there() {
    let rig = rig();
    let keys = rig.inspect(2, &[A]);
    let asked = rig.ask(&keys[0], &Value::Null, "Is A reachable?").await;
    // A folder stands where the file is written first, so the write cannot happen.
    std::fs::create_dir(rig.file().with_extension("json.tmp")).expect("in the way");

    let (status, body) = rig.answer(&asked, "A is not.").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let message = body["message"].as_str().expect("words");
    assert!(
        message.starts_with("The conversation could not be saved"),
        "{message}"
    );
    let ask = json!({ "key": keys[0], "question": "Another?" });
    let (status, _) = rig.call("POST", "/chats/ask", ask).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    // Memory and disk agree.
    let whole = [pair("Is A reachable?", None)];
    assert_eq!(said(&rig.open(&keys[0]).await), whole);
}

#[tokio::test]
async fn a_damaged_file_is_put_aside_and_said_and_an_unreadable_one_is_never_replaced() {
    let mut rig = rig();
    let keys = rig.inspect(2, &[A]);
    let first = rig.ask(&keys[0], &Value::Null, "Is A reachable?").await;
    std::fs::write(rig.file(), "{ not json").expect("damaged");
    rig.state = AppState::from_data_dir(rig.dir.path());
    let list = rig.list().await;
    assert_eq!(list, json!({ "chats": [], "set_aside": true }));
    let aside = rig.file().with_extension("json.corrupt");
    assert_eq!(std::fs::read(&aside).expect("kept"), b"{ not json");

    // Ids start where no answer that was on its way to the damaged file can find one.
    let fresh = rig.ask(&keys[0], &Value::Null, "Is A reachable?").await;
    assert_ne!(fresh["chat"], first["chat"]);
    assert_eq!(rig.answer(&first, "Late.").await.0, StatusCode::NOT_FOUND);
    // It is still said after a restart, and the next damaged file does not take its place.
    rig.state = AppState::from_data_dir(rig.dir.path());
    assert_eq!(rig.list().await["set_aside"], true);
    std::fs::write(rig.file(), "{ damaged again").expect("damaged");
    rig.state = AppState::from_data_dir(rig.dir.path());
    assert_eq!(rig.list().await["set_aside"], true);
    let second = rig.file().with_extension("json.corrupt-2");
    assert_eq!(std::fs::read(&aside).expect("kept"), b"{ not json");
    assert_eq!(std::fs::read(&second).expect("kept"), b"{ damaged again");
    std::fs::remove_file(aside).expect("removed");
    std::fs::remove_file(second).expect("removed");
    assert_eq!(rig.list().await["set_aside"], false);

    std::fs::create_dir(rig.file()).expect("nothing to read");
    rig.state = AppState::from_data_dir(rig.dir.path());
    let (status, body) = rig.call("GET", "/chats", Value::Null).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    let ask = json!({ "key": keys[0], "question": "Is A reachable?" });
    let (status, _) = rig.call("POST", "/chats/ask", ask).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn after_another_inspection_a_conversation_stays_with_its_finding() {
    let rig = rig();
    let old = rig.inspect(2, &[A, B]);
    let on_a = rig.ask(&old[0], &Value::Null, "Is A reachable?").await;
    let on_b = rig.ask(&old[1], &Value::Null, "Is B reachable?").await;
    rig.answer(&on_b, "B is.").await;

    // A is gone and B's code was edited, so B has another key.
    let new = rig.inspect(9, &[B_EDITED]);
    assert_ne!(new[0], old[1]);
    let b = rig.open(&new[0]).await;
    assert_eq!(said(&b), [pair("Is B reachable?", Some("B is."))]);
    assert_eq!(b["place"]["row"]["line"], 41, "the finding as it is now");
    assert_eq!(b["place"]["earlier"], "2026-11-02T10:00:00Z");

    // The next question is about the finding as it is now.
    let asked = rig.ask(&old[1], &on_b["chat"], "And now?").await;
    assert_eq!(asked["row"]["key"], new[0].as_str());
    assert_eq!(asked["inspection"], b["place"]["inspection"]);
    let b = rig.open(&new[0]).await;
    assert_eq!(b["chat"]["row"]["key"], new[0].as_str());
    let exchanges = b["chat"]["exchanges"].as_array().expect("two");
    let held: Vec<bool> = exchanges
        .iter()
        .map(|e| e["inspection"] == b["place"]["inspection"])
        .collect();
    assert_eq!(held, [false, true]);

    // A can still be read from the list, and takes no further question.
    let list = rig.list().await;
    let a = &list["chats"][1];
    assert_eq!(
        (&a["id"], &a["place"]["row"]),
        (&on_a["chat"], &Value::Null)
    );
    let chat = on_a["chat"].as_str().expect("an id");
    let open = format!("/chats/open?chat={chat}");
    let read = rig.ok("GET", &open, Value::Null).await;
    assert_eq!(said(&read), [pair("Is A reachable?", None)]);
    let ask = json!({ "chat": chat, "key": old[0], "question": "And now?" });
    let (status, body) = rig.call("POST", "/chats/ask", ask).await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::CONFLICT, &json!("no_such_row"))
    );
}

/// The key counts equal lines of a file from the top, so it can mean another one of them once one
/// went or came. The conversation is still shown there, with the line it was asked about.
#[tokio::test]
async fn a_row_with_equal_lines_that_moved_says_which_line_was_asked_about() {
    const TEN: Row = ("SEC-1", "src/a.rs", 10, "query(input);");
    const FIFTY: Row = ("SEC-1", "src/a.rs", 50, "query(input);");
    let rig = rig();
    let place = |opened: &Value| {
        let place = &opened["place"];
        (
            place["row"]["line"].clone(),
            place["other_place_than"].clone(),
        )
    };
    rig.inspect(2, &[TEN, FIFTY]);
    let keys = |rig: &Rig| -> Vec<String> {
        let latest = rig.state.inspections.latest(&rig.pid).expect("recorded");
        let mut rows = latest.report.findings;
        rows.sort_by_key(|f| f.line);
        rows.into_iter().map(|f| f.site_key).collect()
    };
    let two = keys(&rig);
    let on_ten = rig
        .ask(&two[0], &Value::Null, "Is the one in 10 reachable?")
        .await;
    let on_fifty = rig.ask(&two[1], &Value::Null, "Is the one in 50?").await;
    assert_eq!(place(&rig.open(&two[0]).await), (json!(10), Value::Null));

    // Line 10 is fixed and there is a new one in line 70: as many as before.
    let moved = |(rule, path, line, code): Row<'static>, by: usize| (rule, path, line + by, code);
    rig.inspect(3, &[FIFTY, moved(TEN, 60)]);
    let same = keys(&rig);
    assert_eq!(same, two);
    let opened = rig.open(&same[0]).await;
    assert_eq!(opened["chat"]["id"], on_ten["chat"]);
    assert_eq!(place(&opened), (json!(50), json!(10)));
    assert_eq!(place(&rig.open(&same[1]).await), (json!(70), json!(50)));

    // The first one is fixed. What is in line 40 now was in line 50.
    rig.inspect(4, &[("SEC-1", "src/a.rs", 40, "query(input);")]);
    let one = keys(&rig);
    let opened = rig.open(&one[0]).await;
    assert_eq!(opened["chat"]["id"], on_ten["chat"]);
    assert_eq!(place(&opened), (json!(40), json!(10)));

    // A third one stands above both.
    let new = ("SEC-1", "src/a.rs", 5, "query(input);");
    rig.inspect(5, &[new, moved(TEN, 5), moved(FIFTY, 5)]);
    let three = keys(&rig);
    let opened = rig.open(&three[1]).await;
    assert_eq!(opened["chat"]["id"], on_fifty["chat"]);
    assert_eq!(place(&opened), (json!(15), json!(50)));

    // Asked again, the conversation is about the row it stands at.
    let asked = rig.ask(&three[1], &on_fifty["chat"], "And this one?").await;
    assert_eq!(asked["line_before"], 50);
    let now = rig.open(&three[1]).await;
    assert_eq!(place(&now), (json!(15), Value::Null));
    // What the first question was about is still said, also after this one is asked again.
    let lines = |opened: &Value| {
        let exchanges = opened["chat"]["exchanges"].as_array().expect("a chat");
        let lines = exchanges.iter().map(|e| e["line_before"].clone());
        lines.collect::<Vec<_>>()
    };
    assert_eq!(lines(&now), [Value::Null, json!(50)]);
    let again = json!({ "chat": on_fifty["chat"], "again": asked["exchange"], "key": three[1],
        "question": "And this one?" });
    rig.ok("POST", "/chats/ask", again).await;
    let now = rig.open(&three[1]).await;
    assert_eq!(lines(&now), [Value::Null, json!(50)]);
}

/// The row moves with every inspection, and the question between has no answer. Asked again, it
/// leaves its place: the first one is still about line 50, also when another one was asked since.
#[tokio::test]
async fn a_failed_question_asked_again_leaves_the_first_ones_line() {
    for one_between in [false, true] {
        let rig = rig();
        let at = |day: u32, by: usize| {
            let row = |line| ("SEC-1", "src/a.rs", line, "query(input);");
            rig.inspect(day, &[row(10 + by), row(50 + by)]);
            let latest = rig.state.inspections.latest(&rig.pid).expect("recorded");
            let mut rows = latest.report.findings;
            rows.sort_by_key(|f| f.line);
            rows.remove(1).site_key
        };
        let key = at(2, 0);
        let first = rig.ask(&key, &Value::Null, "Is it reachable?").await;
        rig.answer(&first, "It is.").await;
        let key = at(3, 10);
        let failed = rig.ask(&key, &first["chat"], "And now?").await;
        assert_eq!(failed["line_before"], 50);
        let key = at(4, 20);
        if one_between {
            let more = rig.ask(&key, &first["chat"], "Who calls it?").await;
            assert_eq!(more["line_before"], 60);
        }
        let again = json!({ "chat": first["chat"], "again": failed["exchange"], "key": key,
            "question": "And now?" });
        rig.ok("POST", "/chats/ask", again).await;
        let now = rig.open(&key).await;
        let exchanges = now["chat"]["exchanges"].as_array().expect("a chat");
        assert_eq!(exchanges[1]["line_before"], 50, "{exchanges:?}");
    }
}

#[tokio::test]
async fn a_row_started_afresh_opens_its_newest_conversation_and_one_can_be_deleted() {
    let rig = rig();
    let keys = rig.inspect(2, &[A]);
    let first = rig.ask(&keys[0], &Value::Null, "Is A reachable?").await;
    let second = rig
        .ask(&keys[0], &Value::Null, "Once more from the start?")
        .await;
    assert_eq!(rig.open(&keys[0]).await["chat"]["id"], second["chat"]);

    let gone = format!("/chats/{}/delete", second["chat"].as_str().expect("an id"));
    rig.ok("POST", &gone, Value::Null).await;
    assert_eq!(rig.open(&keys[0]).await["chat"]["id"], first["chat"]);
    // Its answer was on the way: it lands nowhere, also not on the conversation started next.
    let third = rig.ask(&keys[0], &Value::Null, "A third?").await;
    assert_ne!(third["chat"], second["chat"], "an id is never used twice");
    assert_eq!(rig.answer(&second, "Late.").await.0, StatusCode::NOT_FOUND);
    assert_eq!(said(&rig.open(&keys[0]).await), [pair("A third?", None)]);
}

/// Known secrets are not written, and nothing but the project's own file has the words: no log in
/// the data folder and no backup of the project's settings. (The client package, with its CSV
/// files, is read whole in `version_one_path_tests`.)
#[tokio::test]
async fn only_the_projects_own_file_has_the_words_and_no_known_secret() {
    let rig = rig();
    let keys = rig.inspect(2, &[A]);
    let secret = planted(SecretShape::SupabaseSecretKey).value;
    let question = format!("{SAID} is {secret} live?");
    let asked = rig.ask(&keys[0], &Value::Null, &question).await;
    rig.answer(&asked, &format!("{SAID}: yes, {secret} is."))
        .await;

    assert_eq!(holding(rig.dir.path(), SAID), [rig.file()]);
    assert!(holding(rig.dir.path(), &secret).is_empty());
    for uri in ["/export", "/reviewed-report", "/decisions"] {
        let request = Request::builder()
            .uri(format!("/api/projects/{}{uri}", rig.pid))
            .body(Body::empty())
            .expect("a request");
        let answer = router(rig.state.clone()).oneshot(request).await;
        let answer = answer.expect("an answer");
        assert_eq!(answer.status(), StatusCode::OK, "{uri}");
        let bytes = answer.into_body().collect().await.expect("a body");
        let text = String::from_utf8_lossy(&bytes.to_bytes()).into_owned();
        assert!(!text.contains(SAID), "{uri} has it: {text}");
    }
}

#[tokio::test]
async fn a_project_being_deleted_takes_no_late_answer() {
    let rig = rig();
    let keys = rig.inspect(2, &[A]);
    let asked = rig.ask(&keys[0], &Value::Null, "Is A reachable?").await;
    let _closed = rig.state.row_chats.close(&rig.pid);
    std::fs::remove_file(rig.file()).expect("the deletion removes it");
    let (status, body) = rig.answer(&asked, "A is not.").await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::CONFLICT, &json!("being_deleted"))
    );
    assert!(!rig.file().exists(), "the answer brought the file back");
}

/// The list below an answer is kept without the code the look-ups brought back and without a
/// known secret, and an answer saved before there was a list still reads.
#[tokio::test]
async fn the_list_below_an_answer_is_kept_without_the_code_and_without_a_known_secret() {
    let rig = rig();
    let keys = rig.inspect(2, &[A]);
    let secret = planted(SecretShape::SupabaseSecretKey).value;
    let asked = rig.ask(&keys[0], &Value::Null, "Who calls it?").await;
    rig.answer(&asked, "Nothing does.").await;
    let kept = rig.open(&keys[0]).await;
    let answer = &kept["chat"]["exchanges"][0]["answer"];
    assert!(answer.get("looked_at").is_none(), "{answer}");

    let place = json!({ "path": format!("src/{secret}.rs"), "from": 4, "to": 4 });
    let looked_at = json!({
        "commit": "abc",
        "look_ups": [[{
            "look_up": { "kind": "find", "name": secret },
            "places": [place],
            "text": "CODE-OF-THE-FILE",
        }, true]],
        "named": [{ "place": place, "shown": true }],
        "cost_micros": 31200,
    });
    let chat = asked["chat"].as_str().expect("a chat");
    let body = json!({
        "exchange": asked["exchange"],
        "answer": { "text": "One place.", "looked_at": looked_at },
    });
    rig.ok("POST", &format!("/chats/{chat}/answer"), body).await;

    assert!(holding(rig.dir.path(), &secret).is_empty());
    assert!(holding(rig.dir.path(), "CODE-OF-THE-FILE").is_empty());
    let kept = rig.open(&keys[0]).await;
    let at = &kept["chat"]["exchanges"][0]["answer"]["looked_at"];
    assert_eq!(
        (&at["commit"], &at["cost_micros"]),
        (&json!("abc"), &json!(31200))
    );
    assert_eq!(at["look_ups"][0][0]["places"][0]["from"], 4);
    assert_eq!(at["named"][0]["shown"], true);
}

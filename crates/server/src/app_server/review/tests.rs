use camerata_api_types::app_server::What;
use serde_json::{json, Value};

use super::test_support::*;
use super::*;
use crate::ai_audit::agent_finder::{
    AgentStop, PieceAgent, PieceLimits, ScriptStep, ScriptedAgent, ToolEvent,
};
use sheet::SHEET_PATH;

/// What `steps` settle, and what the reviewer would be asked again for.
async fn look(case: &Case, steps: Vec<ScriptStep>) -> (Vec<Ended>, SecondLook, Vec<String>) {
    look_with(case, steps, |_| {}).await
}

async fn look_with(
    case: &Case,
    steps: Vec<ScriptStep>,
    change: impl Fn(&mut ToolEvent),
) -> (Vec<Ended>, SecondLook, Vec<String>) {
    let sheet = case.sheet();
    let room = case.room(&sheet);
    let limits = PieceLimits::for_piece(5, 1.0);
    let mut run = ScriptedAgent::new(steps)
        .run(&room, "", &limits)
        .await
        .unwrap();
    assert_eq!(run.stop, AgentStop::Finished);
    run.trace.iter_mut().for_each(change);
    let runs = [run];
    let asked = lacking(&sheet, &case.lists(), &room, &runs);
    let mut second = SecondLook::default();
    let ended = settle(
        &sheet,
        &case.lists(),
        &case.first,
        &room,
        &runs,
        &mut second,
    );
    let order: Vec<usize> = ended.iter().map(|(at, _)| *at).collect();
    assert_eq!(order, (0..ended.len()).collect::<Vec<_>>());
    (ended.into_iter().map(|(_, e)| e).collect(), second, asked)
}

fn open(ended: &Ended) -> &str {
    match ended {
        Ended::Open(why) => why,
        other => panic!("it is settled: {other:?}"),
    }
}

#[tokio::test]
async fn a_reviewer_that_reads_the_same_confirms_each_difference() {
    let case = Case::new("", |_, _| {});
    let kinds: Vec<What> = case.first.differences.iter().map(|d| d.what).collect();
    let all = [
        What::MissingAddress,
        What::WrongMethod,
        What::NotSent,
        What::NotGiven,
    ];
    assert_eq!(kinds, all);
    let (ended, second, asked) = look(&case, careful(&right_answers())).await;
    assert_eq!(asked, Vec::<String>::new());
    let severities: Vec<&str> = ended
        .iter()
        .zip(&case.first.differences)
        .map(|(e, d)| match e {
            Ended::Confirmed(one) => {
                assert_eq!(&one.difference, d);
                one.severity.as_str()
            }
            other => panic!("{other:?}"),
        })
        .collect();
    // Which server the setting names was worked out from the other calls.
    assert!(case.first.differences[0].worked_out_from.is_some());
    assert_eq!(severities, ["medium", "medium", "medium", "low"]);
    assert_eq!(second.corrected, []);
}

#[test]
fn the_questions_show_the_code_and_not_what_the_lists_say() {
    let text = Case::new("", |_, _| {}).sheet().text;
    assert!(text.contains("    4  export const remind = (id) => http.post("));
    assert!(text.contains("    5    const { total, customer } = req.body;"));
    for told in ["due_date`", "customer`", "missing", "PATCH"] {
        assert!(!text.contains(told), "{told} is told: {text}");
    }
}

#[tokio::test]
async fn an_answer_without_the_code_at_both_places_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let blind = vec![
        ScriptStep::Grep("remind".to_string()),
        write(&right_answers()),
    ];
    let (ended, _, asked) = look(&case, blind).await;
    assert_eq!(asked.len(), 4);
    assert!(
        asked[0].contains("open 2-web/src/api.ts at line 4"),
        "{asked:?}"
    );
    for one in &ended {
        assert!(open(one).contains("did not read the code at both places"));
    }
    // Only the app's side.
    let half = vec![read("2-web/src/api.ts"), write(&right_answers())];
    let (_, _, asked) = look(&case, half).await;
    assert!(asked[1].contains("open 1-api/server.js"), "{asked:?}");
    // The files themselves are as good as the sheet.
    let mut whole = careful(&right_answers());
    whole[0] = read("2-web/src/api.ts");
    whole.insert(1, read("./1-api/server.js"));
    let (_, _, asked) = look(&case, whole).await;
    assert_eq!(asked, Vec::<String>::new());
}

#[tokio::test]
async fn a_missing_address_needs_a_search_of_the_whole_server() {
    let case = Case::new("", |_, _| {});
    let without = vec![read(SHEET_PATH), write(&right_answers())];
    let (ended, _, asked) = look(&case, without).await;
    assert_eq!(asked.len(), 1, "only the missing address needs one");
    assert!(
        asked[0].contains("search all files under 1-api/"),
        "{asked:?}"
    );
    assert!(asked[0].contains("`remind`"));
    assert!(open(&ended[0]).contains("did not search the server's code"));
    assert!(matches!(ended[1], Ended::Confirmed(_)));

    let limited = |to: &'static str| {
        move |event: &mut ToolEvent| {
            if let ToolEvent::Grep { within, .. } = event {
                *within = Some(to.to_string());
            }
        }
    };
    for (to, enough) in [
        ("1-api/**", true),
        ("1-api/**/*.js", true),
        ("**/*.js", true),
        ("2-web/**", false),
        ("**/*.md", false),
        ("(a limit that is not known)", false),
    ] {
        let (ended, _, _) = look_with(&case, careful(&right_answers()), limited(to)).await;
        assert_eq!(matches!(ended[0], Ended::Confirmed(_)), enough, "{to}");
    }
    let mut other_word = careful(&right_answers());
    other_word[1] = ScriptStep::Grep("invoices".to_string());
    let (ended, _, _) = look(&case, other_word).await;
    assert!(open(&ended[0]).contains("did not search"));
}

#[tokio::test]
async fn an_answer_that_does_not_say_what_was_read_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[0]["server"] = Value::Null;
    answers[1]["why"] = json!(" ");
    answers[2]["call"].as_object_mut().unwrap().remove("sends");
    answers[3]["server"]["path"] = json!("server.js");
    let (ended, _, asked) = look(&case, careful(&answers)).await;
    assert_eq!(asked.len(), 4, "{asked:?}");
    assert!(asked[2].contains("`sends` of the call"));
    assert!(ended.iter().all(|e| matches!(e, Ended::Open(_))));
    let (ended, _, asked) = look(&case, careful(&answers[..1])).await;
    assert!(asked[3].contains("it has no answer"), "{asked:?}");
    assert!(open(&ended[3]).contains("no answer that can be used"));
}

#[tokio::test]
async fn a_wrong_list_is_corrected_and_counted_and_makes_no_problem() {
    // The agent of the server forgot a name the server gives, and the app reads that one.
    let case = Case::new("", |web, api| {
        web[1]["reads"] = names(&["id"]);
        api[1]["gives"] = names(&["due_date"]);
    });
    let mut answers = right_answers();
    answers[3]["call"]["reads"] = names(&["id"]);
    answers[3]["answer"] = json!("agree");
    let (ended, second, _) = look(&case, careful(&answers)).await;
    assert_eq!(ended[3], Ended::Agrees("the code shows it".to_string()));
    assert_eq!(second.corrected.len(), 1);
    let wrong = &second.corrected[0];
    assert_eq!((wrong.repo.as_str(), wrong.kind.as_str()), (API, "route"));
    assert_eq!(
        (wrong.place.line, &wrong.keys[..]),
        (2, &["gives".to_string()][..])
    );

    // It reads that both agree and says that they differ.
    answers[3]["answer"] = json!("differ");
    let (ended, _, _) = look(&case, careful(&answers)).await;
    assert_eq!(open(&ended[3]), reasons::CONTRADICTS_ITSELF);
}

#[tokio::test]
async fn an_address_the_list_does_not_hold_is_no_missing_address() {
    let case = Case::new("app.post('/invoices/:id/remind', remind);\n", |_, _| {});
    let mut answers = right_answers();
    answers[0]["answer"] = json!("agree");
    answers[0]["server"] = json!({
        "path": "1-api/server.js", "line": 9, "method": "POST", "address": "/invoices/{}/remind",
    });
    let steps = |answers: &[Value]| {
        let mut steps = careful(answers);
        steps.insert(0, read("1-api/server.js"));
        steps
    };
    let (ended, second, _) = look(&case, steps(&answers)).await;
    assert!(matches!(ended[0], Ended::Agrees(_)), "{:?}", ended[0]);
    assert_eq!(second.corrected.len(), 1);
    assert_eq!(second.corrected[0].keys, Vec::<String>::new());

    // An address nobody can find on the line it names does not count.
    answers[0]["server"]["line"] = json!(1);
    let (ended, _, _) = look(&case, steps(&answers)).await;
    assert!(
        open(&ended[0]).contains("the lines it read do not show"),
        "{:?}",
        ended[0]
    );
}

#[tokio::test]
async fn a_reviewer_that_leaves_the_end_of_the_calls_address_out_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[0]["answer"] = json!("agree");
    answers[0]["call"] = json!({ "method": "POST", "address": "/invoices" });
    answers[0]["server"] = answers[2]["server"].clone();
    let (ended, _, _) = look(&case, careful(&answers)).await;
    assert_eq!(open(&ended[0]), reasons::OTHER_ADDRESS);
}

/// The first question with `call` and `server` as the reviewer read them, and its `answer`.
fn first_with(call: Value, server: Option<Value>, answer: &str) -> Vec<Value> {
    let mut answers = right_answers();
    answers[0]["call"] = call;
    if let Some(server) = server {
        answers[0]["server"] = server;
    }
    answers[0]["answer"] = json!(answer);
    answers
}

#[tokio::test]
async fn a_call_to_somebody_elses_server_is_no_problem() {
    // A payment service with addresses like the ones of the app's own server.
    let case = Case::new("", |web, _| {
        for call in web {
            call["base"] = json!({ "host": "https://api.payments.example.com" });
        }
    });
    let sheet = case.sheet();
    assert!(sheet.text.contains(
        "The call goes to https://api.payments.example.com. Is that the server in 1-api/ at all"
    ));
    let answers = |host: Option<&str>| {
        let mut answers = right_answers();
        for answer in &mut answers {
            if let Some(host) = host {
                answer["call"]["host"] = json!(host);
            }
        }
        answers
    };
    let (ended, _, asked) = look(&case, careful(&answers(Some("another")))).await;
    assert_eq!(asked, Vec::<String>::new());
    assert!(ended.iter().all(|e| open(e) == reasons::ANOTHER_HOST));
    let (ended, _, _) = look(&case, careful(&answers(Some("cannot_tell")))).await;
    assert!(ended.iter().all(|e| open(e) == reasons::HOST_NOT_CLEAR));
    // Without a word on the host it is asked again and settles nothing.
    let (ended, _, asked) = look(&case, careful(&answers(None))).await;
    assert_eq!(asked.len(), 4);
    assert!(ended.iter().all(|e| open(e) == reasons::HOST_NOT_CLEAR));
    let (ended, _, _) = look(&case, careful(&answers(Some("this_server")))).await;
    assert!(ended.iter().all(|e| matches!(e, Ended::Confirmed(_))));
}

#[tokio::test]
async fn an_address_made_up_from_two_files_is_no_problem() {
    // The list says `/invoices/{}/customers`. The line sends to an address with another end, and
    // the word stands in another file.
    let case = Case::new("", |web, _| {
        web[2]["address"] = json!("/invoices/{}/customers");
    });
    assert_eq!(case.first.differences[0].address, "/invoices/{}/customers");
    let hidden = json!({ "not_shown": "the last part comes from the caller" });
    for (address, answer) in [
        (hidden.clone(), "cannot_tell"),
        (hidden, "differ"),
        (json!("/invoices/{}/{}"), "differ"),
        (json!("/invoices/{}/{}"), "agree"),
    ] {
        let call = json!({ "method": "POST", "address": address });
        let answers = first_with(call, None, answer);
        let mut steps = careful(&answers);
        steps.insert(1, ScriptStep::Grep("customers".to_string()));
        let (ended, _, _) = look(&case, steps).await;
        assert!(matches!(ended[0], Ended::Open(_)), "{:?}", ended[0]);
    }
}

#[tokio::test]
async fn a_router_under_a_wrong_prefix_is_no_problem() {
    // The router stands under `/invoices`, and the list says `/customers`.
    let extra = "app.use('/invoices', reminders);\napp.use('/customers', limit);\n";
    let router = "router.post('/:id/remind', remind);\n";
    let case = Case::with_file(extra, ("reminders.js", router), |_, api| {
        api.push(json!({
            "kind": "route", "method": "POST", "address": "/:id/remind", "on": "router",
            "path": "reminders.js", "line": 1, "end_line": 1,
            "needs": names(&[]), "gives": names(&[]),
        }));
        api.push(json!({
            "kind": "mount", "address": "/customers", "file": "reminders.js", "on": "server",
            "path": "server.js", "line": 9, "end_line": 10,
        }));
    });
    assert_eq!(case.first.differences[0].what, What::MissingAddress);
    let server = json!({
        "path": "1-api/reminders.js", "line": 1, "method": "POST",
        "address": "/invoices/{}/remind",
    });
    let call = json!({ "method": "POST", "address": "/invoices/{}/remind" });
    for answer in ["agree", "differ"] {
        let answers = first_with(call.clone(), Some(server.clone()), answer);
        let mut steps = careful(&answers);
        steps.insert(0, read("1-api/reminders.js"));
        let (ended, _, _) = look(&case, steps).await;
        assert!(!matches!(ended[0], Ended::Confirmed(_)), "{:?}", ended[0]);
    }
}

#[tokio::test]
async fn an_address_behind_a_gateway_that_is_not_inspected_is_no_problem() {
    let case = Case::new("", |_, _| {});
    let mut answers = first_with(
        json!({ "method": "POST", "address": "/invoices/{}/remind" }),
        None,
        "cannot_tell",
    );
    answers[0]["why"] = json!("a gateway sends some addresses to a server that is not here");
    let (ended, _, asked) = look(&case, careful(&answers)).await;
    assert_eq!(asked, Vec::<String>::new());
    assert!(open(&ended[0]).contains("a gateway sends some addresses"));
}

#[tokio::test]
async fn agreeing_without_reading_anything_else_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    for answer in &mut answers {
        answer["answer"] = json!("agree");
    }
    let (ended, _, _) = look(&case, careful(&answers)).await;
    for one in &ended {
        assert_eq!(open(one), reasons::CONTRADICTS_ITSELF);
    }
}

#[tokio::test]
async fn a_name_the_reviewer_makes_up_settles_nothing() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[3]["answer"] = json!("agree");
    answers[3]["server"]["gives"] = names(&["id", "due_on"]);
    let (ended, _, _) = look(&case, careful(&answers)).await;
    assert!(open(&ended[3]).contains("does not show"), "{:?}", ended[3]);
}

#[tokio::test]
async fn a_reviewer_that_cannot_tell_is_not_asked_again() {
    let case = Case::new("", |_, _| {});
    let mut answers = right_answers();
    answers[1]["answer"] = json!("cannot_tell");
    answers[1]["why"] = json!("a gateway stands in between");
    let (ended, _, asked) = look(&case, careful(&answers)).await;
    assert_eq!(asked, Vec::<String>::new());
    assert!(open(&ended[1]).ends_with("a gateway stands in between"));
    // What it writes may quote the code, so a secret in it is not repeated.
    let secret = format!("sk_live_{}", "a1B2c3D4".repeat(4));
    answers[1]["why"] = json!(format!("the key\n{secret} goes to a gateway"));
    let (ended, _, _) = look(&case, careful(&answers)).await;
    let why = open(&ended[1]);
    assert!(!why.contains(&secret), "{why}");
    assert!(
        why.contains("the key ") && why.ends_with("goes to a gateway"),
        "{why}"
    );
}

#[tokio::test]
async fn nothing_is_lost_when_the_answers_are_put_into_the_comparison() {
    let case = Case::new("", |_, _| {});
    let first = &case.first;
    assert_eq!(
        (first.calls, first.compared, first.fields_compared),
        (7, 7, 5)
    );
    let mut answers = right_answers();
    answers[0]["answer"] = json!("cannot_tell");
    answers[3]["answer"] = json!("cannot_tell");
    let (ended, second, _) = look(&case, careful(&answers)).await;
    let mut done = first.clone();
    let confirmed = apply(&mut done, ended, second);
    let at: Vec<usize> = confirmed.iter().map(|(at, _)| *at).collect();
    assert_eq!(at, [1, 2]);
    assert_eq!(done.differences.len(), 2);
    assert_eq!((done.compared, done.not_compared.len()), (6, 1));
    assert_eq!(
        done.calls,
        done.compared + done.outside + done.not_compared.len()
    );
    assert_eq!(
        (done.fields_compared, done.fields_not_compared.len()),
        (4, 1)
    );
    let look = done.second_look.unwrap();
    assert_eq!((look.asked, look.agree.len(), look.left_open), (4, 0, 2));
}

// ── Names that differ only in their spelling ───────────────────────────────────────────────

/// An app and a server whose names for one address differ only in their spelling.
struct Spelled {
    /// Beside `src/orders.ts`, which calls `/orders/{}` in line 2.
    web: Vec<(&'static str, String)>,
    api: Vec<(&'static str, String)>,
    reads: &'static str,
    /// The lines of the address in the first file of `api`, and what it sends.
    lines: (usize, usize),
    gives: &'static str,
}

const PLAIN_HTTP: &str = "import axios from 'axios';
export const http = axios.create({ baseURL: process.env.API_URL });
";

/// An Express server that sends `dueDate` to an app that reads `due_date`.
fn in_javascript() -> Spelled {
    let route = "app.get('/orders/:id', (req, res) => {
  res.json({ id: 1, dueDate: 2 });
});
";
    Spelled {
        web: vec![("src/http.ts", PLAIN_HTTP.to_string())],
        api: vec![("orders.js", route.to_string())],
        reads: "due_date",
        lines: (1, 3),
        gives: "dueDate",
    }
}

/// A FastAPI server that sends `due_date` to an app that reads `dueDate`.
fn in_python() -> Spelled {
    let route = "class Order(BaseModel):
    id: int
    due_date: str

@app.get('/orders/{id}', response_model=Order)
def order(id: int):
    return load(id)
";
    Spelled {
        web: vec![("src/http.ts", PLAIN_HTTP.to_string())],
        api: vec![("orders.py", route.to_string())],
        reads: "dueDate",
        lines: (5, 7),
        gives: "due_date",
    }
}

impl Spelled {
    fn case(&self) -> Case {
        fn plain<'a>(files: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
            files.iter().map(|(p, t)| (*p, t.as_str())).collect()
        }
        let mut code = code("");
        let page = format!(
            "import {{ http }} from './http';
export const order = (id) => http.get(`/orders/${{id}}`).then((o) => [o.id, o.{}]);
",
            self.reads
        );
        more_files(&mut code, &[("src/orders.ts", &page)], &[]);
        more_files(&mut code, &plain(&self.web), &plain(&self.api));
        Case::of(code, |web, api| {
            let mut call = web[1].clone();
            call["address"] = json!("/orders/{}");
            call["path"] = json!("src/orders.ts");
            call["line"] = json!(2);
            call["end_line"] = json!(2);
            call["reads"] = names(&["id", self.reads]);
            web.push(call);
            let mut route = api[1].clone();
            route["address"] = json!("/orders/{}");
            route["path"] = json!(self.api[0].0);
            route["line"] = json!(self.lines.0);
            route["end_line"] = json!(self.lines.1);
            route["gives"] = names(&["id", self.gives]);
            api.push(route);
        })
    }

    /// Its answer, with what it says about the spelling.
    fn answers(&self, answer: &str, spelling: Value) -> Vec<Value> {
        let mut answers = right_answers();
        let mut one = answers[3].clone();
        one["n"] = json!(5);
        one["answer"] = json!(answer);
        one["severity"] = json!("high");
        one["call"]["address"] = json!("/orders/{}");
        one["call"]["reads"] = names(&["id", self.reads]);
        one["server"]["path"] = json!(format!("1-api/{}", self.api[0].0));
        one["server"]["line"] = json!(self.lines.0);
        one["server"]["end_line"] = json!(self.lines.1);
        one["server"]["address"] = json!("/orders/{}");
        one["server"]["gives"] = names(&["id", self.gives]);
        if !spelling.is_null() {
            one["spelling"] = spelling;
        }
        answers.push(one);
        answers
    }

    /// Where the names go out and come in, as a reviewer that finds no conversion names them.
    fn stays(&self) -> Value {
        json!({
            "stays": true,
            "app": { "path": "2-web/src/http.ts", "line": 2 },
            "server": { "path": format!("1-api/{}", self.api[0].0), "line": 2 },
        })
    }

    /// How the reviewer's answer ends when it also reads `files`, and what it is asked again.
    async fn ends(&self, answers: &[Value], files: &[&str]) -> (Ended, Vec<String>) {
        let case = self.case();
        let difference = &case.first.differences[4];
        assert_eq!(difference.names, [self.reads]);
        let mut steps = careful(answers);
        for file in files {
            steps.insert(1, read(file));
        }
        let (mut ended, _, asked) = look(&case, steps).await;
        (ended.remove(4), asked)
    }
}

#[tokio::test]
async fn names_that_differ_only_in_spelling_are_no_problem_without_a_place_that_rules_it_out() {
    for side in [in_javascript(), in_python()] {
        let text = side.case().sheet().text;
        let question = text.split("## Question 5").nth(1).unwrap();
        for word in ["spelling", side.reads, side.gives, "`spelling`"] {
            assert!(question.contains(word), "{word}: {question}");
        }
        let server = format!("1-api/{}", side.api[0].0);
        let both = ["2-web/src/http.ts", server.as_str()];
        // It names no place, one that does not exist, a blank line, or one it did not read.
        let mut nowhere = side.stays();
        nowhere["app"]["path"] = json!("2-web/src/nowhere.ts");
        let mut beyond = side.stays();
        beyond["server"]["line"] = json!(99);
        let mut one_side = side.stays();
        one_side.as_object_mut().unwrap().remove("app");
        let mut swapped = side.stays();
        swapped["app"] = swapped["server"].clone();
        for (spelling, files) in [
            (Value::Null, &both[..]),
            (nowhere, &both[..]),
            (beyond, &both[..]),
            (one_side, &both[..]),
            (swapped, &both[..]),
            (side.stays(), &both[1..]),
        ] {
            let answers = side.answers("differ", spelling.clone());
            let (ended, asked) = side.ends(&answers, files).await;
            assert!(
                open(&ended).contains("spell"),
                "{spelling}: {}",
                open(&ended)
            );
            assert!(
                asked.iter().any(|a| a.starts_with("Question 5:")),
                "{spelling}: {asked:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_place_that_may_change_the_spelling_has_to_be_read_first() {
    let interceptor = "import axios from 'axios';
export const http = axios.create({ baseURL: process.env.API_URL });
http.interceptors.response.use((r) => ({ ...r, data: snakecaseKeys(r.data) }));
";
    let mut in_app = in_javascript();
    in_app.web = vec![("src/http.ts", PLAIN_HTTP.to_string())];
    in_app.web.push(("src/setup.ts", interceptor.to_string()));
    let mut in_settings = in_javascript();
    in_settings.api.push((
        "config/app.yml",
        "json:\n  property_naming: SNAKE_CASE\n".to_string(),
    ));
    let mut in_pydantic = in_python();
    in_pydantic.api.push((
        "base.py",
        "class Base(BaseModel):\n    model_config = ConfigDict(alias_generator=to_camel)\n"
            .to_string(),
    ));
    for (side, place, line) in [
        (in_app, "2-web/src/setup.ts", 3),
        (in_settings, "1-api/config/app.yml", 2),
        (in_pydantic, "1-api/base.py", 2),
    ] {
        let server = format!("1-api/{}", side.api[0].0);
        let files = ["2-web/src/http.ts", server.as_str()];
        let answers = side.answers("differ", side.stays());
        let (ended, asked) = side.ends(&answers, &files).await;
        assert!(open(&ended).contains("spell"), "{}", open(&ended));
        let wanted = format!("{place} at line {line}");
        assert!(asked.iter().any(|a| a.contains(&wanted)), "{asked:?}");
        // It reads it and finds that the names are changed: no problem, whatever it answers.
        for answer in ["agree", "differ", "cannot_tell"] {
            let mut spelling = side.stays();
            spelling["stays"] = json!(false);
            let answers = side.answers(answer, spelling);
            let all = [files[0], files[1], place];
            let (ended, _) = side.ends(&answers, &all).await;
            assert!(matches!(ended, Ended::Open(_)), "{answer}: {ended:?}");
        }
    }
}

#[tokio::test]
async fn a_real_spelling_mistake_is_a_problem_when_the_reviewer_shows_that_nothing_converts() {
    for side in [in_javascript(), in_python()] {
        let server = format!("1-api/{}", side.api[0].0);
        let files = ["2-web/src/http.ts", server.as_str()];
        let answers = side.answers("differ", side.stays());
        let (ended, asked) = side.ends(&answers, &files).await;
        assert_eq!(asked, Vec::<String>::new());
        let Ended::Confirmed(one) = ended else {
            panic!("{ended:?}");
        };
        assert_eq!(one.difference.names, [side.reads]);
        assert_eq!(one.severity, "medium", "the answer says high");
    }
}

#[tokio::test]
async fn a_converter_that_no_name_gives_away_has_to_be_read_first() {
    let http = "import axios from 'axios';
export const http = axios.create({ transformers: [] });
import { shape } from './shape';
export const load = (url) => http.get(url).then((r) => shape(r.data));
";
    for shape in [
        "const f = (k) => k.replace(/[A-Z]/g, (c) => '_' + c.toLowerCase());\n",
        "const f = (o) => Object.fromEntries(pairs(o));\n",
    ] {
        let mut side = in_javascript();
        side.web = vec![
            ("src/http.ts", http.to_string()),
            ("src/shape.ts", shape.to_string()),
        ];
        let answers = side.answers("differ", side.stays());
        let files = ["2-web/src/http.ts", "1-api/orders.js"];
        let (ended, asked) = side.ends(&answers, &files).await;
        assert!(open(&ended).contains("spell"), "{shape}: {}", open(&ended));
        let wanted = "2-web/src/shape.ts at line 1";
        assert!(asked.iter().any(|a| a.contains(wanted)), "{asked:?}");
    }
}

#[tokio::test]
async fn the_place_in_the_app_has_to_be_on_the_way_of_the_call() {
    let side = in_javascript();
    let mut first_line = side.stays();
    first_line["app"] = json!({ "path": "2-web/src/orders.ts", "line": 1 });
    let mut elsewhere = side.stays();
    elsewhere["app"] = json!({ "path": "2-web/src/view.ts", "line": 1 });
    let mut the_call = side.stays();
    the_call["app"] = json!({ "path": "2-web/src/orders.ts", "line": 2 });
    let files = [
        "2-web/src/orders.ts",
        "2-web/src/view.ts",
        "1-api/orders.js",
    ];
    for (spelling, is_right) in [(first_line, false), (elsewhere, false), (the_call, true)] {
        let answers = side.answers("differ", spelling.clone());
        let (ended, _) = side.ends(&answers, &files).await;
        assert_eq!(
            matches!(ended, Ended::Confirmed(_)),
            is_right,
            "{spelling}: {ended:?}"
        );
    }
}

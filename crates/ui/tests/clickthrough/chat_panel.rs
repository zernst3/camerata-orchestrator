//! #1558, clicked through on the whole app (#757): the chat assistant panel.
//!
//! 1. "What this assistant can see" with its see-more list is bounded inside the panel at every
//!    window size: the list scrolls in place, the see-less control and the input stay on screen,
//!    and the control collapses the list again.
//! 2. A new chat's model picker shows the router, and the requests the server receives for a
//!    question name the router's model first and then the answering model the app falls back to,
//!    never the registry's first (and priciest) model. An explicit pick still wins.
//!
//! 3. Two questions asked about one row: both requests of the second start with the text the first
//!    ones had, byte for byte, and neither answer carries the router's directory.
//!
//! 4. A look-up in the inspected code is listed below the answer and its place opens in the viewer.
//!
//! In 1 and 2 the chat backend is set to the API with no key saved, so the server refuses every chat call
//! before any model is reached: the requests are read off the proxy's log, and no model is called. In 3 the server gives a recorded reply.

use serde_json::{json, Value};

use super::review_queue_parity::{pick_order, wait_flat};
use super::support::{get_json, js_str, post_json, Seed, Stack};

const TOGGLE: &str = "[data-test='chat-context-toggle']";
const INPUT: &str = "[data-test='chat-input']";
const SEND: &str = "[data-test='chat-send']";
const PICKER: &str = ".chat-model";
const FABLE: &str = "claude-fable-5-2";

/// Whether the element is wholly inside the window and inside the chat panel.
fn on_screen(stack: &Stack, selector: &str) -> bool {
    stack.js_bool(&format!(
        "(() => {{ const e = document.querySelector({sel}); const p = document.querySelector('.chat-panel'); \
         if (!e || !p) return false; const r = e.getBoundingClientRect(); const q = p.getBoundingClientRect(); \
         return r.width > 0 && r.height > 0 && r.top >= 0 && r.left >= 0 \
           && r.bottom <= window.innerHeight && r.right <= window.innerWidth \
           && r.top >= q.top - 1 && r.bottom <= q.bottom + 1; }})()",
        sel = js_str(selector)
    ))
}

fn open_panel(stack: &Stack) {
    stack.click(".chat-fab", "");
    stack.wait_for(
        "the chat panel to draw",
        "!!document.querySelector('.chat-panel .chat-model')",
    );
}

#[test]
fn the_context_list_stays_inside_the_panel_with_its_control_and_the_input_on_screen() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &super::full_app::INSPECTION);
    for (width, height) in [(1000, 700), (1440, 1000), (1000, 520)] {
        stack.set_window(width, height);
        open_panel(&stack);
        stack.wait_for(
            "the see-more control",
            &format!("!!document.querySelector({})", js_str(TOGGLE)),
        );
        stack.click(TOGGLE, "see more");
        stack.wait_text(TOGGLE, "see less");
        let window = format!("{width}x{height}");
        assert!(
            on_screen(&stack, TOGGLE),
            "{window}: the see-less control is not on screen"
        );
        assert!(
            on_screen(&stack, INPUT),
            "{window}: the chat input is not on screen"
        );
        assert!(
            on_screen(&stack, SEND),
            "{window}: the Send button is not on screen"
        );
        assert!(
            on_screen(&stack, ".chat-context"),
            "{window}: the context box leaves the panel"
        );
        // Typing still reaches the input while the list is open.
        stack.type_into(INPUT, "", "hello");
        stack.wait_reads(
            &format!("{window}: the input to take the text"),
            &format!("document.querySelector({}).value", js_str(INPUT)),
            "hello",
        );
        // The control collapses the list.
        stack.click(TOGGLE, "see less");
        stack.wait_text(TOGGLE, "see more");
        assert!(
            on_screen(&stack, INPUT),
            "{window}: the input is off screen once collapsed"
        );
        // Close the panel for the next size.
        stack.click(".chat-fab", "");
        stack.wait_for(
            "the chat panel to close",
            "!document.querySelector('.chat-panel')",
        );
    }
    stack.assert_no_model_calls();
}

/// The chat requests since `mark`, as JSON bodies, oldest first. One that cannot be read fails the
/// test here: left out, it would look like a call that was never made.
fn chat_bodies(stack: &Stack, mark: usize) -> Vec<Value> {
    stack
        .requests_since(mark)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/chat")
        .map(|r| {
            serde_json::from_str(&r.body).unwrap_or_else(|e| {
                let end: String = r.body.chars().rev().take(80).collect();
                let end: String = end.chars().rev().collect();
                panic!("a logged chat request is not whole ({e}); it ends with {end:?}")
            })
        })
        .collect()
}

fn ask(stack: &Stack, question: &str) {
    stack.type_into(INPUT, "", question);
    stack.click(SEND, "Send");
}

fn choose(stack: &Stack, id: &str) {
    stack.js(&format!(
        "(() => {{ const s = document.querySelector({}); s.value = {}; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); }})()",
        js_str(PICKER),
        js_str(id)
    ));
}

fn saved_chat_model(stack: &Stack) -> Value {
    get_json(&format!("{}/api/settings", stack.server))["chat_model"].clone()
}

#[test]
fn a_new_chat_uses_the_router_unless_a_model_is_picked() {
    let stack = Stack::open_app(Seed::Base);
    // The API with no key: every chat call is refused by the server before a model is reached.
    let (status, _) = post_json(
        &format!("{}/api/settings/chat-backend", stack.server),
        &json!({ "backend": "api" }),
    );
    assert_eq!(status, 200);
    open_panel(&stack);
    stack.wait_for(
        "the registry's models in the picker",
        &format!(
            "!!document.querySelector({})",
            js_str(&format!("{PICKER} option[value='{FABLE}']"))
        ),
    );
    stack.wait_reads(
        "a new chat to start on the router",
        &format!("document.querySelector({}).value", js_str(PICKER)),
        "router",
    );
    assert!(
        stack
            .text(&format!("{PICKER} option[value='router']"))
            .contains("Router"),
        "the router is named in the picker"
    );
    assert!(saved_chat_model(&stack).is_null());

    // A question: the router's call, then the answer on the app's fallback model.
    let mark = stack.mark();
    ask(&stack, "How do I add a rule?");
    stack.wait_for(
        "the answer to land",
        "document.querySelectorAll('.chat-turn.ai').length >= 1",
    );
    let bodies = chat_bodies(&stack, mark);
    assert!(
        bodies.len() >= 2,
        "expected the router call and the answer call: {bodies:?}"
    );
    assert_eq!(
        bodies[0]["model"], "claude-haiku-5-5",
        "the router model is asked first"
    );
    assert!(
        bodies[0]["system"]
            .as_str()
            .unwrap_or("")
            .contains("route questions"),
        "the first call is the router's"
    );
    assert_eq!(
        bodies[1]["model"], "claude-sonnet-5-5",
        "with the router naming no model the answer is on the app's default, not the first listed"
    );
    assert!(
        bodies.iter().all(|b| b["model"] != FABLE),
        "no call may name the first-listed model: {bodies:?}"
    );

    // An explicit pick still wins, and is remembered.
    choose(&stack, FABLE);
    let start = std::time::Instant::now();
    while saved_chat_model(&stack) != FABLE {
        assert!(start.elapsed().as_secs() < 30, "the pick was not saved");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let mark = stack.mark();
    ask(&stack, "And another question?");
    stack.wait_for(
        "the second answer",
        "document.querySelectorAll('.chat-turn.ai').length >= 2",
    );
    let bodies = chat_bodies(&stack, mark);
    assert!(
        bodies.iter().any(|b| b["model"] == FABLE),
        "the picked model answers: {bodies:?}"
    );

    // Back to the router: the saved pick is cleared.
    choose(&stack, "router");
    let start = std::time::Instant::now();
    while !saved_chat_model(&stack).is_null() {
        assert!(
            start.elapsed().as_secs() < 30,
            "the router choice did not clear the pick"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// The parts of an answer's request: the text every question starts with, and the text a further
/// question about the same row starts with.
fn starts(context: &Value) -> (&str, &str) {
    let system = context["system"].as_str().expect("a context");
    let end = |name: &str| {
        let n = context["ends"][name].as_u64().expect("where a part ends");
        usize::try_from(n).expect("an offset")
    };
    (&system[..end("stable")], &system[..end("shared")])
}

#[test]
fn a_second_question_about_a_row_starts_with_the_text_of_the_first() {
    let stack = super::one_table::open();
    stack.app_server().reply_to(
        "/api/chat",
        &json!({ "text": "It is held for a person.", "backend": "api" }),
    );
    super::one_table::reach(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    let mark = stack.mark();
    stack.click(".btn-ask", "Ask");
    stack.wait_for(
        "the chat to open on the row",
        &format!("!!document.querySelector({})", js_str(INPUT)),
    );
    for (n, question) in ["Is this a false alarm?", "Where do I change the severity?"]
        .into_iter()
        .enumerate()
    {
        ask(&stack, question);
        stack.wait_for(
            "the answer to land",
            &format!(
                "document.querySelectorAll('.chat-turn.ai').length >= {}",
                n + 1
            ),
        );
        // The router, the answer and the turn's summary.
        let start = std::time::Instant::now();
        while chat_bodies(&stack, mark).len() < 3 * (n + 1) {
            assert!(start.elapsed().as_secs() < 30, "a call was not made");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    let bodies = chat_bodies(&stack, mark);
    assert_eq!(bodies.len(), 6, "{bodies:?}");
    let (router, answer) = (&bodies[0], &bodies[1]);
    let (router_again, answer_again) = (&bodies[3], &bodies[4]);
    assert_eq!(router["system"], router_again["system"]);
    assert_ne!(router["prompt"], router_again["prompt"]);

    let (stable, row) = starts(answer);
    assert_eq!(stable, starts(answer_again).0);
    assert!(row.contains("=== finding:focused"), "the row is in it");
    // The second question offers the server the first one's text, with what it needs besides.
    assert_eq!(starts(&answer_again["continued"]).1, row);
    let directory = router["system"].as_str().expect("the directory");
    let entries = |text: &str| text.lines().filter(|l| l.starts_with("- ")).count();
    assert!(
        entries(stable) * 3 < entries(directory),
        "the answer gets names, not the directory: {} of {}",
        entries(stable),
        entries(directory)
    );
    assert_eq!(bodies[2]["once"], true, "the summary is not kept");
}

/// The reply asks for a piece of the row's own file and names two places. The app reads the piece
/// from the seed's real clone, lists it, links the place that was sent, marks the other and opens
/// the file at a press.
#[test]
fn a_look_up_is_listed_below_the_answer_and_its_place_opens_in_the_viewer() {
    const LOOKED_AT: &str = "[data-test='chat-looked-at']";
    const PLACE: &str = "[data-test='chat-looked-at-place']";
    let stack = super::one_table::open();
    super::one_table::reach(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    let mark = stack.mark();
    stack.click(".btn-ask", "Ask");
    stack.wait_for(
        "the chat to open on the row",
        &format!("!!document.querySelector({})", js_str(INPUT)),
    );
    let start = std::time::Instant::now();
    let read = loop {
        let asked = stack
            .requests_since(mark)
            .into_iter()
            .find(|r| r.path().ends_with("/chat/finding"));
        if let Some(r) = asked {
            break r;
        }
        assert!(start.elapsed().as_secs() < 30, "the row was not read");
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let project = read
        .path()
        .split('/')
        .nth(3)
        .unwrap_or_default()
        .to_string();
    // The look-up asks the rule for client material: this project may use the subscription.
    for (what, body) in [
        ("client-engagement", json!({ "client_engagement": false })),
        ("backend", json!({ "backend": "cli" })),
    ] {
        let url = format!("{}/api/projects/{project}/{what}", stack.server);
        assert_eq!(post_json(&url, &body).0, 200, "{what}");
    }
    let code = get_json(&format!("{}{}", stack.server, read.target))["code"].clone();
    let path = code["shown"]["path"]
        .as_str()
        .expect("the row's file")
        .to_string();
    let answer = format!(
        "[[open: {path} 1-3]]\nIt is read at {path}:2 and in src/nowhere.rs:7. \
         See [this](https://example.com/x)."
    );
    stack.app_server().reply_to(
        "/api/chat",
        &json!({ "text": answer, "backend": "cli", "cost_usd": 0.02 }),
    );
    let asked = stack.mark();
    ask(&stack, "Where is this read?");
    stack.wait_for(
        "what was looked at",
        &format!("!!document.querySelector({})", js_str(LOOKED_AT)),
    );
    let list = stack.text(LOOKED_AT);
    assert!(list.contains(&format!("Open {path}, lines 1 to")), "{list}");
    assert!(
        list.contains("src/nowhere.rs:7: not among the places it was shown"),
        "{list}"
    );
    assert!(list.contains("This question cost $0."), "{list}");
    let said = stack.text(".chat-ai-md");
    assert!(!said.contains("[[") && said.contains("https://example.com/x"));
    assert!(!stack.js_bool("!!document.querySelector('.chat-ai-md a')"));
    // Nothing the model says writes: the only requests are the chat's own.
    let wrote: Vec<String> = stack
        .requests_since(asked)
        .into_iter()
        .filter(|r| r.method != "GET" && !r.path().contains("/chat"))
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(wrote, Vec::<String>::new());

    stack.click(PLACE, "");
    stack.wait_for("the code viewer", "!!document.querySelector('.cv-panel')");
    assert!(stack.text(".cv-panel").contains(&path));
    stack.assert_no_model_calls();
}

/// Press the Ask button marked `mark` and wait for its row's conversation.
fn ask_on_row(stack: &Stack, mark: &str) {
    stack.click(&format!("[data-test={}]", js_str(mark)), "");
    stack.wait_for(
        "the row's conversation to be read",
        "T.count('[data-test=\"chat-show-row\"]') === 1",
    );
}

/// Ask in the open conversation and wait for `answers` answers and for the last to be kept.
fn ask_and_wait(stack: &Stack, question: &str, answer: &str) {
    stack
        .app_server()
        .reply_to("/api/chat", &json!({ "text": answer, "backend": "api" }));
    let mark = stack.mark();
    ask(stack, question);
    stack.wait_text(".chat-turn.ai", answer);
    // The question, its answer, and the answer again with its summary.
    let start = std::time::Instant::now();
    let kept = || {
        let sent = stack.requests_since(mark).into_iter();
        let kept = sent.filter(|r| r.method == "POST" && r.path().contains("/chats/"));
        kept.count()
    };
    while kept() < 3 {
        assert!(start.elapsed().as_secs() < 30, "the answer was not kept");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn log(stack: &Stack) -> String {
    stack.text(".chat-log")
}

/// Each row keeps its own conversation: ask on one row and on another, go back to the first and
/// find its messages, close the app, open it and find them again. Going back asks no model.
#[test]
fn each_row_keeps_its_own_conversation_also_after_a_restart() {
    const ONE: (&str, &str) = ("Is the first one real?", "ANSWER-ABOUT-ROW-ONE");
    const TWO: (&str, &str) = ("And who calls this?", "ANSWER-ABOUT-ROW-TWO");
    let mut stack = super::one_table::open();
    super::one_table::reach(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    let marks = stack.js_string("T.all('.btn-ask').map((b) => b.dataset.test).join(' ')");
    let marks: Vec<&str> = marks.split(' ').collect();
    let (one, two) = (marks[0], marks[1]);
    assert_eq!(stack.js("T.count('.btn-ask-held')"), 0);

    ask_on_row(&stack, one);
    ask_and_wait(&stack, ONE.0, ONE.1);
    ask_on_row(&stack, two);
    assert!(!log(&stack).contains(ONE.0), "{}", log(&stack));
    ask_and_wait(&stack, TWO.0, TWO.1);
    stack.wait_for("both rows to say so", "T.count('.btn-ask-held') === 2");

    let only_the_first = |stack: &Stack| {
        let log = log(stack);
        assert!(log.contains(ONE.0) && log.contains(ONE.1), "{log}");
        assert!(!log.contains(TWO.0) && !log.contains(TWO.1), "{log}");
    };
    let mark = stack.mark();
    ask_on_row(&stack, one);
    only_the_first(&stack);
    assert!(chat_bodies(&stack, mark).is_empty(), "going back is free");

    stack.quit_and_reopen_app();
    super::one_table::reach(&stack);
    pick_order(&stack, "flat");
    wait_flat(&stack);
    stack.wait_for("the rows to say so", "T.count('.btn-ask-held') === 2");
    let title = stack.js_string(&format!(
        "document.querySelector('[data-test={}]').title",
        js_str(one)
    ));
    assert!(title.contains("1 question, today at"), "{title}");
    let mark = stack.mark();
    ask_on_row(&stack, one);
    only_the_first(&stack);

    // The list goes to the other one and to its row in the table.
    stack.click("[data-test='chat-talks']", "Conversations about rows (2)");
    stack.wait_for("the list to open", "T.count('.chat-talk') === 3");
    let first_line = stack.js_string("T.all('.chat-talk')[1].innerText");
    assert!(first_line.contains("1 question, today at"), "{first_line}");
    let newest = stack.js_string("T.all('.chat-talk')[1].dataset.test");
    stack.click(&format!("[data-test={}]", js_str(&newest)), "");
    stack.wait_text(".chat-log", TWO.1);
    assert!(!log(&stack).contains(ONE.0));
    stack.wait_for(
        "the table to stand on the second row",
        &format!(
            "(() => {{ const b = document.querySelector('[data-test={}]'); \
             if (!b) return false; const r = b.getBoundingClientRect(); \
             return r.top >= 0 && r.bottom <= innerHeight; }})()",
            js_str(two)
        ),
    );
    assert!(chat_bodies(&stack, mark).is_empty(), "nothing was asked");
    stack.assert_no_model_calls();
}

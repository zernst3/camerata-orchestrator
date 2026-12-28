//! Text from outside, read on a real screen: the description of a unit of work and the context a
//! person adds to it, a reply in the chat, the docs and the mockup a model wrote. HTML in Markdown
//! shows as text, a link opens only as a web page and an image is a link to it. The clean twin,
//! ordinary Markdown, still renders, its link opens and a saved text is still there after the page
//! is loaded again. A mockup shows as the page it is and runs nothing.
//!
//! No model is called: the chat and the mockup get a recorded reply (`AppServer::reply_to`).

use std::io::Write;
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

use serde_json::json;

use super::full_app::{DESIGN_CANVAS, DOCS, GOVERNED_DEVELOPMENT, INSPECTION};
use super::support::{get_json, Seed, SeededProject, Stack};

const DESCRIPTION: &str = "Totals round the wrong way.\n\n\
     <img src=\"nowhere.png\" onerror=\"window.planted = true\">\n\n\
     [run me](javascript:window.planted=true)\n\n\
     ![a chart](https://example.com/chart.png)";

/// The rendered texts of the unit on screen.
const BODY: &str = ".wi-detail-body";

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project with one native unit of work whose description holds HTML.
    pub const UnitWithHtmlInItsText: Seed = Seed::variant("base").then(a_unit_with_html);
}

fn a_unit_with_html(project: &SeededProject) {
    let unit = project.post(
        "/api/uow/native",
        &json!({ "title": "Acme checkout fix", "description": DESCRIPTION }),
    );
    assert!(unit["uow_id"].is_string(), "{unit}");
}

fn open_the_unit(stack: &Stack) {
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&GOVERNED_DEVELOPMENT);
    stack.click(".govdev-uow-cardmain", "");
    stack.wait_text(BODY, "Totals round the wrong way.");
}

/// How many elements `selector` finds inside the rendered texts `within`.
fn built_in(stack: &Stack, within: &str, selector: &str) -> String {
    stack.js_string(&format!(
        "String(document.querySelectorAll('{within} {selector}').length)"
    ))
}

/// [`built_in`] the texts of the unit.
fn built(stack: &Stack, selector: &str) -> String {
    built_in(stack, BODY, selector)
}

/// A web page on this machine: its address, and the first line of the request that opens it.
fn a_page() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the page binds");
    let address = format!(
        "http://{}/guide",
        listener.local_addr().expect("an address")
    );
    let (opened, seen) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut head = [0u8; 2048];
            let n = crate::app_server::read_some(&mut stream, &mut head);
            let text = String::from_utf8_lossy(&head[..n]).into_owned();
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 14\r\n\
                  Connection: close\r\n\r\n<p>a guide</p>\n",
            );
            let first = text.lines().next().unwrap_or_default().to_string();
            // Chrome opens spare connections and asks for an icon: neither is the page.
            if first.contains("/guide") && opened.send(first).is_err() {
                return;
            }
        }
    });
    (address, seen)
}

#[test]
fn html_in_a_description_shows_as_text_and_ordinary_markdown_still_renders() {
    let stack = Stack::open_app(Seed::UnitWithHtmlInItsText);
    open_the_unit(&stack);

    // The planted case: the tag is on screen as text and nothing was built from it.
    stack.wait_text(BODY, "<img src=\"nowhere.png\"");
    stack.wait_text(BODY, "run me");
    assert_eq!(built(&stack, "img"), "0", "an image element was built");
    assert_eq!(built(&stack, "[onerror]"), "0");
    assert_eq!(built(&stack, "a[href^=\"javascript\"]"), "0");
    assert_eq!(
        built(&stack, "a[href=\"https://example.com/chart.png\"]"),
        "1",
        "an image is a link to it"
    );
    assert!(!stack.js_bool("window.planted === true"), "the text ran");

    // The clean twin, typed as a person does.
    let (guide, opened) = a_page();
    stack.click(".btn-secondary", "Add context");
    stack.type_into(
        "textarea.clarify-q",
        "",
        &format!("Read **this** first: [the guide]({guide})"),
    );
    let before_save = stack.mark();
    stack.click(".btn-run", "Save context");
    stack.wait_text(&format!("{BODY} strong"), "this");
    let link = format!("a[href=\"{guide}\"]");
    assert_eq!(built(&stack, &link), "1", "an ordinary link is a link");

    // It was saved, and reads the same after the page is loaded again.
    stack.settle(before_save, &["/intake/context"]);
    stack.reload();
    open_the_unit(&stack);
    stack.wait_text(&format!("{BODY} strong"), "this");
    assert_eq!(built(&stack, &link), "1");
    assert_eq!(built(&stack, "img"), "0");
    assert!(!stack.js_bool("window.planted === true"), "the text ran");
    stack.assert_no_model_calls();

    // It opens. Last, because the browser leaves the app for it (the app window hands it to the
    // system's browser).
    assert!(opened.try_recv().is_err(), "the page opened before a click");
    // [`Stack::click`] checks its target after the press, and this press leaves the page.
    let at = stack.js_string(&format!(
        "(() => {{ const a = document.querySelector('{BODY} {link}'); \
          a.scrollIntoView({{ block: 'center' }}); const r = a.getBoundingClientRect(); \
          const [x, y] = [r.x + r.width / 2, r.y + r.height / 2]; \
          return document.elementFromPoint(x, y) === a ? x + ' ' + y : 'covered'; }})()"
    ));
    let (x, y) = at.split_once(' ').expect("the link is on top");
    stack.press_at(x.parse().expect("a number"), y.parse().expect("a number"));
    let request = opened
        .recv_timeout(Duration::from_secs(30))
        .expect("a click on the link opens the page");
    assert!(request.starts_with("GET /guide "), "{request}");
}

/// The rendered replies of the chat.
const REPLY: &str = ".chat-ai-md";

#[test]
fn a_chat_reply_shows_html_as_text_and_its_markdown_renders() {
    let stack = Stack::open_app(Seed::Inspect);
    let reply = |text: &str| {
        let body = json!({ "text": text, "model": "recorded", "backend": "api" });
        stack.app_server().reply_to("/api/chat", &body);
    };
    stack.open_project("Acme Portal", &INSPECTION);
    stack.click(".chat-fab", "");

    // The planted case, sent with the button.
    reply(DESCRIPTION);
    stack.type_into(".chat-input", "", "What does the ticket say?");
    stack.click(".chat-send", "Send");
    stack.wait_text(REPLY, "<img src=\"nowhere.png\"");
    stack.wait_text(REPLY, "run me");
    for nothing in ["img", "[onerror]", "a[href^=\"javascript\"]"] {
        assert_eq!(built_in(&stack, REPLY, nothing), "0", "{nothing} was built");
    }
    assert_eq!(
        built_in(&stack, REPLY, "a[href=\"https://example.com/chart.png\"]"),
        "1",
        "an image is a link to it"
    );
    assert!(!stack.js_bool("window.planted === true"), "the text ran");

    // The clean twin, sent with the keyboard.
    reply("Read **this** first: [the guide](https://example.com/guide)");
    stack.type_into(".chat-input", "", "And the guide?");
    stack.key("Enter");
    stack.wait_text(&format!("{REPLY} strong"), "this");
    assert_eq!(
        built_in(&stack, REPLY, "a[href=\"https://example.com/guide\"]"),
        "1"
    );
    // The chat reads the providers' model lists when it opens (refused here). No question was sent
    // to one, and the meter counts no call.
    let (asked, _) = stack.app_server().provider_connections();
    assert!(asked.iter().all(|r| r.contains(" GET ")), "{asked:?}");
    let usage = get_json(&format!("{}/api/usage", stack.server));
    assert_eq!(usage["calls"], json!(0), "{usage}");
}

#[test]
fn the_docs_show_their_text_and_load_nothing() {
    const DOC: &str = ".docs-body";
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&DOCS);
    for tab in ["Technical", "User Guide"] {
        stack.click(".docs-view .chat-mode-btn", tab);
        stack.wait_text(".docs-view .chat-mode-btn.active", tab);
        stack.wait_for(
            "the document's headings and paragraphs",
            &format!("document.querySelectorAll('{DOC} h2, {DOC} p').length > 20"),
        );
        assert_eq!(built_in(&stack, DOC, "img"), "0", "{tab}");
        // Every link that is left opens as a web page, a mail or a place on the page.
        let others = stack.js_string(&format!(
            "[...document.querySelectorAll('{DOC} a')].map(a => a.getAttribute('href'))\
             .filter(h => !/^(https?:|mailto:|#)/i.test(h)).join(' ')"
        ));
        assert_eq!(others, "", "{tab}");
    }
}

#[test]
fn a_mockup_shows_as_a_page_and_runs_nothing() {
    const FRAME: &str = "iframe.mockup-iframe";
    let stack = Stack::open_app(Seed::Inspect);
    let html = "<h1>Checkout</h1><img src=\"nowhere.png\" onerror=\"top.planted = true\">\
                <script>top.planted = true</script>";
    stack
        .app_server()
        .reply_to("/mockup", &json!({ "html": html, "uow": {} }));
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&DESIGN_CANVAS);
    stack.type_into(".design-new-root .design-input", "", "Epic");
    stack.click(".btn-run", "New design");
    stack.click(".mockup-toggle", "Mockup window");
    stack.type_into(".mockup-left textarea", "", "A checkout screen");
    stack.click(".mockup-actions .btn-run", "Generate");
    stack.wait_for(
        "the preview with the page in it",
        &format!("(document.querySelector('{FRAME}')?.srcdoc || '').includes('Checkout')"),
    );

    // The same page in a frame with no limits does run: the check below can fail.
    stack.js(&format!(
        "(() => {{ const f = document.createElement('iframe'); f.id = 'free'; \
          f.srcdoc = document.querySelector('{FRAME}').srcdoc; document.body.append(f); }})()"
    ));
    stack.wait_for("the frame with no limits", "window.planted === true");
    stack.js("(() => { document.querySelector('#free').remove(); window.planted = false; })()");

    // The app's own frame, drawn again from the start, runs nothing and is not the app's page.
    stack.click(".mockup-actions .btn-edit-sm", "Clear");
    stack.wait_text(".mockup-placeholder", "Preview will appear here");
    stack.click(".mockup-actions .btn-run", "Generate");
    stack.wait_for(
        "the preview again",
        &format!("(document.querySelector('{FRAME}')?.srcdoc || '').includes('Checkout')"),
    );
    std::thread::sleep(Duration::from_secs(1));
    assert!(!stack.js_bool("window.planted === true"), "the mockup ran");
    assert!(
        stack.js_bool(&format!(
            "document.querySelector('{FRAME}').contentDocument === null"
        )),
        "the frame is one of the app's own pages"
    );
    stack.assert_no_model_calls();
}

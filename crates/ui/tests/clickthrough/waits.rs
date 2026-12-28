//! The harness's own waits and its one Chrome (#1105, #775): a wait fails at its deadline with a
//! message that names what it waited for, a toast the page showed is still found after it left,
//! and two tests that share the run's Chrome share nothing else (each has a browser context of its
//! own). The pure waits need no browser; the rest open a stack.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::support::wait::{wait_on, TimedOut};
use crate::support::{keeping_this_chrome, shared_chrome, Seed, Stack};

/// The text a panic carried.
fn said(panic: Box<dyn std::any::Any + Send>) -> String {
    match panic.downcast::<String>() {
        Ok(text) => *text,
        Err(other) => other
            .downcast_ref::<&str>()
            .map(|t| (*t).to_string())
            .unwrap_or_default(),
    }
}

#[test]
fn a_wait_that_never_comes_true_fails_at_its_deadline_naming_what_it_waited_for() {
    let limit = Duration::from_millis(300);
    let start = Instant::now();
    let failed = wait_on("the saved toast", limit, Duration::from_millis(10), || {
        false
    })
    .expect_err("a condition that is never true must time out");
    let took = start.elapsed();
    assert_eq!(
        failed,
        TimedOut {
            what: "the saved toast".to_string(),
            limit
        }
    );
    assert_eq!(
        failed.to_string(),
        "timed out after 300ms waiting for the saved toast"
    );
    assert!(took >= limit, "gave up early, after {took:?}");
    assert!(took < limit * 10, "kept waiting, for {took:?}");
}

#[test]
fn a_wait_that_comes_true_returns_at_once_and_a_late_true_at_the_deadline_still_counts() {
    let mut looks = 0;
    let took = wait_on(
        "the third look",
        Duration::from_secs(30),
        Duration::from_millis(5),
        || {
            looks += 1;
            looks == 3
        },
    )
    .expect("the condition came true");
    assert_eq!(looks, 3);
    assert!(took < Duration::from_secs(5), "{took:?}");

    // A condition that turns true only when looked at after the deadline (a slow last poll).
    let begun = Instant::now();
    let limit = Duration::from_millis(100);
    let late = wait_on("a slow poll", limit, Duration::from_millis(10), || {
        begun.elapsed() >= limit
    });
    assert!(
        late.is_ok(),
        "the last look at the deadline was skipped: {late:?}"
    );
}

#[test]
fn a_page_wait_that_never_comes_true_panics_with_its_message_after_its_deadline() {
    let stack = Stack::open(Seed::Base);
    let limit = Duration::from_millis(1500);
    let start = Instant::now();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        stack.wait_for_within("the thing that never comes", "false", limit);
    }))
    .expect_err("the wait must fail");
    let took = start.elapsed();
    let text = said(panic);
    assert!(
        text.contains("timed out after 1.5s waiting for the thing that never comes (false)"),
        "{text}"
    );
    assert!(text.contains("The page said:"), "{text}");
    assert!(took >= limit, "gave up early, after {took:?}");
    assert!(took < Duration::from_secs(25), "kept waiting, for {took:?}");
    // The twin: a condition that is true is found at once, with no failure.
    stack.wait_for_within("the review shell", "T.count('.review-shell') === 1", limit);
}

/// A page that stops answering fails the test that asked it, and says what it was asked. The call
/// itself has no end: Chrome serves the whole run.
#[test]
fn a_question_the_page_never_answers_fails_in_place_of_waiting_for_ever() {
    let stack = Stack::open(Seed::Base);
    let never = "new Promise(() => {})";
    let panic = catch_unwind(AssertUnwindSafe(|| {
        stack.js_within(never, Duration::from_millis(1500));
    }))
    .expect_err("there is no answer");
    let text = said(panic);
    assert!(text.contains("the page never answered"), "{text}");
    assert!(text.contains("Chrome itself: Ok(())"), "{text}");
    assert!(text.contains(never), "{text}");
    stack.wait_for("the next answer", "T.count('.review-shell') === 1");
}

/// The app keeps an opened review at its table until the person does something. A press scrolls to
/// its target as a person does, so the page does not go back under it.
#[test]
fn a_press_scrolls_as_a_person_does_so_a_page_held_in_place_lets_go() {
    let stack = Stack::open(Seed::Base);
    stack.js(
        "(() => { const box = document.body.appendChild(document.createElement('div')); \
         box.style.cssText = 'position: fixed; inset: 0; overflow: auto; z-index: 99999; \
         background: white'; \
         box.innerHTML = '<div style=\"height: 3000px\"></div>\
         <button id=\"far-down\">Far down</button><div style=\"height: 3000px\"></div>'; \
         box.querySelector('#far-down').onclick = () => { window.farDown = true; }; \
         window.heldFor = 0; let on = true; \
         for (const act of ['wheel', 'pointerdown', 'keydown', 'touchstart']) \
           window.addEventListener(act, () => { on = false; }, { capture: true, once: true }); \
         const step = () => { if (!on) return; box.scrollTop = 0; window.heldFor += 1; \
           requestAnimationFrame(step); }; \
         requestAnimationFrame(step); return true; })()",
    );
    stack.wait_for("the page to be held", "window.heldFor > 3");
    stack.click("#far-down", "Far down");
    stack.wait_for("the press", "window.farDown === true");
}

#[test]
fn a_toast_the_page_showed_is_found_after_it_has_gone() {
    let stack = Stack::open(Seed::Base);
    // The app's own toast host shows one and takes it away, as a loaded machine's late look
    // would find it.
    stack.js(
        "(() => { const host = document.querySelector('.toast-host') || \
         document.body.appendChild(Object.assign(document.createElement('div'), \
         { className: 'toast-host' })); \
         const m = document.createElement('span'); m.className = 'toast-msg'; \
         m.textContent = 'Product export saved.'; host.appendChild(m); \
         setTimeout(() => m.remove(), 50); return true; })()",
    );
    stack.wait_for_within(
        "the toast to have left",
        "!T.has('.toast-host', 'Product export saved.')",
        Duration::from_secs(20),
    );
    stack.wait_toast("Product export saved.");
    assert_eq!(stack.toasts(), vec!["Product export saved.".to_string()]);
    // The screen no longer has it: a read of the toast from the screen now would find nothing.
    assert!(
        !stack.text(".toast-host").contains("Product export saved."),
        "the toast is still on screen"
    );
    // The twin: a toast the page never showed is not found, and the failure says so.
    let panic = catch_unwind(AssertUnwindSafe(|| {
        stack.wait_for_within(
            "a toast reading \"Never shown.\" to have been shown",
            "T.sawToast('Never shown.')",
            Duration::from_millis(800),
        );
    }))
    .expect_err("a toast never shown must not be found");
    assert!(said(panic).contains("Never shown."));
}

#[test]
fn a_quiet_stretch_is_counted_in_the_pages_frames() {
    let stack = Stack::open(Seed::Base);
    let before = stack.js("T.frames()").as_u64().expect("a frame count");
    stack.wait_frames(10);
    let after = stack.js("T.frames()").as_u64().expect("a frame count");
    assert!(after >= before + 10, "{before} then {after}");
}

/// A page on a fixed origin that has nothing on it, served for as long as the guard lives: the
/// same origin for both tests, so only a browser context keeps their storage apart.
struct BlankSite {
    url: String,
    stop: Arc<AtomicBool>,
    port: u16,
}

impl BlankSite {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                let mut request = [0u8; 2048];
                let _ = stream.read(&mut request);
                let body = "<!doctype html><title>blank</title>";
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            stop,
            port,
        }
    }
}

impl Drop for BlankSite {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn open_blank(stack: &Stack, site: &BlankSite) {
    stack
        .tab
        .navigate_to(&site.url)
        .expect("the blank page loads");
    stack
        .tab
        .wait_until_navigated()
        .expect("the blank page loaded");
}

#[test]
fn two_tests_in_one_chrome_cannot_see_each_others_storage() {
    // The two stacks below must be in the same Chrome: no test replaces it in between.
    let _same_chrome = keeping_this_chrome();
    let site = BlankSite::start();
    let (first_context, first_chrome);
    {
        let first = Stack::open(Seed::Base);
        open_blank(&first, &site);
        first.js("(() => { localStorage.setItem('left-behind', 'first'); \
             sessionStorage.setItem('left-behind', 'first'); \
             document.cookie = 'left-behind=first; path=/'; return true; })()");
        assert_eq!(
            first.js_string("localStorage.getItem('left-behind')"),
            "first"
        );
        assert!(first
            .js_string("document.cookie")
            .contains("left-behind=first"));
        first_context = first.browser_context().to_string();
        first_chrome = shared_chrome().pid();
    }
    // The first test is over: its context is gone from the run's Chrome.
    assert!(
        !shared_chrome().open_contexts().contains(&first_context),
        "the first test's browser context was not disposed of"
    );
    let second = Stack::open(Seed::Base);
    open_blank(&second, &site);
    // The same Chrome process and the same origin, and none of what the first test wrote.
    assert_eq!(
        shared_chrome().pid(),
        first_chrome,
        "one Chrome serves the run"
    );
    assert_ne!(second.browser_context(), first_context);
    assert_eq!(
        second.js_string("localStorage.getItem('left-behind') === null ? 'nothing' : 'seen'"),
        "nothing",
        "the second test saw the first test's local storage"
    );
    assert_eq!(
        second.js_string("sessionStorage.getItem('left-behind') === null ? 'nothing' : 'seen'"),
        "nothing",
        "the second test saw the first test's session storage"
    );
    assert_eq!(
        second.js_string("document.cookie"),
        "",
        "the second test saw the first test's cookie"
    );
}

/// `wait_reads` waits for a value the page draws late, and for an element that is not there yet;
/// when the value never comes it says what it last read.
#[test]
fn a_read_for_a_known_value_waits_for_it_and_says_what_it_last_read() {
    let stack = Stack::open(Seed::Base);
    let draw_late = "(() => { const at = T.frames() + 30; \
         (function draw() { if (T.frames() < at) return requestAnimationFrame(draw); \
           const e = document.createElement('i'); e.id = 't-late'; e.textContent = 'drawn'; \
           document.body.appendChild(e); })(); return !T.has('#t-late', ''); })()";
    let read = "document.querySelector('#t-late').textContent";
    // read at once: the script's own answer, before the element it draws later
    assert!(stack.js_bool(draw_late), "the element is not there at once");
    stack.wait_reads("the late element", read, "drawn");

    let panic = catch_unwind(AssertUnwindSafe(|| {
        stack.wait_reads_within(
            "the late element to change",
            read,
            "changed",
            Duration::from_millis(400),
        );
    }))
    .expect_err("it never reads changed");
    let text = said(panic);
    assert!(
        text.contains("the late element to change")
            && text.contains("it last read \"drawn\", not \"changed\""),
        "{text}"
    );
}

#[test]
fn a_page_in_the_shared_chrome_gets_the_viewport_every_page_had_before() {
    let stack = Stack::open(Seed::Base);
    assert_eq!(stack.js("window.innerWidth"), 1440);
    assert_eq!(stack.js("window.innerHeight"), 913);
}

#[test]
fn a_second_toast_with_the_same_words_is_a_second_toast() {
    let stack = Stack::open(Seed::Base);
    // The app's toast host shows the same words twice, one toast after the other.
    let show_one = "(() => { const host = document.querySelector('.toast-host') || \
         document.body.appendChild(Object.assign(document.createElement('div'), \
         { className: 'toast-host' })); \
         const m = document.createElement('span'); m.className = 'toast-msg'; \
         m.textContent = 'Saved.'; host.appendChild(m); \
         setTimeout(() => m.remove(), 50); return true; })()";
    stack.js(show_one);
    stack.wait_toast_count("Saved.", 1);
    stack.wait_for_within(
        "the first toast to have left",
        "!T.has('.toast-host', 'Saved.')",
        Duration::from_secs(20),
    );
    // Nothing has shown a second one yet: waiting for two must not pass on the first.
    let panic = catch_unwind(AssertUnwindSafe(|| {
        stack.wait_for_within(
            "2 toasts reading \"Saved.\" to have been shown",
            "T.toastCount('Saved.') >= 2",
            Duration::from_millis(800),
        );
    }))
    .expect_err("one toast is not two");
    assert!(said(panic).contains("2 toasts reading"));
    assert_eq!(stack.toasts(), vec!["Saved.".to_string()]);
    // The second one comes and the wait for two passes, the record holding both.
    stack.js(show_one);
    stack.wait_toast_count("Saved.", 2);
    assert_eq!(
        stack.toasts(),
        vec!["Saved.".to_string(), "Saved.".to_string()]
    );
}

#[test]
fn an_error_toast_is_recorded_apart_from_other_toasts() {
    let stack = Stack::open(Seed::Base);
    // The app's toast host shows an info toast and an error toast, then both leave.
    stack.js(
        "(() => { const host = document.querySelector('.toast-host') || \
         document.body.appendChild(Object.assign(document.createElement('div'), \
         { className: 'toast-host' })); \
         const info = document.createElement('div'); info.className = 'toast info'; \
         const infoMsg = document.createElement('span'); infoMsg.className = 'toast-msg'; \
         infoMsg.textContent = 'Client name saved.'; info.appendChild(infoMsg); host.appendChild(info); \
         const error = document.createElement('div'); error.className = 'toast error'; \
         const errorMsg = document.createElement('span'); errorMsg.className = 'toast-msg'; \
         errorMsg.textContent = 'The export was refused.'; error.appendChild(errorMsg); \
         host.appendChild(error); \
         setTimeout(() => { info.remove(); error.remove(); }, 50); return true; })()",
    );
    stack.wait_for_within(
        "both toasts to have left",
        "!T.has('.toast-host', 'The export was refused.') && \
         !T.has('.toast-host', 'Client name saved.')",
        Duration::from_secs(20),
    );
    assert_eq!(
        stack.error_toasts(),
        vec!["The export was refused.".to_string()],
        "only the error toast is recorded as an error"
    );
    assert_eq!(
        stack.toasts(),
        vec![
            "Client name saved.".to_string(),
            "The export was refused.".to_string()
        ],
        "the whole toast record still holds both"
    );
}

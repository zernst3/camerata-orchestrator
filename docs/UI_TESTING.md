# Testing the Dioxus UI (camerata-ui)

The UI is a Dioxus **desktop** crate (wry/WebKit, no wasm). Playwright against `dx serve` (web) is not
a fit, so the browser tier below drives the app's own liveview build instead. The tests, cheapest
first:

1. **Pure-logic unit tests**: the bulk of coverage. Extract logic out of components into plain
   functions and test those (e.g. `chat_model_groups`). Highest ROI; keep doing this first.
2. **Tier 1, component render tests** (`dioxus-ssr`): render a component to an HTML string and
   assert its structure.
3. **Tier 2, network-helper tests** (`wiremock`): point a `reqwest` helper at a fake BFF and assert
   the request it sends.
4. **Tier 3, real-component click tests**: mount the real component in a `VirtualDom`, fire real
   events at its listeners and assert what went to a stub server and what the screen then shows.
   Plain `cargo test -p camerata-ui`, no browser.
5. **Tier 4, the click-through harness**: the real app in a real browser against a real seeded
   server, for whole flows. `scripts/clickthrough.sh`, Google Chrome required. Runs on the Mac gate and, in the pinned test
   container, on GitHub's arm64 Linux runner (see "Test container" below).

Tiers 1 to 3 run in plain `cargo test -p camerata-ui` with no browser or wasm toolchain; their
dev-deps live in `crates/ui/Cargo.toml`. A feature the owner clicks through gets a Tier 3 test for
each control and a Tier 4 test for the whole flow.

---

## Tier 1: render tests (dioxus-ssr)

Render a component headlessly and assert the HTML contains the expected text/elements. Catches the
"component renders the wrong shape / an element vanished" class of bug (e.g. the recurring
model-selector-disappeared regression).

**The pattern** (see `crates/ui/src/cockpit/live_run.rs` → `mod render_tests`):

```rust
#[cfg(test)]
mod render_tests {
    use super::{ClarificationView, ClarifyQuestion};
    use dioxus::prelude::*;

    // A root component that mounts the component under test. It runs INSIDE the VirtualDom runtime,
    // so the inner component's hooks + event-handler creation work. (render_element() alone panics
    // with "Must be called from inside a Dioxus runtime" for a component that uses hooks.)
    fn harness() -> Element {
        rsx! {
            ClarifyQuestion {
                clar: ClarificationView { question: "Which storage backend?".into(), ..Default::default() },
                on_answered: move |_| {},
            }
        }
    }

    #[test]
    fn renders_question_and_submit() {
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("Which storage backend?"));
        assert!(html.to_lowercase().contains("submit"));
    }
}
```

**Caveats — what render tests CAN'T do:**

- **No interaction.** SSR renders static HTML; you cannot simulate a click or assert state changes
  from events. Assert presence/structure, not behavior. (Test the *behavior* of an `onclick` by
  extracting its logic into a function, or by testing the network helper it calls — Tier 2.)
- **Components that need context** (`use_context`, e.g. the toast signal) must have that context
  PROVIDED in the harness — wrap the component in a root that calls `use_context_provider(...)` first,
  or they panic. Prop-only / `use_signal`-only components (like `ClarifyQuestion`) need no setup.
- **`dangerous_inner_html` does not render under SSR** ([Dioxus #941](https://github.com/DioxusLabs/dioxus/issues/941)).
  The chat AI bubble uses it for markdown, so a render test there can assert the surrounding structure
  (the bubble, the "+ Add to learnings" button) but NOT the rendered markdown body.
- **`use_resource` (async fetches) are pending** on first render — the component renders its
  loading/fallback branch, not the loaded data.
- **SSR HTML-escapes special characters** in text/attribute content: `&` → `&#38;`, `>` → `&#62;`,
  `<` → `&#60;`. So `html.contains("Approve & resume")` and `html.contains(">_")` FAIL even though
  the render is correct. Assert on a **stable class name** (`uow-review-approve`), the unescaped
  leading word (`"Approve"`), or the **escaped form** (`"&#62;_"`) — not the raw special character.

---

## Tier 2: network-helper tests (wiremock)

The cockpit's `reqwest` helpers talk to the BFF. To test one, point it at a `wiremock` mock server via
the `CAMERATA_BFF_URL` seam (`crate::bff_base()` in `main.rs`) and assert the request it issues.

**Make the helper testable:** call `crate::bff_base()` instead of `crate::BFF_URL` directly (it
returns the `CAMERATA_BFF_URL` env override, else the production const). Convert helpers as you add
tests for them.

**The pattern** (see `crates/ui/src/chat/tests_context.rs` → `add_chat_learning_resolves_active_then_posts_the_reply`):

```rust
#[tokio::test]
async fn helper_sends_the_right_request() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "id": "proj-7" })))
        .mount(&server).await;
    Mock::given(method("POST")).and(path("/api/projects/proj-7/memory"))
        .and(body_json(serde_json::json!({ "kind": "decision", "text": "X" })))  // asserts the body
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)  // verified on server drop
        .mount(&server).await;

    std::env::set_var("CAMERATA_BFF_URL", server.uri());
    let ok = super::add_chat_learning("X").await;
    std::env::remove_var("CAMERATA_BFF_URL");
    assert!(ok);
}
```

**REQUIRED — serialize env-mutating tests.** `CAMERATA_BFF_URL` is a process-global env var, and
`cargo test` runs the crate's tests on parallel threads in one process. Two wiremock tests that set it
concurrently clobber each other's override (flaky failures). So **every** wiremock test that sets
`CAMERATA_BFF_URL` MUST carry the shared `serial_test` key, which serializes them crate-wide:

```rust
#[tokio::test]
#[serial_test::serial(bff_env)]   // <-- tokio::test OUTER, serial INNER (serial_test's async order)
async fn helper_sends_the_right_request() { /* ... set_var / call / remove_var ... */ }
```

`serial_test` is a dev-dep. All tests sharing the `bff_env` key run one-at-a-time relative to each
other (across all files), while everything else still runs parallel. `set_var` + `remove_var` around
the call is still correct; the key just guarantees no overlap.

---

## Tier 3: real-component click tests

The real screen (or panel) is mounted in a `VirtualDom` over a wiremock stub of the server. The test
finds an element by a stable mark (`id`, `data-control`, `data-place`), fires the real event at its
listener (the same closure a click runs), pumps the dom and asserts two things: the request that went
to the stub and what the screen then shows. The pattern is the `Mounted` helper in
`crates/ui/src/cockpit/scan/convention_click_tests.rs`. Use it for every control of a feature: each
button, each empty, loading, error and refusal state. It is fast and runs everywhere, but the server
is a stub and the page is not a browser.

A test that answers a folder or file dialog scripts it through `click_harness::dialog()` (or
`pick_next`), never through `camerata_ui::platform::install`. The platform is installed once per
process, and plain `cargo test` runs the whole crate in one process, so a second install panics in
whichever test comes second (#922; nextest runs each test in its own process and hides it). The
guard `click_harness::tests::only_the_harness_and_liveview_install_a_platform` fails on any other
file under `crates/ui/src` that calls `platform::install`.

---

## Tier 4: the click-through harness (whole flows)

`crates/ui/tests/clickthrough.rs` and `crates/ui/tests/clickthrough/`, run by
`scripts/clickthrough.sh` (feature `liveview-review`; the Mac gate runs it and so does the UI checks
job, in the test container, see "Test container" below). Each test gets a seed copy of a fresh
data folder (one `camerata seed-review` per variant per test binary run, copied per test), starts
a server on it, starts the liveview build of the app in front of it (`camerata-ui liveview`: the
real components, served to a browser on 127.0.0.1) and opens a browser context of its own in the
run's one headless Google Chrome (below), then clicks and types like a person and reads what the
screen and the server's own files say. A request-logging proxy sits between the liveview build and
the server, so a test can assert the requests a click sent. A missing Chrome fails the test; it
never skips. A test that could reach a model ends with `assert_no_model_calls`.

Each test binary run starts **one Chrome** (#1105): the first test that needs it launches it and it
serves the whole run, and each test opens a **browser context of its own** in it
(`Target.createBrowserContext`, over the second DevTools connection in
`crates/ui/tests/common/browser_link.rs`). A context has its own cookies, local and session
storage, history and cache, and is disposed of when the test's stack drops, so tests stay isolated
as they were with a Chrome each
(`waits::two_tests_in_one_chrome_cannot_see_each_others_storage`). What a test does not share is
its data folder: each still gets a fresh one. `camerata seed-review` takes 7 to 10 seconds in a
debug build (a third of a test), so each seed variant is run once per test binary run and the
folder is copied for every test, with the one path the seed writes (the data folder's own, in
`settings.json`) rewritten to the copy's. The copy carries the data folder only (each test's server
gets an empty state folder), so a seed that writes anything to its state folder fails when it is
first run, naming the file (`seed_copies::a_seed_that_wrote_to_its_state_folder_fails_naming_the_file`).
A copy is a folder of its own, and
`seed_copies::a_copied_seed_is_what_a_fresh_seed_writes` checks it holds what a fresh seed writes,
apart from the moments the seed stamped from the wall clock. A page in a context is laid out in
the 1440 by 913 viewport every page had in the one-window-per-test Chrome.

The run's Chrome is **replaceable**. A stack asks for its page through `open_page`: if Chrome no
longer answers on its browser link (it crashed, hung or lost the link) it is stopped and a new one
started with a profile folder of its own, and the report names the test that last had a page in the
old one, so a failure is not left to look like the next test's
(`shared_chrome::a_chrome_killed_mid_run_is_replaced_and_the_next_stack_opens`). The report, and
every failed call to the page (a script, a press, typing, a load, a new window size), also says
whether Chrome still runs or how it ended (exit status or signal) and its last words; it waits up to
two seconds for a Chrome that is just ending
(`shared_chrome::a_page_whose_chrome_died_fails_naming_the_signal`). A context whose disposal failed
is said aloud when it fails, and the next stack lists the contexts before it makes its own and
disposes of any that is left (a page left in one could reach the next test's server on a reused
port); if one will not go, Chrome is replaced
(`shared_chrome::a_context_left_open_is_cleared_before_the_next_stack_gets_its_own`).

A page that went away with "it is still running" is a **connection that was closed, not a Chrome that
died**. On Linux a read with a time limit is cut short (EINTR) when the kernel picks its thread for a
signal, also for one nobody handles, such as the SIGCHLD of a `git` that ends, and `headless_chrome`
takes that for the end of its connection. So the harness starts Chrome itself and connects the client
with SIGCHLD blocked in its threads (`crates/ui/tests/common/chrome_process.rs`,
`shared_chrome::the_connection_of_the_pages_outlives_processes_that_end`). A test's own socket read
with a time limit has to go on after `ErrorKind::Interrupted`.
Known and left: a run that is **paused** and goes on (Ctrl-Z and `fg`) loses its connection all the
same, because then a read is cut short whatever is blocked. Only `headless_chrome` can mend that, by
going on after `Interrupted`. Start such a run again.

Tests still run **one at a time** inside a binary: a stack holds `support::serial()`, and so does a
test that seeds on its own or runs the test binary as a child (`cleanup::`, which look for what a
run leaves behind), because a second stack beside it would load the machine the first is timed on
(`cleanup::a_child_run_waits_until_no_other_test_has_a_stack_open`). Nothing depends on which tests
of a binary run, or in what order: the first one that needs Chrome or a seed makes it, so a part of
a binary (`--exact` with some names) runs the same as the whole.

Two mounts:

- **The review lanes** (`Stack::open(seed)`): `camerata-ui liveview --project <id>` serves the review
  shell of one project and nothing else (`liveview_serves_only_the_review_lanes`), against
  `camerata-server` as a process.
- **The whole app** (`Stack::open_app(seed)`, #757): `camerata-ui liveview --app` serves the desktop
  window's own content (`AppShell`): the Projects home, the real project menu with every
  console, the Inspection setup and its live run, the results and the review shell, Settings. Only the
  desktop's launch side effects are left out. The server is the real router in the test's own
  process, built from `AppState::from_data_dir`, with a middleware that puts the zero-token seams in
  scope around every request: when a test clicks **Start inspection**, the job runs on the recorded
  judgments of the zero-token rehearsal (#568, the shared kit in `crates/cli/tests/rehearsal`). The
  finder's turns go to the real API transport over the rehearsal's scripted wire, every other pass
  to its scripted model behind a fake Message Batches API. A step that asks a model once and has no
  seam (the chat, a mockup) gets the reply a test records with `stack.app_server().reply_to(...)`:
  the server answers that path with it and the step does not run (`markdown_text.rs`). The scripted
  replies never reach the usage meter, and the developer's provider keys are taken out of the environment. Every
  Anthropic, OpenRouter and OpenAI URL goes to the test rig's dead local address (#887, #914) and
  every other provider client to the harness's own proxy (`Refusals`); each refuses every request
  and keeps what it asked for: a call that went around the seams never succeeds, so the meter alone
  could not show it. In a whole-app stack `assert_no_model_calls` therefore also fails when a model provider
  (Anthropic, OpenRouter, OpenAI) was asked anything after the stack opened (saving a provider key
  in the seed makes the app read that provider's model list, which is listed but allowed).
  `full_app.rs` is the smoke test: open Projects, open the seeded project, click every nav tab,
  start an inspection and land on Review.

**Reaching the inspection (#1509).** The Inspection page becomes a main screen with sub-screens
(#1178), so a test never presses the page's own navigation: it calls a helper of `support.rs`, and
a story that moves something changes that helper only.

| To | Call |
|---|---|
| go to a place of the page (`Main`, `ReviewFindings`, `ClientPackage`, `SavedInspections`, `Schedule`, `ChooseRules`, `InspectionSettings`, `ProjectSettings`, `RunStatus`, `RunCost`, `Start`, `ReviewSettings`) | `Stack::open_inspection(InspectionPlace::Schedule)`; `Main` also leaves the place that shows |
| show another list of the one table (`Conventions`, `NoConvention`, `NotAssessed`, `RuleOptions`, `Patterns`) | `Stack::open_inspection(InspectionPlace::Conventions)` from anywhere, `show_view(label)` from the table, `wait_view(label)` after a key or a link; `support::VIEW_BUTTONS` to look at the row itself |
| open or close the review settings | `Stack::open_review_settings`, `close_review_settings` |
| go to another screen of the project | `Stack::open_screen(&RULES)`, or `open_screen_meanwhile` while an answer is held back; `support::SCREEN_BUTTON` and `SCREEN_BAR` for a test that they are not there |
| see which screens the project offers, and which one shows | `Stack::wait_for_consoles`, `screen_name`, `wait_screen_name` |
| go back to Projects | `Stack::go_to_projects` (waits for the page to go quiet), `go_to_projects_meanwhile` (while an inspection runs) |
| open a project on the tab | `Stack::open_project(name, &INSPECTION)`, the one copy of that screen |
| add the seeded repository and propose rules | `Stack::propose_rules`; its halves are `add_repository` and `press_propose_rules` (waits for nothing, for a proposal that fails), with `wait_for_propose_on` and `rules_are_proposed` |
| press **Inspect code against selected rules** | `Stack::press_inspect` (waits for the figures), `press_inspect_button` (waits for nothing), `open_preflight` (from the empty page) and `inspect_is_on` |
| start the inspection | `Stack::start_and_finish` (waits for the end) or `wait_for_start_on` with `press_start`; `support::PREFLIGHT_START` to read the button |
| press the findings table's **Export CSV** | `Stack::mark_findings_export`, which tells it from the proposed rules' one, then a click on the mark |
| see the results | `Stack::open_review` (waits for the tree's rows), `open_review_even_empty` (a run that may find nothing), `wait_for_review_reporting`, `open_queue_tab`; the first and the last also `_by_keyboard`, and `open_review_without_the_server` |

`scripts/check-clickthrough-nav-seam.sh` fails when any other file under `crates/ui/tests` names one
of those selectors (the marks `data-screen`, `data-overlay` and `data-view` of the new navigation
included) or copies the `INSPECTION` screen, and says which helper to use. Its own test,
`scripts/test-check-clickthrough-nav-seam.sh`, runs it on the repository in the script tests job.
`clickthrough/inspection_places.rs` opens every place through the helper.

**Settling.** A screen draws before its first reads return, so a test that clicks or marks the
request log right after a screen opens can race those reads (#747). `Stack::open`,
`Stack::open_project` and `Stack::open_screen` return only once the screen has settled: every boot
read the screen names has landed, nothing is in flight at the proxy, no loading marker is on the
page and the log stayed still for three polls. The app's timed reads (`BACKGROUND_POLLS`: the usage
meter, the health and notification watchers) are logged but never waited on.

Two reads that follow one decision land in any order too: the export button can show before the
strip's Held count has moved, since the gate and the strip are separate reads. Wait on each thing the
test asserts, not on its neighbour. A group decision in the Queue needs the release gate's answer, so
press it as `[data-control="queue-hdr-confirm-all"]:not([disabled])`. To make a read land late on
purpose, open the stack with `Stack::open_holding` (the review lanes) or `Stack::open_app_holding`
(the whole app); `Stack::wait_for_store` waits until the server's own file holds what the screen
already shows.

**A server that goes away.** `Stack::server_away(true)` cuts the app off from the server until
`server_away(false)`; the test's own reads of the store go on. `Stack::lose_answer("/decisions")`
loses the answer of the next write to a path with that ending: the server does it and the app never
hears of it. `clickthrough/queue_store.rs` uses both.

**Pressing (#917).** A press is never blind. Before the pointer moves, and again once it is on the
target (its arrival can re-draw the page), the page must hold still: the target's box, the point to
press and what is on top there the same for three animation frames running, with the target on top.
A target that has gone off screen (the app scrolled the page after the mark, as the tree lane does
when it follows its cursor) is scrolled back into view and the frames are counted again. Only then
does the press go out, at that very point. A target that something else covers is not pressed: once
`PATIENCE` runs out the test fails, naming what is on top of it. While the press is out, a guard in
the page stops any part of it (the down, the up or the click) that would still reach something else
that acts, before the app's listeners see it, and the test fails naming it; so a page that moves
under a press can make a test fail but never makes the app act on the wrong thing. Once the pointer
is on the target, a re-draw that removes it with no copy in its place and leaves something that acts
under the pointer fails the test too, naming that thing; the harness does not guess which element
was meant. `CAMERATA_CLICK_PICTURES=<folder>` writes the pictures a test takes for people
(`Stack::picture`); no test compares them. To see a test hold on a loaded machine, run it with
`CAMERATA_CLICK_CPU_SLOWDOWN=6`:
every page then runs six times slower than the machine can (Chrome's own CPU throttling, over the
DevTools protocol).

A click is pressed
again only when its target never had the press: Chrome found the marked node gone, the page found
neither it nor a copy of it in its place, or the page moved between the press and its release and the
click landed on something inert. The mark puts a listener on the target
and the page judges where each press landed as it lands. A control's identity is what it is (its
kind, role, label or text, route and class) and where it sits (the ids of it and of every element
holding it, innermost first; the app gives each row, card and tree node an id built from what it
shows). Where two twins share both (rows with no id), the target's row text (its file and line, say)
must match too. A press on the copy the app re-drew in the target's place, with the same identity,
or on a control holding the target counts as landed and is never repeated, since a second press
would export or start twice. A press that lands on anything else that acts fails the test at once,
naming what it hit, since the app may have acted on it. That covers a twin in another row, any other
control or focusable region and any node the app listens on: a row, card, tree node or overlay with
a click handler that does not hold the target (the liveview marks each such node with
`data-dioxus-id`). Only a press on something inert (the target's own row or region, or a node
nothing listens on) is pressed again. Wait on what stays, not on a toast: a toast leaves after a few
seconds and a burst of others pushes it out sooner, so a loaded machine can look for it too late. A
save or copy is waited on through the platform's call log (`Stack::wait_for_platform_call`). A
toast that was shown is waited on with `Stack::wait_toast`: the page records every toast the moment
it appears, so a loaded machine that looks late still finds it (#775). The record has one entry for
each toast, so two toasts with the same words are two entries and a wait for the second one
(`Stack::wait_toast_count(text, 2)`) does not pass on the first. What a toast said is read
from that record (`Stack::toasts`), never from the screen, where it may already be gone. A loop
that fails on a refusal while it waits for a save reads only error toasts from that record
(`Stack::error_toasts`, `.toast.error`), never every toast (#1230): the boot warning or an info
toast from an earlier step can still be up, and the success toast shows as soon as the save is
done. Never widen `PATIENCE` to get a test through: a wait that runs out is a bug to find. A wait
whose page text cannot say why it ran out (a run that may be live, failed or never started) can
carry a failure report: `Stack::wait_for_reporting` takes a closure that runs once, only on the
failing path, and its text is appended to the panic (`clickthrough_det_only_no_key.rs` prints the
server's run statuses this way).

**Waits (#1105).** The harness has no fixed sleep that hopes a screen is done (the one deliberate
2 second quiet look in `cleanup::left_after` comes after its waits, to see whether a process that
outlived the watchdog can make its scratch folder again). Every wait is a
condition with a deadline (`crates/ui/tests/common/wait.rs`; a few story files still poll in a loop
of their own, with a deadline too): it polls, returns the moment the
condition holds, and when the deadline passes it fails with `timed out after <deadline> waiting for
<what>`, followed by what the page said and the liveview log. A wait with no page expression to
read uses `Stack::wait_on_state` (`Stack::wait_for_store` for a store file, the platform's call log); a quiet stretch (a look
that must send nothing, a boot read that must not come late) is counted in the page's own animation
frames with `Stack::wait_frames`, so a loaded machine, which draws fewer frames a second, gets a
longer stretch rather than a shorter one. A test that needs a different deadline uses
`Stack::wait_for_within`. The short polling interval inside a wait is not a sleep for a result.

**Reading.** `Stack::text`, `js_string`, `js_bool`, `js` and `strip` look at the page once, as it is
at that moment. After an open, a press, a drag or a restart the page is still drawing, so a read
there passes on a fast machine and reads nothing on a loaded one. An `open_...` helper is no excuse: it
waited for its own sign that the screen is there, and another part of the screen can draw later.
The first look after such a step is a wait for what the test needs:

- a value the test knows: `Stack::wait_reads(what, expr, want)`, in place of a read and an
  `assert_eq!`. When the value never comes it fails with the last thing it read and the value
  wanted, so a part that is really gone still fails;
- a condition or a text: `Stack::wait_for`, `Stack::wait_text`;
- a value that changes in steps (a dragged width, a search typed key by key): wait for its last
  value, not for the first change;
- something that must not be there: first wait for a part that draws with it, then read. A read of
  nothing on an empty page proves nothing.

`scripts/check-clickthrough-early-reads.py` follows each function from top to bottom and names every
read that comes after an open, a press, a drag or a restart with no wait between them. The script tests job
runs it through its own test. A read that must happen at once says why on its line or the line
above: `// read at once: <why>`. The check cannot see a wait for something else than what is read
next; that is for the author and the review.

**Build the click-throughs from a clean tree.** `crates/server/build.rs` records
`CAMERATA_GIT_DIRTY=1` when `git status --porcelain` is not empty (untracked files count), and a
client inspection refuses to start on a dirty build ("This copy of Camerata was built with changes
that are not committed"). The tests that seed a client engagement (`clickthrough_det_only_no_key`
and others that start one) then see their run fail at once and wait out `PATIENCE` for a Review
that never shows. The flag is set when the build script last ran, which includes a change of HEAD.
Commit or remove local changes before the build, and keep byte-code out of the tree
(`.gitignore` ignores `__pycache__/` and `*.pyc`, and `scripts/test-python-bytecode.sh` pins it).

**Adding a story's seed and screen.** A story extends the harness from its own test file, with no
change to `support.rs` or `app_server.rs`; `story_extension.rs` is the worked example.

- **A seed** is an associated constant on `Seed`: a `camerata seed-review` variant and an optional
  setup that runs once the server is up, through the server's own routes. Names are made up, and a
  value shaped like a secret is built at run time with `made_up_secret` (never a literal that looks
  like a key). A story that needs new seeded data adds a `--variant` to `camerata seed-review` and
  names it.

  ```rust
  #[allow(non_upper_case_globals)]
  impl Seed {
      pub const Pack: Seed = Seed::variant("base").then(link_the_pack_sample);
  }

  fn link_the_pack_sample(project: &SeededProject) {
      project.link_repo("acme/agent-pack-sample", &[("README.md", "# A sample\n")]);
  }
  ```

  `Seed::Inspect` is the base project ready for a zero-token inspection (API backend, a made-up key,
  the maintainer's own engagement); a story that needs that and more calls `ready_to_inspect` from
  its own setup.

- **A screen** is a `Screen` value: the nav tab's exact text, what the screen shows once it is there,
  and the reads it makes when it opens (the end of each path). The route itself is the real nav: a
  story adds its `CockpitView` and tab to the cockpit, and the whole-app mount serves it with no
  change to the mount.

  ```rust
  pub const AGENT_PACK: Screen = Screen {
      tab: "Agent Pack",
      shows: (".agent-pack-head", "Agent Pack"),
      boot_reads: &["/agent-pack"],
  };
  // stack.open_project("Acme Portal", &full_app::INSPECTION);
  // stack.open_screen(&AGENT_PACK);
  ```

  To find a new screen's boot reads, open it once and read `stack.requests_since(mark)`; name the
  reads that are the screen's own (a resource it loads when it mounts), not the app-wide ones every
  view shares. `full_app.rs` holds the screens of every tab the cockpit has today, with their reads.
  `open_screen` opens a screen that is not showing: a tab that is already open reads nothing again.

**A saved inspection from before #924: `--variant clean-before-key-values` (#1005).** The `clean`
project with the key-value record taken out of its saved inspection file, as a build before #924
saved it: every export is refused until **Check this inspection for key values** makes the record
from the seeded clone (`clickthrough/key_value_check.rs`).

**A story with an inspection of its own (#1789).** `Seed::variant("base").with_fixture("nine-areas")`
seeds the server from `crates/ui/tests/fixtures/<folder>` instead of the review demo; the folder holds
the same four files (`run.json`, `overlays.json`, `moved.json`, `clean.json`). `run.rules_checked` in
`run.json` names the rules the run checked, for a story that reads "Rules checked" in the package.
`clickthrough/nine_areas.rs` uses it: one start of the app and one export for all nine areas.
`clickthrough/result_texts.rs` uses `result-texts`: a linter's row (`tool` and `code` on a site), a
problem nobody settled, saved with the older headline, and a row with a review flag.

**A lane with its own test binary: the Agent Pack (#773).** The pack's tests live in
`crates/ui/tests/clickthrough_pack.rs` (target `clickthrough_pack`), which links the same harness
(`support.rs`, `app_server.rs`, the rehearsal kit) and none of the other lanes' tests, so the
pack's stories add their files there and never edit `clickthrough.rs`. `scripts/clickthrough.sh`
runs every `clickthrough*` binary. There is no second mount: the pack is served by the whole-app
mount, and its route is the real nav tab once the cockpit has it (#765).

- **`Seed::Pack`** (`clickthrough/pack.rs`) is `camerata seed-review --variant pack`: the made-up
  client project **Acme** on a client engagement (API backend), its one repository
  `acme/agent-pack-sample` linked to a real git clone under the data folder and one sealed
  inspection of it with every held row released. Beside the code the findings point at, the clone
  holds the files a coding tool reads that a client typically has: `AGENTS.md`, a
  `.claude/settings.json` with one allow entry of the client's own, a pull request template and
  `CODEOWNERS` (`crates/server/src/seed/pack.rs`). It is deterministic: the commit carries a fixed
  identity and date, so two seeds give the same commit id, the same project and inspection ids and
  the same stores (only the moments the server stamps a write whose route takes no time differ: a
  merge, an Engine Check verdict, a decision the fixture gives no time).
- **The hook** is `stack.pack_sample()`: `commit_client_edit(files, message)` commits an edit as the
  client would (`Some(text)` writes a file, `None` removes it; the date depends only on the number
  of commits, so the same edits give the same ids), `check_at_head()` runs the token-free
  re-inspection at the current commit through the server's own start route (the deterministic
  checks only, so no model can be asked) and returns the inspection it recorded; `advance` does
  both. Each re-inspection is where the pack's check runs (#554), so the hook re-runs it with no
  change once the check exists. A client inspection refuses to start on a build with uncommitted
  changes, so commit before running a test that calls the hook.

  ```rust
  let stack = Stack::open_app(Seed::Pack);
  let sample = stack.pack_sample();
  let checked = sample.advance(&[("CODEOWNERS", None)], "The client removes CODEOWNERS");
  assert_eq!(checked.sha, sample.head());
  ```

**A lane with its own test binary: the Fix tier (#789).** The whole Fix tier owner flow is one
test, `crates/ui/tests/clickthrough_fix_tier.rs` (target `clickthrough_fix_tier`), files under
`crates/ui/tests/clickthrough/fix_tier/`. The Fix stories add their steps there and never edit
`clickthrough.rs`.

- **The sample** (`shop_planted.rs`) is `acme-shop-planted`: the made-up client project
  **Acme Shop**, two repositories (`acme/shop-web`, `acme/shop-api`) with one planted problem per
  severity tier, and the client's Fix package of seven Fixes. Fix 7 is the one the client does not
  want and Fix 5 needs the owner's decision. Fix 2's builder edits an existing test. Fix 3 and
  Fix 4 are the conflicting pair: the planner predicts them apart, but both change `src/money.ts`.
- **The stub script builder** (`script.rs`) is all the stubs answer, built from the sample alone:
  the Families from the real planner (#668), each Family's files as its scripted builder writes
  them, the conflicts and the baselines. It also gives the delivered Families after the pair is
  joined, with their pull requests and how each ends on **Refresh pull requests**. Its unit tests
  (`crates/ui/tests/fix_tier_script.rs`) need no browser, so CI runs them; the merge checks build
  each Family's branch in a real git repository and merge the branches in both orders.
- **The seed** (`seed.rs`, `Seed::ShopPlanted`) is the base seed plus the shop project, made
  through the server's own routes: a client engagement on the API backend, both clones linked, one
  inspection of both with the deterministic checks only (no model can be asked), each row the
  release gate holds decided and the results saved as the project's onboarding draft, so
  **Continue where you left off** opens them. The seed fails unless the inspection finds every
  planted problem those checks can find (`Fix::found_by`; today only Fix 1's, the critical one)
  and the release gate holds the critical one. A client inspection refuses an uncommitted build, so
  commit before running it.
- **The walk** (`flow.rs`) is steps 1 to 11 of section 2 of the Fix tier flow on #247, with a
  restart after Approve and, after Close, a refused Run and a record that lists every finding once.
  A step that is not built yet fails closed: `Walk::gate` waits for the flow's text and, when it
  never comes, stops the walk with "The Fix tier walk stopped at step N (name): ... That step is
  not clickable yet: it is built by #...". A double the harness does not have yet stops it the same
  way (`require`, with the `HARNESS` flags: #971 code host, #972 container runner, #973
  scripted Fix runs); each issue sets its flag when it lands. Three checks are functions that stop
  the walk until their issue writes the body, so no flag can pass them: `restart_app` (#974),
  `pushed_pull_requests_merge_either_order` (#971) and `the_fix_package_is_the_samples` (#399,
  how a sealed inspection becomes the client's Fix package). It never skips, and no step is a
  comment. Controls are found by the flow's labels matched exactly (a count in brackets may
  follow), so **Confirm** never presses **Confirm scope**; a Family's state is checked in its own
  row.
- **A ratchet, never a red gate.** The walk is `#[should_panic(expected = "The Fix tier walk
  stopped at step 1 (Start): ...")]`: the step it stops at today. The Mac gate's click-through step
  stays green and every lane after it still runs. The walk fails when it stops earlier (a
  regression or a broken seed: the panic differs) and when it gets further (no panic, or another
  step's). Each Fix story that makes a step clickable moves the expected step forward in the same
  change; the story that makes the last step clickable removes the attribute.

  ```bash
  scripts/clickthrough.sh the_owner_clicks_the_fix_tier_from_a_sealed_inspection_to_a_closed_engagement
  ```

  On Linux, point `CAMERATA_CHROME` at the Chrome binary first (`/usr/bin/google-chrome`); on a Mac
  the script finds Chrome in `/Applications`.

- **The key hint keeps its height (#1550).** `clickthrough/key_hint_height.rs` takes the focus off the
  Escalations queue and off the Engine Check card at six window widths and requires the key hint to
  be as tall as it was. The Review tree's own case is `pane_holds_still`.

- **Inspection ready: the steps that work today (#1193, epic #1190).** One file per step in
  `crates/ui/tests/clickthrough/inspection_ready/`, each walked as the operator does in the whole
  app, with the recorded judgments (no model is called), asserting the text, the counts and the
  buttons the operator sees. Navigation they share lives in `clickthrough/support.rs` (see
  "Reaching the inspection" above), `clickthrough/inspection_steps.rs` (`Stack::create_project`,
  `inspect_with_limit` and `set_spend_limit`) and `clickthrough/site_detail.rs`
  (`open_site_detail`), not copied into the tests. The export check needs Typst on the path, as the
  other export tests do (`scripts/ci-install-typst.sh`).

  | Step | Test | What it proves |
  |---|---|---|
  | A2 | `create_project` | A new project is made from the Projects home, opens on the brownfield inspection, with client engagement on and its blank client name said to be required before export. |
  | A5 | `settings` | Every inspection setting (models, where it runs, client engagement, exclusions, client name, checks, run mode, spend limit) saves, says so (the "Client name saved." toast), and is still there after a reload. No field promises a later story. |
  | A6 | `preflight` | The estimate shows before Start; the pre-flight shows its figures and the Spend limit line, and every refusal (a limit under the projection, no limit on a client inspection, an exclusion that matches no file) shows before Start with Start switched off. |
  | A6 | `suggested_limit` | The spend limit the pre-flight suggests is one it accepts: typed into the Spend limit field, it shows no refusal and leaves Start on (#1202). |
  | A7 (part) | `stop_resume` | A run stopped by its spend limit shows what was left; Run what remains pressed at once shows the plan, with its limit field and Confirm, and never says the run is being worked on. A crash is #1188. |
  | A8 (part) | `triage` | After a real inspection: keep, ignore, tech debt, false positive and merge a duplicate each show on the site's detail, move the strip's counts by exactly one, and are on file with their reason; the palette filter narrows its lines and writes nothing. |
  | A9 (part) | `export` | The nav meter, Actual cost and Spent are the same dollars once the meter has heard of every call; the gate says how many rows it holds; the export package is saved at the path the operator chose, as a zip with the workbook and the data, listing the findings. |
  | A9 (part) | `export_after_run` | Every row the gate holds after a run can be decided in the tree so the export clears. A held row at a shared place opens the place question, which names the held rule and commits with a typed reason, and Held falls by one each time. |
  | A8 and A9 (support) | `detail_settle` | The press on a decision waits for the page to have followed the cursor to its row: the tree scrolls the focused row into view after the pane is drawn, which on a slow machine moved the pane under the pointer. The test runs that scroll 1.5 seconds late and checks `Stack::open_site_detail` does not return before it. |
  | A8 (#1550) | `pane_holds_still` | The key hint under the tree is as tall once a press on the pane takes the focus away as it was while the tree held it, so the sticky pane does not slide under the press. Every other test here opens its row with `Stack::open_site_detail`, which takes the focus off the tree first. |

  ```bash
  scripts/clickthrough.sh inspection_ready::
  ```

**Nothing is left running.** Every process a stack starts (the server when it is a process, the
liveview build) is killed by the stack's drop, which also runs on a panic, and its browser context
is disposed of. The run's scratch folder holds Chrome's profile, the kept seeds and every test's
work, data and log folders (`tests/`). It has a watchdog from the moment it is made: a shell in
its own process group that kills Chrome and removes the folder once the test process is gone,
however it ended (a normal exit, a stopped gate, a runner's timeout, Ctrl-C, `kill -9`), so no
headless Chrome and no folder of the run's own outlives it, even a run that only seeds (#775).
The folder is named `camerata-clickthrough-<pid>-<random>` and the watchdog matches a profile
only up to the end of its argument, a `/` or a space (the script and `cleanup::uses_folder` both
do), so one run's watchdog never touches another run's Chrome. The tests and the watchdog do not
depend on `procps` (the test image has it, but a machine without it works the same): the tests read
`/proc` and the watchdog falls back to it
(`cleanup::a_watchdog_on_a_machine_without_pkill_still_stops_what_uses_its_folder`).
`cleanup::` runs the test binary as a child and checks nothing is left after a normal exit
and after `kill -9` (its tests are `serial(process_env)`, the workspace's one serial key, since
they count processes). Another watchdog kills a test's own processes if the test process is killed before its drop can run.
The visual
gate's screenshot Chromes (`scripts/visual-check.sh`, one per worker for its whole share) are watched
by the same watchdog (`crates/ui/tests/common/watchdog.rs`). Each of their screenshots runs in a
browser context of its own, disposed of after it even when the shot fails, so no page sees the
storage, history or cache an earlier one left (`crates/ui/tests/visual/capture.rs`).

**Killing the app and opening it again (#1188).** `Stack::open_app_process(seed)` serves the whole
app from a server that is a process of its own: the test binary started again
(`clickthrough/app_process.rs`), because the recorded judgments exist only in a test build. The
binary defines a `#[test]` named `serve_the_app_as_a_process` that calls `app_process::serve_if_asked()`
(run on its own it checks the harness piece). The test's hand on that server is
`stack.app_process()`: `hold_after(n)` lets `n` finder pieces send and holds the rest until
`open_gate()`, `piece_runs()` counts the pieces sent, `fail_next_propose(status)` forces one failed
Propose rules. `Stack::crash()` sends the server SIGKILL (no destructor runs) and `Stack::close()`
lets it exit on its own; both end the page, the liveview build and the proxy too, and return a
`Crashed`, which keeps the data and state folders. Read what the end left under
`<state>/camerata/runs/<id>/` (`run.json`, `lock.json`, `checkpoints/`) before opening the app
again. `Crashed::reopen()` starts a new server process, liveview build and Chrome over the same
folders, with no seed or setup run again, and saves the made-up Anthropic key once more, because a
server under the no-keychain switch keeps credentials in memory and a real app's keychain keeps them
across a restart. The harness lock is held between the two, so no other test runs in between.
`crates/ui/tests/clickthrough_crash_resume.rs` is the worked example.

**A visual page is hidden until it is ready, then drawn once (#1145).** `queue/30k @1440` once failed
the gate with no change to it: about 300 pixels at the edges of rounded boxes differed by a few
levels. The page is laid out the same every time. Chrome draws a long page in tiles, and a tile drawn
while the page was still taking shape (its rows arriving, the window being resized) keeps what it
drew, because nothing asks it to redraw. Reproduced on Linux by running every page 20 times slower
(`CAMERATA_VISUAL_CPU_SLOWDOWN=20`): 5 of 8 shots differed from the shot at speed, each in a
different run of rows. `prepare_page` therefore hides every page from its first paint
(`HIDE_STYLE`: `visibility: hidden` on everything, no layout change) and the ready step
(`READY_JS` in `capture.rs`) removes that style only after every other check holds, so the page is
drawn once, in its final layout, and never redrawn in place. A hidden page that cannot be revealed,
or that is not reported as revealed, is not photographed. The tolerance is unchanged: no changed
pixel, and a sample of 16 shots (8 states at both widths) is pixel-identical to the single-paint
capture it replaces.

Round 2 of #1145 repainted the page in place instead (shift the body and every scroll container one
pixel, then put them back). On a Mac that left `findings/held-rows @1000` drawn two ways at random:
four anti-aliased pixels at the corner of the detail panel, where it meets the right edge of the
viewport, differed by 1 in 13 of 20 runs. A redraw over pixels already drawn can blend an edge pixel
twice, so nothing is redrawn now. Tests: `queue_30k_is_photographed_the_same_pixels_loaded_or_not`
(red before the fix) and its twin `a_one_pixel_style_change_on_the_ask_buttons_still_fails_the_check`,
`a_page_hidden_until_ready_is_photographed_revealed`, `a_page_that_cannot_be_revealed_is_not_photographed`,
`every_page_is_hidden_until_the_capture_reveals_it` and
`findings_held_rows_at_1000_is_photographed_the_same_pixels_every_time`, which photographs the
state eight times in one run and fails while it is unstable (stable on Linux, so it can only be red
on a Mac). When a visual state flakes, first photograph it repeatedly at
`CAMERATA_VISUAL_CPU_SLOWDOWN=20` and compare the shots with each other before touching the
tolerance or the page.

---

## Test container (#1105, stories 1a and 1c)

The click-throughs and the visual check run in **one pinned container** so the same code draws the
same pixels on GitHub, on the owner's Mac and on any builder's machine. The image is
`ci/test-image/Dockerfile`, Linux arm64: it runs natively on an Apple silicon Mac (Docker or
Colima) and on GitHub's arm64 Linux runners (`ubuntu-24.04-arm`), and under emulation on x86
(slow; the click-throughs should pass there, the visual check there is unproven).

**What is pinned in it.**

| What | How |
|---|---|
| Base image | `ubuntu:24.04` by digest. `scripts/in-test-image.sh` refuses to build while the digest is a placeholder and prints the digest the tag resolves to, to review and pin. It is fetched from `mirror.gcr.io` (Google's Docker Hub mirror, same digest) because Docker Hub throttles GitHub's runners. |
| Packages | apt reads a dated snapshot of Ubuntu's archive (`APT_SNAPSHOT` in the Dockerfile), not the live archive, so a rebuild installs the same versions. apt retries a failed fetch. `APT_RETRIES` is 5 by default, which means five retries (six attempts), with apt's delay between them. `APT_HTTP_TIMEOUT_SECONDS` sets a timeout of 30. When the retries run out the build fails. It never falls back to another mirror. The list is `scripts/ci-apt-deps.sh`, the same one the CI jobs use, so it also installs the CJK and emoji fonts the page text can fall back to. |
| Browser | Chrome for Testing, the version the baselines were approved with (`baselines/CHROME_VERSION`). `scripts/ci-install-chrome.sh` checks the zip against a pinned SHA-256 and a pinned MD5 (Google's own recorded hash of the object) and checks that the binary reports the pinned version. Any difference fails the build and installs nothing. |
| Rust | The toolchain is pinned by **version only**: the channel in `rust-toolchain.toml`, with its components. rustup checks each component against that release's manifest, but the image holds no checksum of its own for it. `rustup-init` is pinned by a versioned URL and a SHA-256 (`RUSTUP_VERSION` and `RUSTUP_INIT_SHA256_AARCH64` in the Dockerfile). The CI job needs no Rust toolchain on the runner itself, so nothing outside the image is unpinned. |
| typst | `scripts/ci-install-typst.sh`, checked against a pinned SHA-256 (the export click-through reads a PDF). |
| Process tools | `procps` (`pgrep`, `pkill`) is listed in the package list so the image always has them (the pinned base happens to carry it already, but nothing here relies on that), and the click-through cleanup tests call them. `scripts/in-test-image.sh` fails by name if either is missing. |
| Locale, time zone | `LANG=LC_ALL=C.UTF-8`, `TZ=UTC`. |
| Window size, device scale | Fixed by the tests: 1440x1000, `--force-device-scale-factor=1`. |
| Marker | `CAMERATA_TEST_IMAGE` holds the image's version, the hash of every file it is built from. The runner script refuses to run in an image whose marker is not the version it asked for. |

`scripts/test-test-image-pins.sh` fails when one of these floats. The browser's own sandbox is off
inside the image only (`ci/test-image/chrome-in-image`): a container cannot make the user namespace
the sandbox needs without extra privileges, and the container is the sandbox.

**Running the stages locally.** Docker (or Colima) must be running.

```bash
scripts/in-test-image.sh clickthrough                  # every click-through, in the image
scripts/in-test-image.sh clickthrough the_owner_clicks # one test, by name filter
scripts/in-test-image.sh visual                        # the visual check, in the image
scripts/in-test-image.sh run bash                      # a shell in the image, repo mounted (-i, plus -t on a terminal)
```

The first run builds the image (several minutes) and tags it with the hash of its files, so it is
rebuilt only when one changes. The repository is mounted at `/work`, the container runs as your
user, and build output goes to `target/test-image`, never to the Mac's own `target/`. The first
build of the workspace in the image is a full build.

**What the visual check does today.** The committed baselines in
`crates/ui/tests/visual/baselines/` are still macOS Chrome renders, so `scripts/visual-check.sh`
inside the image stops at "platform differs" and `scripts/visual-approve.sh` still works outside
the image. Both change with story 1b (bundled fonts, and re-approving all 198 baselines in the
image, with the visual reviewer's per-image verdicts), which is also when `visual-approve.sh`
starts refusing to run outside the image. Until then the CI job runs `scripts/ci-visual-linux.sh`
in the image, **report only**: it approves a baseline set of its own into
`target/test-image/visual-linux-baselines` (through `CAMERATA_VISUAL_BASELINES`), then checks a
second render against it, and uploads the set as the `visual-linux-baselines` artifact and the
actual and diff images as `visual-diff`. A green result shows only that the capture is stable from
one render to the next; it cannot show that a screen changed, because the baselines come from the
same commit. The committed macOS set is never read or rewritten by that step.

**The CI job** is `.github/workflows/ui-checks.yml` (workflow name `UI checks (Linux)`). It runs for
pull requests into `feat/audit-report-export` and `main` that can change a screen (the `paths` list
in the workflow; owner, 2026-12-22) and in full after each merge to either. It is
**not a required check** and `govern` in `ci.yml` does not wait for it (owner, 2026-12-14); the
click-throughs become blocking only after about three green gates, a later owner call. It runs on
four machines (next section). **A red click-through fails the run** (a click-through that fails
only in the container gets a fix or an issue of its own, never a skip or a looser wait); the visual
check is report only.

**UI checks on four machines (owner, 2026-12-22).** On one arm64 runner the run took 95 minutes in
a row (run 50904459501: image load 1, build 11, click-throughs 64, visual check 17). The workflow
now has four jobs and compiles once:

| Job | What it does |
|---|---|
| `build` | Loads the image, builds the server, the liveview binary and every test binary once, lists the click-through tests (`scripts/ui-shard.sh list`), and packs `target/test-image` with `scripts/ui-build-artifact.sh pack` into one artifact of the run (`ui-build-output`, one day of retention). Its size and sha256 are job outputs. |
| `clickthrough` (shard 1 to 3) | Loads the image, downloads the artifact, **checks size and digest before it extracts anything**, unpacks it at the same path and runs its third of the list: `scripts/ui-shard.sh run`. |
| `visual` | Same artifact, runs `scripts/ci-visual-linux.sh`. Report only, as before. Same artifacts, same names (`visual-linux-baselines`, `visual-diff`). |
| `verify` | Always runs last. `scripts/ui-shard.sh verify` proves that the tests the shards RAN equal the full list minus the `#[ignore]`d ones, each exactly once; a shard that left no result (failed to start, cancelled, empty) fails it by name. It also fails when the build or a shard did not succeed. It keeps the old single job's name. |

Never more than four machines run at once, and every job counts against the account's pool of 20
concurrent jobs.

**How the list is split.** The built binaries print their own test list
(`cargo test --test 'clickthrough*' -- --list`), sorted; shard *k* of *n* takes the lines whose
number leaves the remainder *k-1* when divided by *n*. The list is made at run time, so a new test
(or a new `clickthrough_*.rs` file) lands in exactly one shard with no edit, and no hand-kept list
exists that could go stale. Tests of one module sit next to each other in the sorted list, so
the rule spreads them across the shards and balances the time without a table of timings. Each
shard then runs, per binary, `cargo test --test <binary> -- --exact <its names>`: the same libtest
runner as `scripts/clickthrough.sh`. A red binary does not stop the next one (as `--no-fail-fast`
before), and the shard exits 1 at the end. Tests that are `#[ignore]`d stay reported as ignored.

**Why the tests run one at a time inside a machine, and still do.** Every click-through takes
`support::serial()`, a process-wide lock: the tests share one machine and one Chrome install, and
a page drawn on a loaded machine is what `CAMERATA_CLICK_CPU_SLOWDOWN` simulates. Running two at
once would change what they prove, so the split is across machines only. This is also why the shard
runner uses libtest and not `cargo nextest` (one process per test, which would run them all at once
and make the lock useless).

**What the proof catches.** `scripts/test-ui-shard.sh` is red-first for each case: a shard list
that misses a test, a test run twice, a shard result that is missing or empty, a test run that is
not in the list, an ignored test that is not ignored and a new test that appears in exactly one
shard. `scripts/test-ui-build-artifact.sh` covers the size and digest check, and
`scripts/test-ui-checks-workflow.sh` pins the workflow's shape (name, matrix equals the shard
count, pinned actions, `contents: read`, no secret, no `pull_request_target`, one compile, no cache
save of the build output).

**The build output travels as an artifact, never in the Actions cache** (the caches are near
GitHub's limit). Two things make it usable on another machine. The test binaries hold absolute
paths (`env!("CARGO_BIN_EXE_*")`), and the image mounts the checkout at `/work` on every machine, so
they run where they were built. And the harness runs `cargo build` itself, so cargo must find the
build fresh: every tracked source file gets the same fixed old file time (`touch -d 2020-01-01`) in
the build job and in every job that unpacks it, and the archive keeps the build files' own times.
The image itself comes from the cache when there is a hit; on a miss the build job hands its
archive to the others as an artifact of the run, so four machines do not each build it.

**Running the click-throughs locally is unchanged:** `scripts/clickthrough.sh` and
`scripts/in-test-image.sh clickthrough` still run every `clickthrough*` binary in one go. To run one
shard by hand: `scripts/in-test-image.sh run scripts/ui-shard.sh list target/ui-shard/lists`, then
`scripts/in-test-image.sh run scripts/ui-shard.sh run target/ui-shard/lists/all.txt 3 1 target/ui-shard/results`.

**The image cache.** The built image is kept as a tar archive in `$RUNNER_TEMP/test-image-archive`
(outside `target/`, which cache actions clean) by `actions/cache`, keyed on the image's tag, the
hash of every file it is built from. A run with a cache hit prints `in-test-image: loading` and
skips the build. The repository's Actions caches are near GitHub's 10 GB limit and the archive is
about 1.3 GB, so a **pull request only restores** the cache: it is saved on a push to `main` or
`feat/audit-report-export`, or on a run started by hand (`workflow_dispatch`). A pull request
therefore has the build job build the image (once) until the integration branch has saved one. The build output
(`target/test-image`) is not cached.

**What stays outside the container, and why.** Only things outside the click-through harness:

| Piece | Why it is not in the container |
|---|---|
| Keychain (reading a stored provider key) | The macOS Keychain. Every click-through already runs with `CAMERATA_NO_KEYCHAIN=1`, so no test reads it. |
| launchd (installing the scheduler entry) | `launchctl` and the LaunchAgents folder. The scheduler click-through (`scheduler_entry.rs`) runs against a recording stand-in, so it runs in the container too. |
| Signing (`scripts/sign-dev.sh`, release signing) | `codesign` and a certificate in the login keychain. The script does nothing off macOS. |
| The `.dmg` | Built and notarized on the Mac. No test builds it. |
| How text looks under macOS's own rendering | The image checks that nothing changed, not how the app looks on a Mac. That stays with the visual reviewer, the owner's smoke pass and the smoke-week walk. |

No click-through test is skipped in the container: it compiles and runs the same test list as on a
Mac. If a test is ever excluded there, it must be named here with its reason.

---

## Test container (#1105, stories 1a and 1c)

The click-throughs and the visual check run in **one pinned container** so the same code draws the
same pixels on GitHub, on the owner's Mac and on any builder's machine. The image is
`ci/test-image/Dockerfile`, Linux arm64: it runs natively on an Apple silicon Mac (Docker or
Colima) and on GitHub's arm64 Linux runners (`ubuntu-24.04-arm`), and under emulation on x86
(slow; the click-throughs should pass there, the visual check there is unproven).

**What is pinned in it.**

| What | How |
|---|---|
| Base image | `ubuntu:24.04` by digest. `scripts/in-test-image.sh` refuses to build while the digest is a placeholder and prints the digest the tag resolves to, to review and pin. It is fetched from `mirror.gcr.io` (Google's Docker Hub mirror, same digest) because Docker Hub throttles GitHub's runners. |
| Packages | apt reads a dated snapshot of Ubuntu's archive (`APT_SNAPSHOT` in the Dockerfile), not the live archive, so a rebuild installs the same versions. apt retries a failed fetch. `APT_RETRIES` is 5 by default, which means five retries (six attempts), with apt's delay between them. `APT_HTTP_TIMEOUT_SECONDS` sets a timeout of 30. When the retries run out the build fails. It never falls back to another mirror. The list is `scripts/ci-apt-deps.sh`, the same one the CI jobs use, so it also installs the CJK and emoji fonts the page text can fall back to. |
| Browser | Chrome for Testing, the version the baselines were approved with (`baselines/CHROME_VERSION`). `scripts/ci-install-chrome.sh` checks the zip against a pinned SHA-256 and a pinned MD5 (Google's own recorded hash of the object) and checks that the binary reports the pinned version. Any difference fails the build and installs nothing. |
| Rust | The toolchain is pinned by **version only**: the channel in `rust-toolchain.toml`, with its components. rustup checks each component against that release's manifest, but the image holds no checksum of its own for it. `rustup-init` is pinned by a versioned URL and a SHA-256 (`RUSTUP_VERSION` and `RUSTUP_INIT_SHA256_AARCH64` in the Dockerfile). The CI job needs no Rust toolchain on the runner itself, so nothing outside the image is unpinned. |
| typst | `scripts/ci-install-typst.sh`, checked against a pinned SHA-256 (the export click-through reads a PDF). |
| Process tools | `procps` (`pgrep`, `pkill`) is listed in the package list so the image always has them (the pinned base happens to carry it already, but nothing here relies on that), and the click-through cleanup tests call them. `scripts/in-test-image.sh` fails by name if either is missing. |
| Locale, time zone | `LANG=LC_ALL=C.UTF-8`, `TZ=UTC`. |
| Window size, device scale | Fixed by the tests: 1440x1000, `--force-device-scale-factor=1`. |
| Marker | `CAMERATA_TEST_IMAGE` holds the image's version, the hash of every file it is built from. The runner script refuses to run in an image whose marker is not the version it asked for. |

`scripts/test-test-image-pins.sh` fails when one of these floats. The browser's own sandbox is off
inside the image only (`ci/test-image/chrome-in-image`): a container cannot make the user namespace
the sandbox needs without extra privileges, and the container is the sandbox.

**Running the stages locally.** Docker (or Colima) must be running.

```bash
scripts/in-test-image.sh clickthrough                  # every click-through, in the image
scripts/in-test-image.sh clickthrough the_owner_clicks # one test, by name filter
scripts/in-test-image.sh visual                        # the visual check, in the image
scripts/in-test-image.sh run bash                      # a shell in the image, repo mounted (-i, plus -t on a terminal)
```

The first run builds the image (several minutes) and tags it with the hash of its files, so it is
rebuilt only when one changes. The repository is mounted at `/work`, the container runs as your
user, and build output goes to `target/test-image`, never to the Mac's own `target/`. The first
build of the workspace in the image is a full build.

**What the visual check does today.** The committed baselines in
`crates/ui/tests/visual/baselines/` are still macOS Chrome renders, so `scripts/visual-check.sh`
inside the image stops at "platform differs" and `scripts/visual-approve.sh` still works outside
the image. Both change with story 1b (bundled fonts, and re-approving all 198 baselines in the
image, with the visual reviewer's per-image verdicts), which is also when `visual-approve.sh`
starts refusing to run outside the image. Until then the CI job runs `scripts/ci-visual-linux.sh`
in the image, **report only**: it approves a baseline set of its own into
`target/test-image/visual-linux-baselines` (through `CAMERATA_VISUAL_BASELINES`), then checks a
second render against it, and uploads the set as the `visual-linux-baselines` artifact and the
actual and diff images as `visual-diff`. A green result shows only that the capture is stable from
one render to the next; it cannot show that a screen changed, because the baselines come from the
same commit. The committed macOS set is never read or rewritten by that step.

**The CI job** is `.github/workflows/ui-checks.yml`. It runs for pull requests into
`feat/audit-report-export` and `main` that can change a screen (its `paths` list) and in full after
each merge to either. It is **not a required
check** and `govern` in `ci.yml` does not wait for it (owner, 2026-12-14); the click-throughs
become blocking only after about three green gates, a later owner call. It builds or loads the
image, builds the server, the
liveview binary and the test binaries inside it, runs `scripts/clickthrough.sh --no-fail-fast`
there (**a red click-through fails the job**; a click-through that fails only in the container
gets a fix or an issue of its own, never a skip or a looser wait) and then the report-only visual
check.

**The image cache.** The built image is kept as a tar archive in `$RUNNER_TEMP/test-image-archive`
(outside `target/`, which cache actions clean) by `actions/cache`, keyed on the image's tag, the
hash of every file it is built from. A run with a cache hit prints `in-test-image: loading` and
skips the build. The repository's Actions caches are near GitHub's 10 GB limit and the archive is
about 1.3 GB, so a **pull request only restores** the cache: it is saved on a push to `main` or
`feat/audit-report-export`, or on a run started by hand (`workflow_dispatch`). A pull request
therefore has the build job build the image (once) until the integration branch has saved one. The build output
(`target/test-image`) is not cached.

**What stays outside the container, and why.** Only things outside the click-through harness:

| Piece | Why it is not in the container |
|---|---|
| Keychain (reading a stored provider key) | The macOS Keychain. Every click-through already runs with `CAMERATA_NO_KEYCHAIN=1`, so no test reads it. |
| launchd (installing the scheduler entry) | `launchctl` and the LaunchAgents folder. The scheduler click-through (`scheduler_entry.rs`) runs against a recording stand-in, so it runs in the container too. |
| Signing (`scripts/sign-dev.sh`, release signing) | `codesign` and a certificate in the login keychain. The script does nothing off macOS. |
| The `.dmg` | Built and notarized on the Mac. No test builds it. |
| How text looks under macOS's own rendering | The image checks that nothing changed, not how the app looks on a Mac. That stays with the visual reviewer, the owner's smoke pass and the smoke-week walk. |

No click-through test is skipped in the container: it compiles and runs the same test list as on a
Mac. If a test is ever excluded there, it must be named here with its reason.

---

## A test that fails once in a while

Find out which of the two it is: the app has a race a person can meet (fix the app), or the test
waits for the wrong sign (fix the test). A longer limit or a retry hides both. To see it again, run
the test many times beside other work, set `CAMERATA_CLICK_CPU_SLOWDOWN=6` for a click-through, or
delay the answer it depends on. What the ones found so far had in common:

- **A port that was let go.** The system gives a free port to whoever asks next. Take one with
  `camerata_test_env::net::OwnAddress`, which holds it as long as the test runs.
- **Proxy variables of the whole test program.** Tests beside this one ask their own server on this
  machine. `camerata_test_env::net::no_way_out` sets them and leaves this machine out.
- **A clock that is read before the page's first turn.** On a busy machine the time is over before
  the page did anything. Let the page work with `click_harness::PageTurns` or `Mounted::pump`.
- **A sign that is there already, or comes a step early.** The place of a row is also in the table,
  not only in the pane, and a count can change one redraw before the rows do. Wait for the thing
  the test goes on with.
- **A scroll by script is not a person's.** After "Continue where you left off" the app keeps the
  page at the table until the wheel, a key or the pointer is used, and takes a scroll by script
  back. `T.bring(element)` scrolls as a person does; every press uses it.
- **A press right after a jump.** A row that a jump or a door has brought is not decided in its
  first `HANDED_OVER_MS`. A test waits for that moment to pass: `stack.look_at_the_next_row()` in a
  click-through, `pump(HANDED_OVER_MS + 50)` in a click test. To find the ones that pass by luck,
  run once with the constant five times as large.
- **An old screen that is whole in itself.** After a resume the page still shows the last report and
  its table, all rows read. Wait until the screen agrees with what the server has now.
- **A gap between two changes of the server.** The app asks again at once after an unanswered
  write. `Stack::lose_answer` takes the server away in the same moment.
- **A page that is frozen.** A page script must not call `dioxus.recv()`: in the liveview build a
  message that comes more than 50 ms after the call freezes the page for good. Write what the
  script needs into it. A frozen page shows as a renderer at 100 % CPU, and as "the page never
  answered" in the test.
- **A wall time.** Count the work, or compare with a smaller size measured in the same run.

As root, or with `GIT_CONFIG_COUNT` set, the tests of a write or a removal that is refused and of a
clean git environment fail every time: root is refused nothing. Run them as an ordinary user.

## What to test, in ROI order

1. Extract + unit-test pure logic (the default; most bugs live here).
2. Tier-1 render tests for the components most prone to "shape" regressions (the chat panel's model
   selector, the settings editors, the review panel).
3. Tier-2 wiremock tests for the network helpers whose request contract matters.
4. Tier-3 click tests for every control a feature adds.
5. One Tier-4 click-through per whole flow the owner walks.

---

## Current coverage (as of the exhaustive sweep)

The `camerata-ui` suite is **~550 tests** (`cargo test -p camerata-ui`), built out file-by-file so the
crate's own tests exemplify the quality bar Camerata enforces elsewhere:

- **Tier 2 — network helpers: effectively exhaustive.** Nearly every `reqwest` helper that talks to
  the BFF was converted to `crate::bff_base()` and given a wiremock test asserting its exact request
  contract (method + path, `body_json` + `.expect(1)` on every mutation, and the parsed return value).
- **Tier 1 — render tests: every cleanly-renderable component.** Prop-only and single-context
  (toast-provider) components are render-tested for static structure. Chorale-backed tables
  (`CamerataTable`) **do** render under SSR when given synchronous prop rows, so the table family is
  covered for real (column headers + rows + chrome).
- **Pure-logic tests** for the extractable bits (model-group building, schedule parse/format, column
  value-extractor closures, diff summaries, sentinels) — the highest-ROI layer.

**Documented skips** (recorded in-file with reasons, not silently dropped): components whose isolated
SSR render is only a loading/empty shell because their content comes from `use_resource` async fetches
or 5+ contexts — e.g. `ChatBubble`, the Governed-Development phase views, `ProposedRulesTable`,
`RuleDetailModal`, and the model/tier/step/L3 editors. A render test there would assert a fallback
branch only (theater); their *display logic* is instead covered by the pure-logic extractor/diff
tests. Also skipped: the native `rfd` save-dialog helpers (no BFF seam, can't run headless).

When you add a UI feature, extend the matching tier here rather than leaving the new surface untested.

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
job, in the test container, see "Test container" below). Each
test seeds a fresh data folder with `camerata seed-review`, starts a server on it, starts the
liveview build of the app in front of it (`camerata-ui liveview`: the real components, served to a
browser on 127.0.0.1) and a headless Google Chrome on the page, then clicks and types like a person
and reads what the screen and the server's own files say. A request-logging proxy sits between the
liveview build and the server, so a test can assert the requests a click sent. A missing Chrome
fails the test; it never skips. A test that could reach a model ends with `assert_no_model_calls`.

Two mounts:

- **The review lanes** (`Stack::open(seed)`): `camerata-ui liveview --project <id>` serves the review
  shell of one project and nothing else (`liveview_serves_only_the_review_lanes`), against
  `camerata-server` as a process.
- **The whole app** (`Stack::open_app(seed)`, #757): `camerata-ui liveview --app` serves the desktop
  window's own content (`AppShell`): the Projects home, the real `CockpitNav` with every in-project
  tab, the Inspection setup and its live run, the results and the review shell, Settings. Only the
  desktop's launch side effects are left out. The server is the real router in the test's own
  process, built from `AppState::from_data_dir`, with a middleware that puts the zero-token seams in
  scope around every request: when a test clicks **Start inspection**, the job runs on the recorded
  judgments of the zero-token rehearsal (#568, the shared kit in `crates/cli/tests/rehearsal`). The
  finder's turns go to the real API transport over the rehearsal's scripted wire, every other pass
  to its scripted model behind a fake Message Batches API. The scripted replies never reach the
  usage meter, and the developer's provider keys are taken out of the environment. Every
  Anthropic, OpenRouter and OpenAI URL goes to the test rig's dead local address (#887, #914) and
  every other provider client to the harness's own proxy (`Refusals`); each refuses every request
  and keeps what it asked for: a call that went around the seams never succeeds, so the meter alone
  could not show it. In a whole-app stack `assert_no_model_calls` therefore also fails when a model provider
  (Anthropic, OpenRouter, OpenAI) was asked anything after the stack opened (saving a provider key
  in the seed makes the app read that provider's model list, which is listed but allowed).
  `full_app.rs` is the smoke test: open Projects, open the seeded project, click every nav tab,
  start an inspection and land on Review.

**Settling.** A screen draws before its first reads return, so a test that clicks or marks the
request log right after a screen opens can race those reads (#747). `Stack::open`,
`Stack::open_project` and `Stack::open_screen` return only once the screen has settled: every boot
read the screen names has landed, nothing is in flight at the proxy, no loading marker is on the
page and the log stayed still for three polls. The app's timed reads (`BACKGROUND_POLLS`: the usage
meter, the health and notification watchers) are logged but never waited on.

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
was meant. To see a test hold on a loaded machine, run it with `CAMERATA_CLICK_CPU_SLOWDOWN=6`:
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
save or copy is waited on through the platform's call log (`Stack::wait_for_platform_call`). A loop
that fails on a refusal while it waits for a save reads only error toasts (`.toast.error`),
never every toast (#1230): the boot warning or an info toast from an earlier step can still be up,
and the success toast shows as soon as the save is done. Never
widen `PATIENCE` to get a test through: a wait that runs out is a bug to find. A wait whose page
text cannot say why it ran out (a run that may be live, failed or never started) can carry a
failure report: `Stack::wait_for_reporting` takes a closure that runs once, only on the failing
path, and its text is appended to the panic (`clickthrough_det_only_no_key.rs` prints the server's
run statuses this way).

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

**Nothing is left running.** Every process a stack starts (the server when it is a process, the
liveview build, Chrome) is killed by the stack's drop, which also runs on a panic. A watchdog shell in
its own process group kills them if the test process itself is killed before its drop can run (a
stopped gate, a runner's timeout, Ctrl-C), so no headless Chrome outlives its test (#775). The visual
gate's screenshot Chromes (`scripts/visual-check.sh`, one per worker for its whole share) are watched
by the same watchdog (`crates/ui/tests/common/watchdog.rs`). Each of their screenshots runs in a
browser context of its own, disposed of after it even when the shot fails, so no page sees the
storage, history or cache an earlier one left (`crates/ui/tests/visual/capture.rs`).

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

**The CI job** is `.github/workflows/ui-checks.yml`. It runs for every pull request into
`feat/audit-report-export` and `main` and after each merge to either. It is **not a required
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
therefore builds the image itself until the integration branch has saved one. The build output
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

**The CI job** is `.github/workflows/ui-checks.yml`. It runs for every pull request into
`feat/audit-report-export` and `main` and after each merge to either. It is **not a required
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
therefore builds the image itself until the integration branch has saved one. The build output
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
| Base image | `ubuntu:24.04` by digest. `scripts/in-test-image.sh` refuses to build while the digest is a placeholder and prints the digest the tag resolves to, to review and pin. |
| Packages | apt reads a dated snapshot of Ubuntu's archive (`APT_SNAPSHOT` in the Dockerfile), not the live archive, so a rebuild installs the same versions. The list is `scripts/ci-apt-deps.sh`, the same one the CI jobs use, so it also installs the CJK and emoji fonts the page text can fall back to. |
| Browser | Chrome for Testing, the version the baselines were approved with (`baselines/CHROME_VERSION`). `scripts/ci-install-chrome.sh` checks the zip against a pinned SHA-256 and a pinned MD5 (Google's own recorded hash of the object) and checks that the binary reports the pinned version. Any difference fails the build and installs nothing. |
| Rust | The toolchain is pinned by **version only**: the channel in `rust-toolchain.toml`, with its components. rustup checks each component against that release's manifest, but the image holds no checksum of its own for it. `rustup-init` is pinned by a versioned URL and a SHA-256 (`RUSTUP_VERSION` and `RUSTUP_INIT_SHA256_AARCH64` in the Dockerfile). The CI job needs no Rust toolchain on the runner itself, so nothing outside the image is unpinned. |
| typst | `scripts/ci-install-typst.sh`, checked against a pinned SHA-256 (the export click-through reads a PDF). |
| Fonts | The two families the UI bundles: **Inter** (text) and **JetBrains Mono** (every monospace rule), the very files the PDF report ships (`crates/server/templates/fonts/`, SIL OFL 1.1, unmodified). The app serves them to the page itself (`crates/ui/src/fonts.rs`: inline in the desktop window, `/__fonts/<file>` in the liveview build, a `fonts/` folder beside the gallery pages), so a screenshot loads nothing from the network and no rule falls back to a system face (`ui-monospace`, `SFMono-Regular` and `Menlo` are gone from the CSS). The image also installs the same files system wide, with `ci/test-image/fonts.conf` making them the defaults for `sans-serif`, `system-ui`, `serif` and `monospace` and fixing grayscale anti-aliasing and light hinting, so a glyph the bundled faces lack falls back the same way everywhere. `scripts/check-image-fonts.sh` checks all of it inside the image (CI runs it). |
| Process tools | `procps` (`pgrep`, `pkill`) is listed in the package list so the image always has them (the pinned base happens to carry it already, but nothing here relies on that), and the click-through cleanup tests call them. `scripts/in-test-image.sh` fails by name if either is missing. |
| Locale, time zone | `LANG=LC_ALL=C.UTF-8`, `TZ=UTC`. `scripts/check-image-fonts.sh` checks both, and the marker, inside the image. |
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

**Where the baselines come from.** The committed baselines in `crates/ui/tests/visual/baselines/`
are the **image's own renders** (Chrome for Testing on Linux arm64 with the bundled fonts); the
`CHROME_VERSION` file there records the Chrome version and `linux-aarch64`. `scripts/visual-check.sh`
compares against them, and a run inside the image (`scripts/in-test-image.sh visual`) is the only
one that is a gate result. **Approval runs only in the image**: `scripts/visual-approve.sh`
checks the image's marker (`CAMERATA_TEST_IMAGE`) first and, without it, refuses with the command
to use and starts nothing (the `visual_approve` test refuses the same way when run through
`cargo` directly). The file `crates/ui/tests/visual/BASELINE_SOURCE` (a comment line and the one line `test-image`) says so for the release gate, which reads it to run the visual check inside the image and never natively; `visual-approve.sh` keeps it, and `scripts/test-visual-scripts.sh` checks it. Outside the image `visual-check.sh` still runs, with its own exit status, and
ends with "debugging aid, not a gate result". `scripts/test-visual-scripts.sh` tests both.

```bash
scripts/in-test-image.sh run scripts/visual-approve.sh                    # re-approve every changed state
scripts/in-test-image.sh run scripts/visual-approve.sh tree/markers       # only these states, both widths
```

A builder without Docker approves on GitHub: start the UI checks workflow by hand on the branch
with **approve_baselines** set (`gh workflow run ui-checks.yml --ref <branch> -f approve_baselines=true`).
That runs the `approve-baselines` job (and no checks), which approves inside the image and uploads
`crates/ui/tests/visual/baselines/` as the `visual-baselines-approved` artifact; `gh run download`
it into the repository, look at every changed image, and commit them. After a reviewed change the
approved set shows exactly the files whose pixels changed.

**Re-approving everything (#1105, story 1b).** Moving the baselines from the Mac to the image, and
bundling the fonts, changed every pixel, so all of them were re-approved once from the image. Any
open pull request that has baselines of its own merges the integration branch and re-approves from
the image; a baseline it did not approve in the image is rejected by the visual check's platform
check. The reviewer's verdict per image is still part of every approval.

**The CI job** is `.github/workflows/ui-checks.yml`. It runs for every pull request into
`feat/audit-report-export` and `main` and after each merge to either. It is **not a required
check** and `govern` in `ci.yml` does not wait for it (owner, 2026-12-14); the click-throughs
become blocking only after about three green gates, a later owner call. It builds or loads the
image, builds the server, the
liveview binary and the test binaries inside it, runs `scripts/clickthrough.sh --no-fail-fast`
there (**a red click-through fails the job**; a click-through that fails only in the container
gets a fix or an issue of its own, never a skip or a looser wait) and then the visual check
against the committed baselines (a difference fails the job).

**The image cache.** The built image is kept as a tar archive in `$RUNNER_TEMP/test-image-archive`
(outside `target/`, which cache actions clean) by `actions/cache`, keyed on the image's tag, the
hash of every file it is built from. A run with a cache hit prints `in-test-image: loading` and
skips the build. The repository's Actions caches are near GitHub's 10 GB limit and the archive is
about 1.3 GB, so a **pull request only restores** the cache: it is saved on a push to `main` or
`feat/audit-report-export`, or on a run started by hand (`workflow_dispatch`). A pull request
therefore builds the image itself until the integration branch has saved one. The build output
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

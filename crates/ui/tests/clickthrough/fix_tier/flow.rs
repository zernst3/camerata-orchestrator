//! #789: the whole Fix tier, clicked through by the owner in one test, on the whole-app harness
//! (#757): the real app in Chrome against the real server in this process, on the made-up sample
//! `acme-shop-planted` ([`Seed::ShopPlanted`](super::support::Seed)).
//!
//! The walk is section 2 of the Fix tier flow on #247, steps 1 to 11, in order: Start Fix
//! engagement, Readiness (set the budget, turn client tests on, run the baseline), Confirm scope,
//! Run, answer the Owner queue, Re-check now, Approve, a restart, choose delivery, Deliver
//! approved, Refresh pull requests, Export fix record and Close engagement. After Close, Run is
//! refused and the record lists every finding once. The owner clicks every decision; each step
//! asserts what the click sent to the server and what the screen then says. The texts are the
//! flow's own (section 2 and the per-story flows of section 3 on #247).
//!
//! Only the model provider and the code host are stubbed, both from the stub script
//! (`script.rs`); the container runner uses its double when the machine has no container tool.
//!
//! # It fails closed
//!
//! A step that cannot be clicked through today is a gap, and the walk stops there with a
//! sentence naming the step, what was missing and the issue that builds it. It never skips a
//! step. Three kinds of gap:
//!
//! - **The app's**: a control or a text of the flow is not on the screen ([`Walk::gate`]). Each
//!   [`Step`] names the stories that build it.
//! - **The harness's doubles**: a double the step needs is not in the harness yet ([`require`]).
//!   [`HARNESS`] says which are; each one's issue flips its flag when it lands.
//! - **A check no flag can pass**: the restart ([`restart_app`], #974), the either-order merge of
//!   what the app pushed ([`pushed_pull_requests_merge_either_order`], #971) and the Fix package
//!   the inspection becomes ([`the_fix_package_is_the_samples`], #399). Each is a function that
//!   stops the walk until its issue writes its body, so no step is ever a comment.
//!
//! Controls are found by the flow's own labels, matched exactly ([`Walk::click`]): **Confirm**
//! never presses **Confirm scope**. A label may carry a count in brackets (**Owner queue (2)**).
//! A row's state is checked in the row that names its Family ([`Walk::gate_row`]).
//!
//! # A ratchet, never a red gate
//!
//! The walk is `#[should_panic]` on the step it stops at today, so the Mac gate's click-through
//! step stays green while the Fix tier lands. It fails when it stops earlier (a regression, or a
//! broken seed: the panic differs) and when it gets further (no panic, or another step's). Each
//! Fix story that makes a step clickable moves the expected step forward in the same change; the
//! last one removes the attribute. On the base this was written on, nothing of the Fix tier's
//! screens had landed, so the walk stops at step 1.

use std::collections::BTreeMap;
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::script::{PullRequestEnd, Script};
use super::seed::shop_project;
use super::shop_planted::{self, PROJECT, REPOSITORIES};
use super::support::{get_json, js_str, Screen, Seed, Stack, INSPECTION};

/// How long a step waits for what the flow says it shows: the harness's own patience with a page.
const STEP_PATIENCE: Duration = Duration::from_secs(30);

/// The engagement budget the owner types at step 2.
const BUDGET: &str = "50";

/// Where the shop project lands when it is opened: its Inspection tab, on the results of the
/// sealed inspection (the seed saved them as the project's onboarding draft).
const LANDING: Screen = INSPECTION;

// ── The steps and who builds them ─────────────────────────────────────────────────────────

/// One step of section 2 and the stories that make it clickable.
#[derive(Debug, Clone, Copy)]
struct Step {
    n: &'static str,
    name: &'static str,
    built_by: &'static str,
}

const START: Step = Step {
    n: "1",
    name: "Start",
    built_by: "#396 (Start a Fix engagement) and #667 (the Console)",
};
const READY: Step = Step {
    n: "2",
    name: "Get ready",
    built_by: "#397 (the Readiness view), #673 (the engagement budget row), #671 part c (the \
               container row) and #398 (the test baseline)",
};
const SCOPE: Step = Step {
    n: "3",
    name: "Confirm scope",
    built_by: "#399 (the Fixes view), #672 (scope by chat) and #668 (Families)",
};
const RUN: Step = Step {
    n: "4",
    name: "Run",
    built_by: "#401 (Run a Family) and #667 (the Agents view)",
};
const ANSWER: Step = Step {
    n: "5",
    name: "Answer what comes up",
    built_by: "#403 (the Owner queue) and #405 (a changed test)",
};
const EVIDENCE: Step = Step {
    n: "6",
    name: "Evidence",
    built_by: "#405 (Tests) and #406 (Re-check now, on #422)",
};
const APPROVE: Step = Step {
    n: "7",
    name: "Approve",
    built_by: "#407 (Owner approval)",
};
const RESTART: Step = Step {
    n: "7a",
    name: "Restart after Approve",
    built_by: "#396 to #407 (each keeps its records on the server)",
};
const DELIVERY_SETUP: Step = Step {
    n: "8",
    name: "Set up delivery",
    built_by: "#409 (Delivery mode) and #408 (Access)",
};
const DELIVER: Step = Step {
    n: "9",
    name: "Deliver",
    built_by: "#409 (the delivery preview), #410 (Preview text), #669 (the pair check), #670 \
               (joining a pair) and #408 (the guarded push)",
};
const REFRESH: Step = Step {
    n: "10",
    name: "Record the client's merge",
    built_by: "#411 (Refresh pull requests)",
};
const CLOSE: Step = Step {
    n: "11",
    name: "Export and close",
    built_by: "#413 (Export fix record) and #414 (Close engagement)",
};

/// The doubles of the whole-app harness the walk needs beyond the recorded judgments. Each issue
/// sets its flag to `true` in the change that builds the double, and wires it in.
struct Harness {
    /// #972: the container runner's double when the machine has no container tool.
    container_double: bool,
    /// #973: the builder and reviewer runs of a Family answered by the stub script.
    scripted_fix_runs: bool,
    /// #971: the code host double (fork, push, pull requests and their state), for steps 8 to
    /// 10. The either-order merge at step 9 is [`pushed_pull_requests_merge_either_order`].
    code_host_double: bool,
}

const HARNESS: Harness = Harness {
    container_double: false,
    scripted_fix_runs: false,
    code_host_double: false,
};

/// Stop the walk at `step` unless the harness has the double it needs.
fn require(step: Step, has: bool, issue: &str, what: &str) {
    if !has {
        missing(step, issue, what);
    }
}

/// Stop the walk at `step`: the harness has no `what` yet, and `issue` builds it.
fn missing(step: Step, issue: &str, what: &str) {
    panic!(
        "The Fix tier walk stopped at step {} ({}): the click-through harness has no {what} yet \
         ({issue}). The walk never skips a step.",
        step.n, step.name
    );
}

// ── The checks no flag can pass ──────────────────────────────────────────────────────────

/// Step 7a: stop the app and its server and start them again on the same data folder, then
/// reopen the shop's project. #974 writes this body; until then the walk stops here.
fn restart_app(_stack: &Stack) {
    missing(RESTART, "#974", "restart of the whole app");
}

/// Step 9: in the code host double's repositories, merge the pull requests the app pushed in
/// each order and check the other still merges cleanly (the joined pair above all). #971 writes
/// this body; until then the walk stops here. The script's own branches are checked by
/// `every_delivered_pull_request_merges_cleanly_whichever_is_merged_first`, not what the app
/// pushed.
fn pushed_pull_requests_merge_either_order(_stack: &Stack, _script: &Script) {
    missing(
        DELIVER,
        "#971",
        "merge of the pushed pull requests in either order",
    );
}

/// Step 3: the Fix package the app shows is the sample's, Fix 1 to Fix 7 in its order. How a
/// sealed inspection's findings become the client's Fix package is not decided yet (#399 says
/// the package to units mapping needs a decision before build), and the seed's inspection, with
/// no model, finds only Fix 1's planted problem ([`shop_planted::Fix::found_by`]). #399 writes
/// this body, and the seed if the package needs one; until then the walk stops here.
fn the_fix_package_is_the_samples(_stack: &Stack, _shop_id: &str) {
    panic!(
        "The Fix tier walk stopped at step {} ({}): how a sealed inspection's findings become the \
         client's Fix package is not decided yet (#399), so the walk cannot know the app's package \
         is the sample's {} Fixes. The walk never skips a step.",
        SCOPE.n,
        SCOPE.name,
        shop_planted::PACKAGE.len()
    );
}

// ── The walk's own moves ──────────────────────────────────────────────────────────────────

/// The walk's page helpers, installed with every expression it runs (a page load drops them).
///
/// - `labelled(sel, label)`: the first `sel` whose text is exactly `label`, or `label` and a count
///   in brackets, with runs of white space read as one space;
/// - `inRow(row, label)`: that control inside the first table row whose text holds `row`;
/// - `rowShows(row, text)`: a table row holds both texts;
/// - `target(find)`: tag what `find` returns with `data-walk-target` and keep the tag on it while
///   the app re-draws (it can re-draw the control between the tag and the press);
/// - `untarget()`: drop the tag.
const WALK_JS: &str = r#"(window.FT = window.FT || {
  norm: (e) => (e.textContent || '').replace(/\s+/g, ' ').trim(),
  isLabelled: (e, label) => {
    const t = window.FT.norm(e);
    return t === label ||
      (t.startsWith(label + ' (') && /^\(\d+\)$/.test(t.slice(label.length + 1)));
  },
  labelled: (sel, label) =>
    T.all(sel).find((e) => window.FT.isLabelled(e, label)) || null,
  inRow: (row, label) => {
    for (const r of T.all('tr')) {
      if (!(r.textContent || '').includes(row)) continue;
      const b = [...r.querySelectorAll('button')].find((e) => window.FT.isLabelled(e, label));
      if (b) return b;
    }
    return null;
  },
  rowShows: (row, text) => T.all('tr').some((r) =>
    (r.textContent || '').includes(row) && (r.textContent || '').includes(text)),
  target: (find) => {
    const FT = window.FT;
    if (FT.obs) FT.obs.disconnect();
    const tag = () => {
      const now = find();
      document.querySelectorAll('[data-walk-target]').forEach((e) => {
        if (e !== now) e.removeAttribute('data-walk-target');
      });
      if (now && !now.hasAttribute('data-walk-target')) now.setAttribute('data-walk-target', '');
    };
    tag();
    FT.obs = new MutationObserver(tag);
    FT.obs.observe(document.body, { subtree: true, childList: true, characterData: true });
    return !!find();
  },
  untarget: () => {
    const FT = window.FT;
    if (FT.obs) { FT.obs.disconnect(); FT.obs = null; }
    document.querySelectorAll('[data-walk-target]').forEach((e) => e.removeAttribute('data-walk-target'));
    return true;
  },
}, true)"#;

/// `expr` with the walk's helpers installed first.
fn with_helpers(expr: &str) -> String {
    format!("{WALK_JS} && ({expr})")
}

/// The control labelled `label` among `selector`, as a JS expression.
fn labelled(selector: &str, label: &str) -> String {
    format!("FT.labelled({}, {})", js_str(selector), js_str(label))
}

/// The button labelled `label` in the first row holding `row` that has one, as a JS expression.
fn in_row(row: &str, label: &str) -> String {
    format!("FT.inRow({}, {})", js_str(row), js_str(label))
}

struct Walk<'a> {
    stack: &'a Stack,
}

impl Walk<'_> {
    /// Wait for `text` in an element matching `selector`, as the flow says this step shows it. If
    /// it never shows, the walk stops here, naming the step, what was missing and the stories
    /// that build it.
    fn gate(&self, step: Step, selector: &str, text: &str) {
        let expr = format!("T.has({}, {})", js_str(selector), js_str(text));
        self.gate_on(
            step,
            &expr,
            &format!("{text:?} is not on the screen ({selector})"),
        );
    }

    /// Wait for a `selector` labelled exactly `label` (see [`WALK_JS`]); else stop as [`Self::gate`].
    fn gate_exact(&self, step: Step, selector: &str, label: &str) {
        let expr = format!("!!{}", labelled(selector, label));
        self.gate_on(
            step,
            &expr,
            &format!("{label:?} is not on the screen ({selector})"),
        );
    }

    /// Wait for a table row holding both `row` (a Family's id, a repository) and `text` (its
    /// state); else stop as [`Self::gate`]. Two texts in two rows are not a row's state.
    fn gate_row(&self, step: Step, row: &str, text: &str) {
        self.gate(step, "tr", row);
        let expr = format!("FT.rowShows({}, {})", js_str(row), js_str(text));
        self.gate_on(
            step,
            &expr,
            &format!("the row {row:?} does not show {text:?}"),
        );
    }

    /// Wait for `expr`; if it never holds, stop the walk at `step` saying `missing`.
    fn gate_on(&self, step: Step, expr: &str, missing: &str) {
        let expr = with_helpers(expr);
        let start = Instant::now();
        while !self.stack.js_bool(&expr) {
            if start.elapsed() > STEP_PATIENCE {
                let page = self.stack.page_text();
                panic!(
                    "The Fix tier walk stopped at step {} ({}): {missing}. That step is not \
                     clickable yet: it is built by {}. The walk never skips a step.\nThe page \
                     said:\n{}",
                    step.n,
                    step.name,
                    step.built_by,
                    page.chars().take(2500).collect::<String>()
                );
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    /// Click the `selector` labelled exactly `label`, once the flow's gate shows it. For a
    /// control that opens a view or a dialog and writes nothing.
    fn click(&self, step: Step, selector: &str, label: &str) {
        self.gate_exact(step, selector, label);
        self.press_target(&labelled(selector, label));
    }

    /// Click the table row holding `row` (a Family's id): it opens that Family.
    fn click_row(&self, step: Step, row: &str) {
        self.gate(step, "tr", row);
        self.stack.click("tr", row);
    }

    /// Click the button labelled exactly `button` in the row holding `row`. For a control that
    /// opens a dialog and writes nothing (**Choose**).
    fn click_in_row(&self, step: Step, row: &str, button: &str) {
        self.gate_in_row(step, row, button);
        self.press_target(&in_row(row, button));
    }

    /// Click the control labelled exactly `label` that the flow says writes to the server, and
    /// return what the click sent: every request that is not a read, as `METHOD path`. A click
    /// that sends nothing stops the walk.
    fn press(&self, step: Step, selector: &str, label: &str) -> Vec<String> {
        self.gate_exact(step, selector, label);
        let mark = self.stack.mark();
        self.press_target(&labelled(selector, label));
        self.sent_since(step, mark, &format!("{label:?}"))
    }

    /// [`Self::press`] on the button labelled exactly `button` in the row holding `row`.
    fn press_in_row(&self, step: Step, row: &str, button: &str) -> Vec<String> {
        self.gate_in_row(step, row, button);
        let mark = self.stack.mark();
        self.press_target(&in_row(row, button));
        self.sent_since(step, mark, &format!("{button:?} on the row {row:?}"))
    }

    /// Wait for a row holding `row` with a button labelled exactly `button`.
    fn gate_in_row(&self, step: Step, row: &str, button: &str) {
        self.gate(step, "tr", row);
        let expr = format!("!!{}", in_row(row, button));
        self.gate_on(
            step,
            &expr,
            &format!("the row {row:?} has no {button:?} button"),
        );
    }

    /// A real click on what the JS expression `find` returns, through the harness's own click
    /// (which retries a node the app re-drew): the walk tags the element and keeps the tag on it.
    fn press_target(&self, find: &str) {
        self.stack
            .js(&with_helpers(&format!("FT.target(() => {find})")));
        self.stack.click("[data-walk-target]", "");
        self.stack.js(&with_helpers("FT.untarget()"));
    }

    /// The writes the app sent since `mark`, waiting for the first. None stops the walk.
    fn sent_since(&self, step: Step, mark: usize, what: &str) -> Vec<String> {
        let start = Instant::now();
        loop {
            let sent: Vec<String> = self
                .stack
                .requests_since(mark)
                .into_iter()
                .filter(|r| r.method != "GET")
                .map(|r| format!("{} {}", r.method, r.path()))
                .collect();
            if !sent.is_empty() {
                return sent;
            }
            assert!(
                start.elapsed() < STEP_PATIENCE,
                "The Fix tier walk stopped at step {} ({}): {what} sent nothing to the server. \
                 The server enforces every rule, so every decision is a request.",
                step.n,
                step.name
            );
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

// ── The walk ─────────────────────────────────────────────────────────────────────────────

/// The step the walk stops at today, as its panic reads. A Fix story that makes this step
/// clickable moves it to the next step's sentence in the same change; the story that makes the
/// last step clickable removes the `should_panic`.
#[test]
#[should_panic(
    expected = "The Fix tier walk stopped at step 1 (Start): \"Fix engagement\" is not on the screen"
)]
fn the_owner_clicks_the_fix_tier_from_a_sealed_inspection_to_a_closed_engagement() {
    let script = Script::shop_planted();
    let stack = Stack::open_app(Seed::ShopPlanted);
    let walk = Walk { stack: &stack };
    let (shop_id, findings) = open_the_sealed_results(&stack);

    // ── 1. Start ──
    // Where the Remediation work panel was, the Fix engagement panel shows one button.
    walk.gate(START, "body", "Fix engagement");
    let sent = walk.press(START, "button", "Start Fix engagement");
    assert_eq!(sent.len(), 1, "one start request: {sent:?}");
    walk.gate(START, ".cockpit-nav-tab.on", "Console");
    walk.gate(START, "button", "Readiness");

    // ── 2. Get ready ──
    walk.gate(READY, "body", "Engagement budget: not set");
    walk.gate(READY, "body", "Client tests: off");
    walk.click(READY, "button", "Set budget");
    walk.gate(READY, ".cockpit-nav-tab.on", "Settings");
    walk.gate(READY, "body", "Run limits");
    // Settings opens with the engagement budget row focused: type into it.
    stack.type_into(":focus", "", BUDGET);
    let sent = walk.press(READY, "[data-control='limits-save']", "Save limits");
    assert!(
        sent.iter()
            .any(|s| s.starts_with("POST ") && s.ends_with("/limits")),
        "Save limits sends the limits: {sent:?}"
    );
    walk.click(READY, ".cockpit-nav-tab", "Console");
    require(
        READY,
        HARNESS.container_double,
        "#972",
        "container runner double",
    );
    walk.press(READY, "button", "Turn on");
    walk.gate(READY, "body", "Container tool: found");
    for baseline in &script.baselines {
        walk.gate(READY, "tr", baseline.repository);
        walk.press_in_row(READY, baseline.repository, "Run baseline");
        walk.gate(READY, "tr", &baseline.row_text());
    }
    for row in ["Delivery mode", "Base branch", "Access"] {
        walk.gate(READY, "tr", row);
    }
    walk.gate(READY, "body", "Needed before delivery");
    walk.gate(READY, "body", "Ready to run fixes");

    // ── 3. Confirm scope ──
    walk.click(SCOPE, "button", "Fixes");
    the_fix_package_is_the_samples(&stack, &shop_id);
    for fix in shop_planted::PACKAGE {
        walk.gate(SCOPE, "tr", fix.id);
    }
    walk.gate(SCOPE, "tr", "Included (proposed)");
    // The owner tells the coordinator what the client wants.
    stack.type_into("textarea", "", shop_planted::SCOPE_MESSAGE);
    let sent = walk.press(SCOPE, "button", "Send");
    assert_eq!(sent.len(), 1, "one chat message: {sent:?}");
    walk.gate(SCOPE, "body", "Confirm scope: 1 change proposed");
    walk.click(SCOPE, "button", "Confirm scope");
    walk.gate(SCOPE, "body", shop_planted::EXCLUDED);
    walk.press(SCOPE, "button", "Confirm");
    walk.gate(SCOPE, "body", "Not requested");
    // The rest are grouped into Families, each with its branch and the files it may write.
    for family in &script.families {
        walk.gate(SCOPE, "tr", &family.id);
        for why in &family.why_joined {
            walk.gate(SCOPE, "body", why);
        }
    }

    // ── 4. Run ──
    require(
        RUN,
        HARNESS.scripted_fix_runs,
        "#973",
        "scripted Fix builder and reviewer runs",
    );
    let sent = walk.press(RUN, "button", "Run");
    assert!(!sent.is_empty(), "Run starts the Families: {sent:?}");
    walk.click(RUN, "button", "Agents");
    walk.gate(RUN, "tr", "Builder");
    walk.gate(RUN, "tr", "Reviewer");
    walk.click(RUN, "button", "Fixes");

    // ── 5. Answer what comes up ──
    walk.click(ANSWER, "button", "Owner queue");
    walk.gate(ANSWER, "tr", "Decide before it can be fixed");
    walk.press_in_row(ANSWER, shop_planted::NEEDS_DECISION, "Fix it");
    walk.gate(ANSWER, "tr", "A test was changed. Review it.");
    walk.gate(
        ANSWER,
        "tr",
        &script.family_of(shop_planted::CHANGES_A_TEST).id,
    );
    walk.click(ANSWER, "button", "View change");
    walk.gate(ANSWER, "body", "tests/test_auth.py");
    walk.press(ANSWER, "button", "Allow this test change");
    walk.gate_exact(ANSWER, "button", "Owner queue (0)");

    // ── 6. Evidence ──
    walk.click(EVIDENCE, "button", "Fixes");
    let batch = script.recheck_batch();
    let sent = walk.press(
        EVIDENCE,
        "button",
        &format!("Re-check now ({})", batch.len()),
    );
    assert_eq!(sent.len(), 1, "one batch request: {sent:?}");
    for fix in script.included() {
        walk.gate(EVIDENCE, "tr", fix);
    }
    walk.gate(EVIDENCE, "body", "Gone");

    // ── 7. Approve ──
    for delivery in &script.deliveries {
        walk.gate_row(APPROVE, &delivery.id, "Awaiting approval");
        walk.click_row(APPROVE, &delivery.id);
        walk.gate_exact(APPROVE, "button", "Open diff");
        let sent = walk.press(APPROVE, "button", "Approve");
        assert_eq!(sent.len(), 1, "one approval for {}: {sent:?}", delivery.id);
    }
    let approved = server_state(&stack, &shop_id);

    // ── A restart in the middle brings everything back ──
    restart_app(&stack);
    walk.gate(RESTART, ".cockpit-nav-tab", "Console");
    assert_eq!(
        server_state(&stack, &shop_id),
        approved,
        "the engagement, Families, evidence and approvals came back"
    );
    walk.click(RESTART, ".cockpit-nav-tab", "Console");
    for delivery in &script.deliveries {
        walk.gate(RESTART, "tr", &delivery.id);
    }

    // ── 8. Set up delivery ──
    require(
        DELIVERY_SETUP,
        HARNESS.code_host_double,
        "#971",
        "code host double",
    );
    walk.click(DELIVERY_SETUP, "button", "Readiness");
    for (row, choice) in [
        ("Delivery mode", "A pull request per Family"),
        ("Base branch", "main"),
        ("Access", "Fork under your account"),
    ] {
        // Choose opens the row's dialog; Save writes the choice.
        walk.click_in_row(DELIVERY_SETUP, row, "Choose");
        walk.click(DELIVERY_SETUP, "label", choice);
        walk.press(DELIVERY_SETUP, "button", "Save");
        walk.gate_row(DELIVERY_SETUP, row, choice);
    }

    // ── 9. Deliver ──
    let delivered = script.deliveries.len();
    walk.click(DELIVER, "button", "Fixes");
    walk.click(
        DELIVER,
        "button",
        &format!("Deliver approved ({delivered})"),
    );
    // The preview: each approved Family, the joined pair with its reason and the pair check.
    for delivery in &script.deliveries {
        walk.gate(DELIVER, "tr", &delivery.id);
        if let Some(partner) = &delivery.joined_with {
            assert_eq!(delivery.fixes, shop_planted::CONFLICTING_PAIR);
            walk.gate(DELIVER, "body", &format!("Joined with {partner}"));
            walk.gate(DELIVER, "body", shop_planted::PAIR_OVERLAP);
        }
    }
    walk.gate(DELIVER, "body", "Merges cleanly in either order");
    walk.click(DELIVER, "button", "Preview text");
    walk.gate(DELIVER, "body", shop_planted::fix("Fix 1").title);
    let sent = walk.press(DELIVER, "button", &format!("Deliver {delivered}"));
    assert_eq!(
        sent.len(),
        delivered,
        "one delivery request per Family: {sent:?}"
    );
    for delivery in &script.deliveries {
        walk.gate(DELIVER, "a", &delivery.url);
    }
    // Merging either delivered pull request first leaves the other clean.
    pushed_pull_requests_merge_either_order(&stack, &script);

    // ── 10. Record the client's merge ──
    let sent = walk.press(REFRESH, "button", "Refresh pull requests");
    assert_eq!(sent.len(), 1, "one refresh: {sent:?}");
    for delivery in &script.deliveries {
        let reads = match delivery.ends {
            PullRequestEnd::Merged => "Merged",
            PullRequestEnd::ClosedWithoutMerging => "Closed without merging",
        };
        walk.gate_row(REFRESH, &delivery.id, reads);
    }
    walk.click(REFRESH, "button", "Owner queue");
    walk.gate(REFRESH, "tr", "Pull request closed without merging");

    // ── 11. Export and close ──
    let calls_before = stack.platform_calls().len();
    let record = stack.data.path().join("fix-record.xlsx");
    stack.script_platform(&json!({ "saves": [record] }));
    walk.press(CLOSE, "button", "Export fix record");
    let save =
        stack.wait_for_platform_call("the fix record to be saved", calls_before, "save_file");
    assert_eq!(save["outcome"], "Saved", "{save}");
    walk.click(CLOSE, "button", "Close engagement");
    walk.gate(
        CLOSE,
        "body",
        "Close this Fix engagement? The record is frozen.",
    );
    walk.press(CLOSE, "button", "Close");
    walk.gate(CLOSE, "body", "Closed on ");
    walk.gate(CLOSE, "button", "Reopen");

    // After Close, Run is refused, and the record lists every finding once.
    walk.click(CLOSE, "button", "Fixes");
    walk.press(CLOSE, "button", "Run");
    walk.gate(CLOSE, "body", "This engagement is closed.");
    let rows = workbook_rows(&record);
    for finding in &findings {
        let listed = rows.iter().filter(|row| finding.is_on(row)).count();
        assert_eq!(listed, 1, "the record lists {finding:?} {listed} times");
    }

    stack.assert_no_model_calls();
}

/// The starting point: the shop's project, a client engagement with two repositories and one
/// sealed inspection, opened on its Inspection tab, where the results are. The shop's id and the
/// inspection's findings. This is today's app, so a wait that runs out here is a broken starting
/// point, not a gap.
fn open_the_sealed_results(stack: &Stack) -> (String, Vec<Finding>) {
    stack.wait_text(".pg-card-name", PROJECT);
    let shop = shop_project(&stack.server);
    assert_eq!(shop["client_engagement"], true, "{shop}");
    assert_eq!(shop["repos"], json!(REPOSITORIES), "{shop}");
    let shop_id = shop["id"].as_str().expect("an id").to_string();
    // The project has the results the seed saved, so the app asks to continue them.
    let before = stack.mark();
    stack.click_in(".pg-card", PROJECT, "[data-test='open-project']");
    stack.click(
        "[data-test='continue-onboarding']",
        "Continue where you left off",
    );
    stack.wait_for_screen(&LANDING);
    stack.settle(before, LANDING.boot_reads);
    let findings = sealed_findings(stack, &shop_id);
    // The seed checked each planted problem the deterministic checks find is in the report;
    // the results the app opened on hold them too.
    for fix in shop_planted::PACKAGE {
        if fix.found_by.is_some() {
            assert!(
                findings
                    .iter()
                    .any(|f| f.repo == fix.repository
                        && fix.finding_files.contains(&f.path.as_str())),
                "the open results hold no finding for {}'s planted problem: {findings:?}",
                fix.id
            );
        }
    }
    // The results of the sealed inspection are on the screen: their export panel shows.
    stack.wait_text(".export-heading .section-label", "Export product");
    (shop_id, findings)
}

// ── It fails closed ──

#[test]
#[should_panic(
    expected = "The Fix tier walk stopped at step 1 (Start): \"A control no story builds\" is not \
                on the screen (body). That step is not clickable yet: it is built by #396"
)]
fn a_step_that_is_not_built_stops_the_walk_naming_the_step_and_its_stories() {
    let stack = Stack::open_app(Seed::Base);
    Walk { stack: &stack }.gate(START, "body", "A control no story builds");
}

#[test]
#[should_panic(
    expected = "The Fix tier walk stopped at step 9 (Deliver): the click-through harness has no \
                code host double yet (#971)."
)]
fn a_double_the_harness_does_not_have_stops_the_walk_naming_its_issue() {
    // A double the harness has lets the walk on.
    require(DELIVER, true, "#971", "code host double");
    require(DELIVER, false, "#971", "code host double");
}

#[test]
#[should_panic(
    expected = "The Fix tier walk stopped at step 7a (Restart after Approve): the click-through \
                harness has no restart of the whole app yet (#974). The walk never skips a step."
)]
fn the_restart_stops_the_walk_until_its_issue_writes_it() {
    let stack = Stack::open_app(Seed::Base);
    restart_app(&stack);
}

#[test]
#[should_panic(
    expected = "The Fix tier walk stopped at step 9 (Deliver): the click-through harness has no \
                merge of the pushed pull requests in either order yet (#971). The walk never skips \
                a step."
)]
fn the_either_order_merge_stops_the_walk_until_its_issue_writes_it() {
    let stack = Stack::open_app(Seed::Base);
    pushed_pull_requests_merge_either_order(&stack, &Script::shop_planted());
}

#[test]
#[should_panic(
    expected = "The Fix tier walk stopped at step 3 (Confirm scope): how a sealed inspection's \
                findings become the client's Fix package is not decided yet (#399)"
)]
fn the_fix_package_stops_the_walk_until_its_issue_decides_it() {
    let stack = Stack::open_app(Seed::Base);
    the_fix_package_is_the_samples(&stack, "no project");
}

/// Open the sealed results with a row in the table's pane, for the pair the tests below need: the
/// status tab **Confirmed 3** comes before the pane's button **Confirmed**.
fn open_a_row_of_the_sealed_results(stack: &Stack) {
    open_the_sealed_results(stack);
    stack.js(
        "(() => { const s = document.querySelector('[data-control=\"review-order\"]'); \
         s.value = 'flat'; s.dispatchEvent(new Event('change', { bubbles: true })); })()",
    );
    stack.wait_for(
        "the flat table",
        "T.count('.review-table tr.chorale-group-header') === 0 && T.count('.review-table .site-row') > 0",
    );
    stack.click(".site-row .col-loc", "");
    stack.wait_text(".site-detail-actions .pane-dispose", "Confirmed");
}

/// What the first button holding "Confirmed" reads, its number as N.
const FIRST_OF_THE_PAIR: &str = "(T.find('button', 'Confirmed') || { textContent: '' })\
     .textContent.trim().replace(/[0-9,]+$/, 'N')";

/// Wait for the pair: the first button holding "Confirmed" is the status tab, not the button
/// **Confirmed** itself.
fn wait_for_the_pair(stack: &Stack, limit: Duration) {
    stack.wait_reads_within(
        "the tab \"Confirmed N\" ahead of the button \"Confirmed\"",
        FIRST_OF_THE_PAIR,
        "Confirmed N",
        limit,
    );
}

/// The pair is waited for while it is not drawn yet, and missed when it is really gone. The page
/// takes the status tab away: first for 60 of its own frames, then for good.
#[test]
fn the_pair_is_waited_for_when_it_draws_late_and_missed_when_it_is_gone() {
    let stack = Stack::open_app(Seed::ShopPlanted);
    open_a_row_of_the_sealed_results(&stack);
    wait_for_the_pair(&stack, STEP_PATIENCE);

    let drawn_late = "(() => { \
         const held = T.all('button').filter(e => e.textContent.includes('Confirmed')) \
           .map(e => { const gap = document.createComment(''); e.replaceWith(gap); return [gap, e]; }); \
         const at = T.frames() + 60; \
         (function back() { if (T.frames() < at) return requestAnimationFrame(back); \
           held.forEach(([gap, e]) => gap.replaceWith(e)); })(); \
         return T.find('button', 'Confirmed') ? 'drawn' : 'held back'; })()";
    assert_eq!(stack.js_string(drawn_late), "held back");
    wait_for_the_pair(&stack, STEP_PATIENCE);

    let filter = "T.find('button', 'Confirmed').remove()";
    stack.js(filter);
    // read at once: the script above took the tab away itself
    assert_ne!(
        stack.js_string(FIRST_OF_THE_PAIR),
        "Confirmed N",
        "the tab is gone"
    );
    let said = catch_unwind(AssertUnwindSafe(|| {
        wait_for_the_pair(&stack, Duration::from_secs(2));
    }))
    .expect_err("the pair is gone, so the wait for it must fail");
    let said = said.downcast_ref::<String>().expect("a message");
    assert!(
        said.contains("the tab \"Confirmed N\" ahead of the button \"Confirmed\"")
            && said.contains("not \"Confirmed N\""),
        "the failure names the pair and what it read: {said}"
    );
}

/// The walk presses the control named exactly, never a longer one holding its name. The one table
/// has such a pair: the status tab **Confirmed 3** comes before the button **Confirmed**, so a
/// match on "holds the text" takes the tab.
#[test]
fn the_walk_presses_the_control_named_exactly_never_a_longer_one_holding_its_name() {
    let stack = Stack::open_app(Seed::ShopPlanted);
    open_a_row_of_the_sealed_results(&stack);
    let walk = Walk { stack: &stack };
    wait_for_the_pair(&stack, STEP_PATIENCE);
    walk.gate_exact(START, "button", "Confirmed");
    let tagged = |find: &str| {
        let text = stack.js_string(&with_helpers(&format!(
            "FT.target(() => {find}) && \
             document.querySelector('[data-walk-target]').textContent.trim()"
        )));
        stack.js(&with_helpers("FT.untarget()"));
        text
    };
    assert_eq!(tagged(&labelled("button", "Confirmed")), "Confirmed");
    // A count in brackets may follow a label; any other text may not.
    for (text, label, is) in [
        ("Owner queue (2)", "Owner queue", true),
        ("  Owner\n queue  ", "Owner queue", true),
        ("Confirm scope", "Confirm", false),
        ("Close engagement", "Close", false),
        ("Approve without verification", "Approve", false),
        ("Owner queue (2) more", "Owner queue", false),
        ("Run (a)", "Run", false),
    ] {
        let expr = format!(
            "FT.isLabelled({{ textContent: {} }}, {})",
            js_str(text),
            js_str(label)
        );
        assert_eq!(
            stack.js_bool(&with_helpers(&expr)),
            is,
            "{text:?} is labelled {label:?}"
        );
    }
}

// ── What the server holds ────────────────────────────────────────────────────────────────

/// One finding of the sealed inspection, by what identifies it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Finding {
    repo: String,
    path: String,
    line: u64,
    rule_id: String,
}

impl Finding {
    /// Whether a row of the record is this finding.
    fn is_on(&self, row: &str) -> bool {
        row.contains(&self.repo)
            && row.contains(&self.path)
            && row.contains(&self.rule_id)
            && row.contains(&self.line.to_string())
    }
}

/// The findings of the shop's sealed inspection, as the results the Inspection tab opened on
/// hold them (the project's onboarding draft, read from the server while the shop is the open
/// project).
fn sealed_findings(stack: &Stack, shop_id: &str) -> Vec<Finding> {
    let active = get_json(&format!("{}/api/projects/active", stack.server));
    assert_eq!(
        active["id"], shop_id,
        "the shop is the open project: {active}"
    );
    let draft = get_json(&format!("{}/api/onboard/draft", stack.server));
    let audit = draft
        .get("audit")
        .or_else(|| draft.get("draft").and_then(|d| d.get("audit")))
        .cloned()
        .unwrap_or_else(|| panic!("the open results hold no inspection: {draft}"));
    audit["findings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|f| Finding {
            repo: f["repo"].as_str().unwrap_or_default().to_string(),
            path: f["path"].as_str().unwrap_or_default().to_string(),
            line: f["line"].as_u64().unwrap_or_default(),
            rule_id: f["rule_id"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

/// What the shop's project holds on the server: its record and its stores, to compare before and
/// after the restart.
fn server_state(stack: &Stack, shop_id: &str) -> Value {
    let project = get_json(&format!("{}/api/projects/{shop_id}", stack.server));
    json!({ "project": project, "stores": stack.data_fingerprint().keys().collect::<Vec<_>>() })
}

/// Each row of the first sheet of the workbook at `path`, its cells' text joined with `|`.
fn workbook_rows(path: &std::path::Path) -> Vec<String> {
    let file = std::fs::File::open(path)
        .unwrap_or_else(|e| panic!("the app saved no record at {}: {e}", path.display()));
    let mut zip = zip::ZipArchive::new(file).expect("the record is a workbook");
    let mut read = |name: &str| -> String {
        let mut text = String::new();
        if let Ok(mut entry) = zip.by_name(name) {
            entry.read_to_string(&mut text).expect("a readable part");
        }
        text
    };
    let shared: Vec<String> = tags(&read("xl/sharedStrings.xml"), "si")
        .iter()
        .map(|si| tags(si, "t").concat())
        .collect();
    let sheet = read("xl/worksheets/sheet1.xml");
    tags(&sheet, "row")
        .iter()
        .map(|row| {
            let mut cells = BTreeMap::new();
            for (i, cell) in tags_with_open(row, "c").iter().enumerate() {
                let (open, body) = cell;
                let value = tags(body, "v").concat();
                let text = if open.contains("t=\"s\"") {
                    value
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| shared.get(n).cloned())
                        .unwrap_or_default()
                } else if open.contains("t=\"inlineStr\"") {
                    tags(body, "t").concat()
                } else {
                    value
                };
                cells.insert(i, text);
            }
            cells.into_values().collect::<Vec<_>>().join("|")
        })
        .collect()
}

/// The bodies of every `<name ...>body</name>` in `xml`, in order.
fn tags(xml: &str, name: &str) -> Vec<String> {
    tags_with_open(xml, name)
        .into_iter()
        .map(|(_, body)| body)
        .collect()
}

/// The opening tag and body of every `<name ...>body</name>` in `xml`, in order. A self-closed
/// `<name .../>` has an empty body.
fn tags_with_open(xml: &str, name: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        // `<name` must be the whole tag name (`<c` is not `<cols`).
        if !after.starts_with([' ', '>', '/']) {
            rest = after;
            continue;
        }
        let Some(end) = after.find('>') else { break };
        let head = &after[..end];
        if head.ends_with('/') {
            out.push((head.to_string(), String::new()));
            rest = &after[end + 1..];
            continue;
        }
        let body_from = &after[end + 1..];
        let Some(stop) = body_from.find(&close) else {
            break;
        };
        out.push((head.to_string(), body_from[..stop].to_string()));
        rest = &body_from[stop + close.len()..];
    }
    out
}

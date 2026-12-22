//! The Inspection ready steps as an operator walks them (#1193): create a project, propose rules, read
//! the pre-flight, set the spend limit and run. Part of [`Stack`], in a file of its own so
//! `support.rs` holds the harness and not the app's steps.

use super::{js_str, Screen, Stack};
use serde_json::json;

#[allow(dead_code)]
impl Stack {
    /// Create a project from the Projects home as a person does (#1193, step A2): type `name` into
    /// the "project name" field, press **Create & open**, and wait for the screen it lands on
    /// (`landing`) to show and settle. The Projects home must be showing.
    pub fn create_project(&self, name: &str, landing: &Screen) {
        self.enter(".pg-create .addressee-input", name);
        let before = self.mark();
        self.click(".pg-create .btn-run", "Create & open");
        self.wait_for_screen(landing);
        self.settle(before, landing.boot_reads);
    }

    /// Open the review shell on the inspection that has just finished (the **Review** button of
    /// the finished run) and wait for its tree to draw (#1192).
    pub fn open_review(&self) {
        let before = self.mark();
        self.click("#review-open", "Review");
        self.wait_text(".triage-tab", "Tree");
        self.wait_for("the review tree", "T.count('.tree-node') > 0");
        self.settle(before, &["/review/tree"]);
    }

    /// Add the seeded repository and propose rules, as a person does (#1193): browse to the
    /// repository's folder (the folder dialog answers with the seed's clone) and press **Propose
    /// rules**. The Inspection screen must be showing. The "This run" block comes up with the
    /// proposed rules.
    pub fn propose_rules(&self) {
        self.script_platform(&json!({ "folders": [self.clone] }));
        self.click("[data-tour='repo-add']", "");
        self.wait_text(".onboard-repo-chip-name", "acme/portal");
        self.click(".onboard-cta", "Propose rules");
        self.wait_for(
            "the rules to be proposed",
            "T.has('[data-tour=\\'run-inspection\\']', 'Inspect code against selected rules')",
        );
    }

    /// Press **Inspect code against selected rules** and wait for the pre-flight to show its
    /// figures (#1193). The rules must be proposed ([`Self::propose_rules`]).
    pub fn press_inspect(&self) {
        self.click(
            "[data-tour='run-inspection']",
            "Inspect code against selected rules",
        );
        self.wait_for(
            "the pre-flight to show its figures",
            "T.has('#inspection-preflight .preflight-figures', 'Spend limit')",
        );
    }

    /// [`Self::propose_rules`], then [`Self::press_inspect`]: the Inspection screen walked to its
    /// pre-flight, up to but not including the Start press.
    pub fn open_preflight(&self) {
        self.propose_rules();
        self.press_inspect();
    }

    /// The pre-flight's figure lines, one per line of text (#1193).
    pub fn preflight_figures(&self) -> Vec<String> {
        self.js_string(
            "T.all('#inspection-preflight .preflight-figures li').map(e => e.textContent.trim()).join('\\n')",
        )
        .lines()
        .map(str::to_string)
        .collect()
    }

    /// The dollars on the pre-flight's figure line that holds `prefix` (`Suggested spend limit: $`).
    pub fn preflight_dollars(&self, prefix: &str) -> f64 {
        let line = self
            .preflight_figures()
            .into_iter()
            .find(|l| l.contains(prefix))
            .unwrap_or_else(|| panic!("no {prefix:?} line in the pre-flight"));
        line.split(prefix)
            .nth(1)
            .and_then(|rest| {
                rest.trim_start_matches('$')
                    .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
                    .next()
                    .map(|n| n.replace(',', ""))
            })
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("no dollar figure on {line:?}"))
    }

    /// Type `value` into the first field matching `selector`, replacing what it held, and wait
    /// until the page shows the field holding it: the key presses reach the page after the call
    /// returns, so a press or a read made at once would see a half-typed or empty field (#1193).
    /// A caller that needs the page to have acted on the value waits for that effect (a button
    /// switched on, a line shown), not for a pause.
    pub fn enter(&self, selector: &str, value: &str) {
        self.type_into(selector, "", value);
        self.wait_for(
            &format!("{selector} to hold {value:?}"),
            &format!(
                "document.querySelector({}).value === {}",
                js_str(selector),
                js_str(value)
            ),
        );
    }

    /// Clear the first field matching `selector` as a person does: focusing selects what it
    /// holds and Backspace removes it (typing nothing would send no key at all). Waits until the
    /// field is empty.
    pub fn clear_field(&self, selector: &str) {
        self.wait_for(
            &format!("{selector} to take focus"),
            &format!("T.focus({}, '')", js_str(selector)),
        );
        self.key("Backspace");
        self.wait_for(
            &format!("{selector} to be empty"),
            &format!("document.querySelector({}).value === ''", js_str(selector)),
        );
    }

    /// Set the Spend limit field of the "This run" block to `limit` (blank clears it), as a person
    /// types it (#1193). The pre-flight must be closed.
    pub fn set_spend_limit(&self, limit: &str) {
        if limit.is_empty() {
            self.clear_field("#inspection-spend-limit");
        } else {
            self.enter("#inspection-spend-limit", limit);
        }
    }

    /// Close the pre-flight (**Back**), set the Spend limit field to `limit` (blank clears it) and
    /// open the pre-flight again (#1193).
    pub fn inspect_with_limit(&self, limit: &str) {
        self.click("#preflight-back", "Back");
        self.wait_for(
            "the pre-flight to close",
            "!document.querySelector('#inspection-preflight')",
        );
        self.set_spend_limit(limit);
        self.press_inspect();
    }

    /// Press **Start inspection** on the pre-flight and wait for the run to end on its results,
    /// with the actual cost the run's own meter recorded (#1193). The estimate before the run
    /// uses the same value class, so the wait reads the label: the estimate is on screen from the
    /// start and would not wait for the run at all.
    pub fn start_and_finish(&self) {
        self.click("#preflight-start", "Start inspection");
        self.wait_for(
            "the run's actual cost on the results",
            "[...document.querySelectorAll('.audit-cost-label')].some(e => \
             e.textContent.trim() === 'Actual cost')",
        );
    }
}

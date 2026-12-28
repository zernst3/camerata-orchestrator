//! The Inspection ready steps as an operator walks them (#1193): create a project, propose rules, read
//! the pre-flight, set the spend limit and run. Part of [`Stack`], in a file of its own so
//! `support.rs` holds the harness and not the app's steps.

use super::{js_str, Screen, Stack};

#[allow(dead_code)]
impl Stack {
    /// Create a project from the Projects home as a person does (#1193, step A2): type `name` into
    /// the "project name" field, press **Create & open**, and wait for the screen it lands on
    /// (`landing`) to show and settle. The Projects home must be showing.
    pub fn create_project(&self, name: &str, landing: &Screen) {
        self.enter(".pg-create .addressee-input", name);
        let before = self.mark();
        self.click(".pg-create .btn-run", "Create & open");
        self.open_screen_meanwhile(landing);
        self.settle(before, landing.boot_reads);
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

    /// Set the Spend limit in the settings of this run to `limit` (blank clears it), as a person
    /// types it (#1193): **Change** beside the line "This run" leads to it, and **Back** returns.
    pub fn set_spend_limit(&self, limit: &str) {
        self.change_this_run(|| {
            if limit.is_empty() {
                self.clear_field("#inspection-spend-limit");
            } else {
                self.enter("#inspection-spend-limit", limit);
            }
        });
        let says = if limit.is_empty() {
            "no spend limit".to_string()
        } else {
            format!("spend limit ${limit}")
        };
        self.wait_text(".this-run-line", &says);
    }

    /// Open the choices of this run with **Change**, do `with_them` and go back to the page.
    pub fn change_this_run(&self, with_them: impl FnOnce()) {
        self.click("[data-control='change-this-run']", "Change");
        self.wait_settings();
        self.wait_for(
            "the choices of this run",
            "!!document.querySelector('#inspection-checks')",
        );
        with_them();
        self.close_settings();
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
}

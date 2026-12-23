//! The highlight budget (#1023): a file the rule wants but cannot read within the run's budget
//! is a Not assessed row naming the budget, never silence and never a guess. The time is a work
//! count ([`HighlightClock::PerStep`]), never the wall clock.

use std::time::Duration;

use super::*;
use crate::arch_checker::ViolationGrade;
use crate::extract::highlight::HighlightClock;
use crate::extract::highlight_budget::HighlightBudget;

/// Browser code that switches an SDK client on for the browser: a Defect when it is read.
const SWITCH: &str = "import OpenAI from \"openai\";\n\
export const client = new OpenAI({ apiKey: \"acme-demo-key\", dangerouslyAllowBrowser: true });\n";

const PATH: &str = "web/src/components/ChatBox.tsx";

fn check_within(budget: HighlightBudget) -> Vec<ArchViolation> {
    let files = vec![(PATH.to_string(), SWITCH.to_string())];
    BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-chat",
        files: &files,
        highlight_budget: budget,
    })
}

/// Every highlight step costs two seconds: no file of more than one step fits a one-second
/// budget.
const SLOW: HighlightClock = HighlightClock::PerStep(Duration::from_secs(2));

#[test]
fn a_file_over_the_batch_budget_is_a_not_assessed_row_that_names_the_budget() {
    let budget = HighlightBudget::batch(Duration::from_secs(1)).with_clock(SLOW);
    let rows = check_within(budget);
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].grade, ViolationGrade::NotAssessed);
    assert_eq!(rows[0].file, PATH);
    assert_eq!(rows[0].line, 1);
    assert!(
        rows[0]
            .message
            .contains("the Batch highlight budget per file (1 second)"),
        "{}",
        rows[0].message
    );
    assert!(
        rows[0].message.contains("Settings, This project, Limits"),
        "{}",
        rows[0].message
    );
}

#[test]
fn the_same_file_within_the_batch_budget_is_read() {
    // The twin: a budget the file fits reads it, and the switch is a Defect.
    let budget = HighlightBudget::batch(Duration::from_secs(5))
        .with_clock(HighlightClock::PerStep(Duration::from_micros(1)));
    let rows = check_within(budget);
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].grade, ViolationGrade::Defect);
    assert_eq!(rows[0].line, 2);
}

#[test]
fn a_file_over_the_write_time_gates_budget_names_that_budget() {
    let rows = check_within(HighlightBudget::write_time_gate().with_clock(SLOW));
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0].grade, ViolationGrade::NotAssessed);
    assert!(
        rows[0]
            .message
            .contains("the write-time gate's highlight budget (250 ms)"),
        "{}",
        rows[0].message
    );
}

#[test]
fn server_code_over_the_budget_is_not_a_row() {
    // The rule reads nothing in server code (it cannot ship a key to the browser), so a file
    // there it could not read hides nothing.
    let files = vec![("web/pages/api/chat.ts".to_string(), SWITCH.to_string())];
    let rows = BrowserProviderChecker.check(&RepoView {
        spec: "acme/acme-chat",
        files: &files,
        highlight_budget: HighlightBudget::batch(Duration::from_secs(1)).with_clock(SLOW),
    });
    assert!(rows.is_empty(), "{rows:#?}");
}

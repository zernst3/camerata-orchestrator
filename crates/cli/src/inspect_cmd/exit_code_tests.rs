//! The process exit codes of `camerata inspect`: 3 (release gate), 4 (spend limit), 6 (incomplete,
//! resume me: a failed part or an outage stop, the reason in run.json) and 130, 143 or 129 (the
//! operator stopped it with Ctrl+C, SIGTERM or SIGHUP) are all different, so a script can tell them
//! apart.

use super::*;

fn outcome() -> InspectOutcome {
    InspectOutcome {
        run_id: None,
        export_path: PathBuf::from("x.zip"),
        export_zip_bytes: 0,
        backend: ProjectBackend::Api,
        batch: false,
        actual_usage: None,
        findings_count: 0,
        ledger_summary: String::new(),
        ledger_path: PathBuf::from("ledger.json"),
        release_gate: String::new(),
        stage_telemetry: None,
        preflight: None,
        efficiency: camerata_server::efficiency::EfficiencyConfig::default(),
        cost_cap: None,
        outage: None,
        incomplete_reasons: Vec::new(),
        failure_lines: Vec::new(),
        run_notes: Vec::new(),
    }
}

fn outage_record() -> camerata_server::run_health::OutageRecord {
    camerata_server::run_health::OutageRecord {
        trigger: camerata_server::run_health::OutageTrigger {
            class: camerata_server::cost_cap::FailureClass::Transport,
            detail: "3 model calls in a row could not reach the provider".to_string(),
            at: "2026-10-28T10:00:00Z".to_string(),
        },
        not_run_passes: Vec::new(),
        not_run_stages: Vec::new(),
        repos_not_finished: Vec::new(),
    }
}

#[test]
fn the_incomplete_run_exit_codes_are_all_different_and_nonzero() {
    let codes = [
        EXIT_RELEASE_BLOCKED,
        EXIT_COST_CAPPED,
        EXIT_INCOMPLETE_RUN,
        EXIT_INTERRUPTED,
        EXIT_TERMINATED,
        operator_stop::EXIT_HANGUP,
    ];
    for (i, a) in codes.iter().enumerate() {
        assert_ne!(*a, 0);
        assert_ne!(*a, 1, "1 is a plain failure");
        for b in &codes[i + 1..] {
            assert_ne!(a, b);
        }
    }
    assert_eq!(EXIT_INCOMPLETE_RUN, 6);
    assert_eq!(EXIT_INTERRUPTED, 130);
    assert_eq!(EXIT_TERMINATED, 143);
    assert_eq!(operator_stop::EXIT_HANGUP, 129);
}

#[test]
fn a_complete_outcome_exits_zero() {
    assert_eq!(outcome().exit_code(), 0);
}

fn refusal(outage: bool, cost_capped: bool) -> camerata_server::report_export::RunIncomplete {
    camerata_server::report_export::RunIncomplete {
        message: "refused".to_string(),
        reasons: vec!["a part did not run".to_string()],
        outage,
        cost_capped,
    }
}

/// A CLIENT run the spend limit stopped is refused (nothing written) and still exits with the
/// spend-limit code, so a script that raises the limit and runs again keeps working; a run that is
/// incomplete for another reason, an outage stop among them, exits 6.
#[test]
fn a_refused_client_export_keeps_the_spend_limit_code_and_an_outage_exits_six() {
    assert_eq!(
        InspectError::Incomplete(refusal(false, true)).exit_code(),
        EXIT_COST_CAPPED
    );
    assert_eq!(
        InspectError::Incomplete(refusal(true, false)).exit_code(),
        EXIT_INCOMPLETE_RUN
    );
    assert_eq!(
        InspectError::Incomplete(refusal(true, true)).exit_code(),
        EXIT_INCOMPLETE_RUN,
        "an outage outranks the spend limit"
    );
    assert_eq!(
        InspectError::Incomplete(refusal(false, false)).exit_code(),
        EXIT_INCOMPLETE_RUN
    );
}

#[test]
fn an_outage_stop_exits_with_the_incomplete_code_and_says_so_in_the_report() {
    let mut o = outcome();
    o.outage = Some(outage_record());
    assert!(o.outage_stopped());
    assert_eq!(o.exit_code(), EXIT_INCOMPLETE_RUN);
    let report = format_outcome_report(&o);
    assert!(report.contains("RUN STOPPED"), "{report}");
    assert!(report.contains("INCOMPLETE"), "{report}");
    // An outage-stopped run exports nothing (#582): the summary never says it wrote a zip.
    assert!(report.contains("nothing exported"), "{report}");
    assert!(!report.contains("wrote x.zip"), "{report}");
}

/// Owner's binding answer (2026-11-30, #582): the outage stop is a plain "incomplete, resume me"
/// run. It exits 6, the code every other incomplete run uses, and the stop reason is written in
/// run.json. No code of its own.
#[test]
fn an_outage_stop_exits_six_the_incomplete_code() {
    let mut o = outcome();
    o.outage = Some(outage_record());
    assert_eq!(
        o.exit_code(),
        6,
        "the outage stop exits with the incomplete code"
    );
    assert_eq!(
        InspectError::Incomplete(refusal(true, false)).exit_code(),
        6,
        "a refused client export of an outage-stopped run exits with the incomplete code"
    );
}

fn stopped() -> operator_stop::OperatorStopped {
    operator_stop::OperatorStopped {
        signal: StopSignal::Interrupt,
        report: camerata_server::operator_stop::StopReport::default(),
        run_id: Some("20261130T101500Z-ab12cd".to_string()),
        failure_report: None,
    }
}

/// Owner's binding answer (2026-11-30, #583): a run the operator stopped with Ctrl+C exits 130,
/// the shell's code for a process ended by SIGINT.
#[test]
fn a_ctrl_c_stop_exits_130() {
    assert_eq!(
        InspectError::StoppedByOperator(Box::new(stopped())).exit_code(),
        130
    );
}

/// SIGTERM is the same stop and exits 143, the shell's code for SIGTERM.
#[test]
fn a_sigterm_stop_exits_143() {
    let mut s = stopped();
    s.signal = StopSignal::Terminate;
    assert_eq!(
        InspectError::StoppedByOperator(Box::new(s)).exit_code(),
        143
    );
}

/// SIGHUP (the terminal was closed, #851) is the same stop and exits 129, the shell's code for
/// SIGHUP; the stop names it.
#[test]
fn a_sighup_stop_exits_129_and_names_the_signal() {
    let mut s = stopped();
    s.signal = StopSignal::Hangup;
    assert!(
        s.to_string().contains("STOPPED BY THE OPERATOR (SIGHUP)"),
        "{s}"
    );
    assert_eq!(
        InspectError::StoppedByOperator(Box::new(s)).exit_code(),
        129
    );
}

/// Every cancel the stop asks for is bounded well inside the 10 second exit window, so a clean
/// stop writes its failure report and the run record before the window closes.
#[test]
fn the_stops_cancels_fit_inside_the_ten_second_exit_window() {
    assert_eq!(operator_stop::STOP_EXIT_WINDOW.as_secs(), 10);
    let left = operator_stop::STOP_EXIT_WINDOW
        .saturating_sub(camerata_server::operator_stop::CANCEL_TIMEOUT);
    assert!(
        left >= std::time::Duration::from_secs(2),
        "a cancel may take {:?}, leaving {left:?} of the window to save the run",
        camerata_server::operator_stop::CANCEL_TIMEOUT
    );
}

/// The stop line on stderr names the stop's own reason. A rate-limit or billing
/// stop is not "could not be reached".
#[test]
fn the_stop_line_names_a_rate_limit_or_billing_stop_and_never_an_unreachable_provider() {
    use camerata_server::cost_cap::FailureClass;
    use camerata_server::run_health::{STOP_PHRASE_BILLING, STOP_PHRASE_RATE_LIMIT};
    for (class, detail, phrase) in [
        (
            FailureClass::RateLimited,
            "Anthropic API HTTP 429: rate_limit_error",
            STOP_PHRASE_RATE_LIMIT,
        ),
        (
            FailureClass::AuthOrBilling,
            "Anthropic API HTTP 400: Your credit balance is too low to access the Anthropic API",
            STOP_PHRASE_BILLING,
        ),
    ] {
        let mut o = outcome();
        let mut record = outage_record();
        record.trigger.class = class;
        record.trigger.detail = detail.to_string();
        assert_eq!(record.trigger.phrase(), phrase, "the fixture's own reason");
        o.outage = Some(record);
        let line = outage_stop_line(&o);
        assert!(
            line.contains(phrase),
            "the stop line does not name the stop's reason {phrase:?}: {line}"
        );
        assert!(
            !line.contains("could not be reached"),
            "a {class:?} stop says the provider could not be reached: {line}"
        );
    }
    let mut o = outcome();
    o.outage = Some(outage_record());
    let line = outage_stop_line(&o);
    assert!(line.contains("could not be reached"), "{line}");
    assert!(line.contains("Nothing was exported"), "{line}");
    assert!(line.contains("--resume"), "{line}");
}

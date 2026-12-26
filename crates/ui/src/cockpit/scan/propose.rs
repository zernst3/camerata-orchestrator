//! Propose rules: the request, and what each way it can fail means (#1187).
//!
//! The desktop asks the local server to read the repositories and propose a starter ruleset. The
//! answer is a report, or a failure: this module turns every failure it can really get (a
//! transport error, an HTTP status, a report that names no repository) into a
//! [`ProposeFailure`], so the screen can say why and offer Retry. Nothing here swallows an error.

use super::*;
use crate::server_line::{try_sent, NotSent, NOT_KNOWN};
use camerata_ui_core::propose_failure::ProposeFailure;

/// Ask the server to propose rules for `repos`.
pub(in crate::cockpit) async fn propose_rules(
    folder: &AppFolder,
    repos: &[String],
) -> Result<ScanReportView, ProposeFailure> {
    // Hold a loading guard for the full duration of the request so the background Bombe machine
    // runs while the server reads the repositories.
    let _guard = crate::loading::LoadingGuard::new();
    propose_rules_with(&reqwest::Client::new(), &crate::bff_base(), folder, repos).await
}

/// [`propose_rules`] with the client and the server address given, so a test can set a short
/// timeout and point at a stand-in server.
pub(super) async fn propose_rules_with(
    client: &reqwest::Client,
    base: &str,
    folder: &AppFolder,
    repos: &[String],
) -> Result<ScanReportView, ProposeFailure> {
    // The report brings the rules the project has already, and the draft keeps it: it has to come
    // from the window's own folder.
    let request = client
        .post(format!("{base}/api/onboard/scan"))
        .json(&serde_json::json!({ "repos": repos }));
    let response = try_sent(base, folder, request).await.map_err(|e| match e {
        NotSent::Held => ProposeFailure::from_transport(false, true, NOT_KNOWN),
        NotSent::Lost(e) => {
            let e = e.without_url();
            ProposeFailure::from_transport(
                e.is_timeout(),
                e.is_connect() || e.is_request() || e.is_body(),
                &e.to_string(),
            )
        }
    })?;
    let status = response.status();
    if !status.is_success() {
        let said = response.text().await.unwrap_or_default();
        return Err(ProposeFailure::from_status(status.as_u16(), &said));
    }
    let report: ScanReportView = response.json().await.map_err(|e| {
        let e = e.without_url();
        if e.is_timeout() {
            ProposeFailure::Timeout
        } else if e.is_decode() {
            ProposeFailure::Unknown("the answer was not a report".to_string())
        } else {
            ProposeFailure::from_transport(false, e.is_body(), &e.to_string())
        }
    })?;
    match failure_of_report(&report, repos.len()) {
        Some(failure) => Err(failure),
        None => Ok(report),
    }
}

/// The failure a successful HTTP answer still carries. A blocked report means the server refused
/// before it read anything (a folder that is gone, say) and says why in its message: that is a
/// refusal with a Retry, in the server's own words. A report that names no repository, for a
/// request that named some, means none could be read: the server puts why in its message. A gated
/// report keeps its own banner.
fn failure_of_report(report: &ScanReportView, asked: usize) -> Option<ProposeFailure> {
    if asked == 0 || report.gated {
        return None;
    }
    let said = report
        .message
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty());
    if report.blocked {
        return Some(ProposeFailure::Refused(
            said.unwrap_or("the server gave no reason.").to_string(),
        ));
    }
    if !report.repos.is_empty() {
        return None;
    }
    Some(ProposeFailure::RepoUnreadable(
        said.unwrap_or("the server named no repository it could read")
            .to_string(),
    ))
}

/// What the Inspection screen holds about the last Propose rules attempt: the proposal on screen,
/// why an attempt failed, and the note for a proposal that left some repositories out.
#[derive(Clone, Copy)]
pub(super) struct ProposeState {
    pub scan: Signal<Option<ScanReportView>>,
    pub failure: Signal<Option<ProposeFailure>>,
    pub partial: Signal<Option<String>>,
}

impl ProposeState {
    /// Put what an attempt came back with on the screen: a report goes up (with a note naming the
    /// repositories it left out, when it left some), a failure is shown with its Retry and the
    /// proposal already on screen stays as it was. Returns whether the attempt succeeded.
    pub(super) fn show(
        &mut self,
        result: Result<ScanReportView, ProposeFailure>,
        asked: &[String],
    ) -> bool {
        match result {
            Ok(report) => {
                let missing =
                    camerata_ui_core::propose_failure::missing_repos(asked, &report.repos);
                self.partial.set(partial_note(&missing, &report));
                self.scan.set(Some(report));
                true
            }
            Err(failure) => {
                self.failure.set(Some(failure));
                false
            }
        }
    }
}

/// The note for a proposal that left some of the repositories asked for out. A gated report is
/// not a proposal and gets none.
fn partial_note(missing: &[String], report: &ScanReportView) -> Option<String> {
    if missing.is_empty() || report.gated {
        return None;
    }
    Some(camerata_ui_core::propose_failure::partial_message(
        missing,
        report.message.as_deref(),
    ))
}

/// The resume path's own fetch of the report (after "Run what remains" has started its job). It
/// shows a failure like Propose rules does, so a refusal or an unreadable repository is never
/// silent here either.
pub(super) async fn show_resumed_report(folder: &AppFolder, repos: &[String], state: ProposeState) {
    let _guard = crate::loading::LoadingGuard::new();
    show_resumed_report_with(
        &reqwest::Client::new(),
        &crate::bff_base(),
        folder,
        repos,
        state,
    )
    .await;
}

/// [`show_resumed_report`] with the client and the server address given, for a test.
pub(super) async fn show_resumed_report_with(
    client: &reqwest::Client,
    base: &str,
    folder: &AppFolder,
    repos: &[String],
    mut state: ProposeState,
) {
    let result = propose_rules_with(client, base, folder, repos).await;
    state.show(result, repos);
}

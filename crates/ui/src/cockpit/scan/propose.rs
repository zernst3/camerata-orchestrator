//! Propose rules: the request, and what each way it can fail means (#1187).
//!
//! The desktop asks the local server to read the repositories and propose a starter ruleset. The
//! answer is a report, or a failure: this module turns every failure it can really get (a
//! transport error, an HTTP status, a report that names no repository) into a
//! [`ProposeFailure`], so the screen can say why and offer Retry. Nothing here swallows an error.

use super::*;
use camerata_ui_core::propose_failure::ProposeFailure;

/// Ask the server to propose rules for `repos`.
pub(in crate::cockpit) async fn propose_rules(
    repos: &[String],
) -> Result<ScanReportView, ProposeFailure> {
    // Hold a loading guard for the full duration of the request so the background Bombe machine
    // runs while the server reads the repositories.
    let _guard = crate::loading::LoadingGuard::new();
    propose_rules_with(&reqwest::Client::new(), &crate::bff_base(), repos).await
}

/// [`propose_rules`] with the client and the server address given, so a test can set a short
/// timeout and point at a stand-in server.
pub(super) async fn propose_rules_with(
    client: &reqwest::Client,
    base: &str,
    repos: &[String],
) -> Result<ScanReportView, ProposeFailure> {
    let response = client
        .post(format!("{base}/api/onboard/scan"))
        .json(&serde_json::json!({ "repos": repos }))
        .send()
        .await
        .map_err(|e| {
            let e = e.without_url();
            ProposeFailure::from_transport(
                e.is_timeout(),
                e.is_connect() || e.is_request() || e.is_body(),
                &e.to_string(),
            )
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

//! The active work-tracker provider, selected from the environment.
//!
//! Default is the in-process `NativeProvider` (no credentials, the demo path). When
//! `CAMERATA_GITHUB_TOKEN` and `CAMERATA_GITHUB_REPO` (`owner/repo`) are set, the real
//! `GithubProvider` over `ReqwestTransport` is wired instead, so the same BFF talks to
//! a real GitHub repo. Everything downstream of the `WorkItemProvider` trait is
//! identical either way; only this selection changes. The hard blocker is supplying a
//! token: with one set, the provider makes real GitHub API calls.

use std::sync::Arc;

use camerata_worktracker::{
    GithubConfig, GithubProvider, NativeProvider, ReqwestTransport, WorkItemProvider,
};

/// The selected provider plus metadata for the `/api/provider` endpoint.
#[derive(Clone)]
pub struct ProviderHandle {
    // Private (#785): tracker writes go through the guarded methods below, so a caller cannot
    // reach `post_clarifying_questions` or `push_status` on the raw provider by field access.
    provider: Arc<dyn WorkItemProvider>,
    /// Human-readable label, e.g. "native (in-process)" or "github (owner/repo)".
    pub label: String,
    /// True when a real external tracker is wired (vs the in-process native one).
    pub live: bool,
}

/// The live, swappable provider slot shared by every clone of `AppState`.
///
/// The GitHub provider carries its token, so it must be re-selected when the `github_token`
/// credential is saved or removed in the app; otherwise the UI would say "saved" while the
/// running app kept using the old (or no) token until a restart. Readers take a cheap snapshot
/// with [`ProviderCell::current`]; the credential endpoints call [`ProviderCell::reselect`].
#[derive(Clone)]
pub struct ProviderCell(Arc<std::sync::RwLock<ProviderHandle>>);

impl ProviderCell {
    pub fn new(handle: ProviderHandle) -> Self {
        Self(Arc::new(std::sync::RwLock::new(handle)))
    }

    /// A snapshot of the active provider.
    pub fn current(&self) -> ProviderHandle {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Replace the active provider.
    pub fn replace(&self, handle: ProviderHandle) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = handle;
    }

    /// Re-select the provider from the credential store (token saved in the app first,
    /// `CAMERATA_GITHUB_TOKEN` fallback).
    pub fn reselect(&self, creds: &dyn crate::credentials::CredentialStore) {
        self.replace(ProviderHandle::from_credentials(creds));
    }
}

impl ProviderHandle {
    pub fn new(provider: Arc<dyn WorkItemProvider>, label: String, live: bool) -> Self {
        Self {
            provider,
            label,
            live,
        }
    }

    /// The provider for reads (ingest, poll). Writes to the tracker go through
    /// [`Self::post_clarifying_questions`] and [`Self::push_status`], which check the delivery
    /// guard; a source scan keeps the raw provider's write methods out of the rest of the crate.
    pub fn reader(&self) -> Arc<dyn WorkItemProvider> {
        self.provider.clone()
    }

    /// The in-process native provider (no credentials).
    pub fn native() -> Self {
        Self {
            provider: Arc::new(NativeProvider::new()),
            label: "native (in-process)".to_string(),
            live: false,
        }
    }

    /// Select the provider: GitHub when a token is available, otherwise native. The token comes
    /// from the credential store first (the one saved in the app), with `CAMERATA_GITHUB_TOKEN`
    /// as the fallback; the optional default repo still comes from env.
    ///
    /// The provider is built once at startup (its transport carries the token), so a token saved
    /// after launch is picked up by everything that resolves it per call (`AppState::github_token`)
    /// but only wires this provider on the next start.
    pub fn from_credentials(creds: &dyn crate::credentials::CredentialStore) -> Self {
        github_from_token(crate::credentials::github_token(creds)).unwrap_or_else(Self::native)
    }
}

/// Refuse a tracker write whose item lives on a client engagement's repository (#785, round 3).
/// The item's container (`owner/repo`) is the repository; a reference with no container cannot
/// be placed, so it is refused too.
fn refuse_item_write(
    projects: &crate::project::ProjectStore,
    reference: &camerata_worktracker::ExternalRef,
) -> anyhow::Result<()> {
    let repo = reference.container.as_deref().unwrap_or("");
    crate::client_delivery::refuse_client_repo(projects, repo)?;
    // The id goes into a URL path on the live provider: digits only (#785).
    let id = &reference.external_id;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        anyhow::bail!("work item id must be digits only: {id:?}");
    }
    Ok(())
}

impl ProviderHandle {
    /// Post clarifying questions as a comment on the work item, unless the item is on a client
    /// engagement's repository (a [`crate::client_delivery::Refusal`], nothing sent). The
    /// native provider writes only in process and is never refused.
    pub async fn post_clarifying_questions(
        &self,
        projects: &crate::project::ProjectStore,
        keys: &crate::key_values::FoundKeyValues,
        reference: &camerata_worktracker::ExternalRef,
        questions: &[String],
    ) -> anyhow::Result<String> {
        if self.live {
            refuse_item_write(projects, reference)?;
            // #1006: no question leaves with a key value an inspection found in it.
            keys.refuse_send("The clarifying questions", &questions.join("\n"))?;
        }
        self.provider
            .post_clarifying_questions(reference, questions)
            .await
    }

    /// Post the status comment on the work item, with the same refusal as
    /// [`Self::post_clarifying_questions`].
    pub async fn push_status(
        &self,
        projects: &crate::project::ProjectStore,
        keys: &crate::key_values::FoundKeyValues,
        reference: &camerata_worktracker::ExternalRef,
        report: &camerata_worktracker::FeatureStatusReport,
    ) -> anyhow::Result<()> {
        if self.live {
            refuse_item_write(projects, reference)?;
            // #1006: every text of the report, whatever the tracker renders from it. A report
            // that does not serialize cannot be checked, so it is not sent.
            let value = serde_json::to_value(report)
                .map_err(|e| anyhow::anyhow!("the status report could not be checked: {e}"))?;
            keys.refuse_send("The status comment", &crate::key_values::strings_of(&value))?;
        }
        self.provider.push_status(reference, report).await
    }
}

/// Build a GitHub provider handle from the resolved token (and the optional default-repo env
/// vars), or `None` if there is no token.
///
/// Per the credential-delegated-scope decision, the TOKEN alone is sufficient: the
/// provider serves every repo the token can reach, resolving the repo per request
/// from each story's container. `CAMERATA_GITHUB_REPO` (`owner/repo`, or
/// `CAMERATA_GITHUB_OWNER` + `_REPO`) is now an OPTIONAL default for container-less
/// operations (e.g. the inbound `poll`), never a hard scope ceiling.
fn github_from_token(token: Option<String>) -> Option<ProviderHandle> {
    let token = token?;

    // Optional default repo: present -> a labeled default; absent -> token-only,
    // every operation must name its repo via the story container.
    let default_repo: Option<(String, String)> =
        non_empty("CAMERATA_GITHUB_REPO").and_then(|spec| match spec.split_once('/') {
            Some((o, r)) => Some((o.to_string(), r.to_string())),
            None => non_empty("CAMERATA_GITHUB_OWNER").map(|o| (o, spec)),
        });

    let (config, label) = match &default_repo {
        Some((owner, repo)) => (
            GithubConfig::with_default_repo(token, owner.clone(), repo.clone()),
            format!("github (token; default {owner}/{repo})"),
        ),
        None => (
            GithubConfig::from_token(token),
            "github (token; multi-repo, no default)".to_string(),
        ),
    };

    let transport = match ReqwestTransport::new(config.auth_header()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[camerata-server] failed to build GitHub transport: {e}; using native");
            return None;
        }
    };
    Some(ProviderHandle {
        provider: Arc::new(GithubProvider::new(config, transport)),
        label,
        live: true,
    })
}

/// Read an env var, returning `None` if unset or empty.
fn non_empty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_handle_is_not_live() {
        let h = ProviderHandle::native();
        assert!(!h.live);
        assert!(h.label.contains("native"));
    }
}

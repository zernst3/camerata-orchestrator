//! Feature flags and the app-update banner.

use super::*;

/// Feature-flag map returned by `GET /api/feature-flags`.
/// Keys are flag names; values are booleans.
/// A missing flag is treated as `false` (conservative default: the feature is off).
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
pub(super) struct FeatureFlagMap {
    /// SOC-2 gap analysis section in the deep-tier results. When `false`, the
    /// SOC-2 gap table and the SOC-2 portion of the deep-export are hidden.
    #[serde(default)]
    pub(super) soc2: bool,
    /// Flat catch-all for any flag the UI hasn't explicitly modelled yet.
    #[serde(flatten)]
    pub(super) extra: std::collections::HashMap<String, serde_json::Value>,
}

/// Fetch the current feature-flag state from the server. Returns the default map
/// (all flags off) when the endpoint is unreachable, so older server versions
/// don't break the UI.
pub(super) async fn fetch_feature_flags() -> FeatureFlagMap {
    let result: Option<FeatureFlagMap> = async {
        reqwest::get(format!("{}/api/feature-flags", crate::bff_base()))
            .await
            .ok()?
            .json::<FeatureFlagMap>()
            .await
            .ok()
    }
    .await;
    result.unwrap_or_default()
}

/// App-version info nested under `app` in the `GET /api/updates/check` response.
/// The server checks the latest GitHub release tag and reports whether the running
/// binary is behind. Matches the server's `check_github_release` object shape.
#[derive(Clone, PartialEq, serde::Deserialize)]
pub(super) struct AppReleaseView {
    /// Version string of the running binary (e.g. `"0.4.1"`).
    #[serde(default)]
    pub(super) current_version: String,
    /// Latest published release tag (e.g. `"0.4.2"`).
    #[serde(default)]
    pub(super) latest_version: String,
    /// True when `latest_version > current_version` (server-side compare).
    #[serde(default)]
    pub(super) update_available: bool,
    /// Canonical release page URL for `latest_version` (empty when unavailable).
    #[serde(default)]
    pub(super) release_url: String,
}

/// Top-level `GET /api/updates/check` envelope. `app` is `null` when the GitHub
/// release check fails (no token or network error). `corpus_freshness` is the
/// operator-only corpus-freshness report, `null` when the server cannot tell.
#[derive(Clone, serde::Deserialize)]
pub(super) struct UpdatesCheckView {
    #[serde(default)]
    pub(super) app: Option<AppReleaseView>,
    #[serde(default)]
    pub(super) corpus_freshness: Option<freshness::CorpusFreshnessView>,
}

pub(super) async fn fetch_updates_check() -> Option<UpdatesCheckView> {
    reqwest::get(format!("{}/api/updates/check", crate::bff_base()))
        .await
        .ok()?
        .json::<UpdatesCheckView>()
        .await
        .ok()
}

/// Update banner. Shown across the top of every cockpit tab: the app-update strip when the
/// server reports a newer release, and the corpus-freshness line when any rule pack is overdue
/// or due soon (or, quietly, never confirmed). Each is dismissible within the session (not
/// persisted) and independent of the other.
#[component]
pub(super) fn AppUpdateBanner() -> Element {
    let updates_res = use_resource(fetch_updates_check);
    let mut dismissed = use_signal(|| false);

    let Some(updates) = updates_res.read().clone().flatten() else {
        return rsx! {};
    };
    let freshness_line = updates.corpus_freshness.clone().map(|view| {
        rsx! {
            freshness::CorpusFreshnessLine { view }
        }
    });
    let release = updates
        .app
        .clone()
        .filter(|rel| rel.update_available && !dismissed());
    let release_strip = release.map(|rel| {
        let latest = rel.latest_version.clone();
        let current = rel.current_version.clone();
        let release_url = if rel.release_url.is_empty() {
            "https://github.com/zernst3/camerata-orchestrator/releases".to_string()
        } else {
            rel.release_url.clone()
        };
        rsx! {
            div { class: "app-update-banner",
                span { class: "app-update-icon", "\u{2B06}" }
                span { class: "app-update-text",
                    "Camerata {latest} is available (you are running {current}). "
                }
                a {
                    class: "app-update-link",
                    href: "{release_url}",
                    target: "_blank",
                    "View release"
                }
                button {
                    class: "app-update-dismiss",
                    onclick: move |_| dismissed.set(true),
                    "\u{00D7}"
                }
            }
        }
    });
    rsx! {
        {release_strip}
        {freshness_line}
    }
}

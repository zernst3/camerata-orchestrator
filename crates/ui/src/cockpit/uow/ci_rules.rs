//! CI-tier rule items, wiring them as CI stories, `CiRulesPanel`, and `poll_run_to_done`.

use super::*;
use crate::delivery_notice::Delivery;

/// A CI-tier rule item for display in `CiRulesPanel` and for posting to the server.
/// Constructed at each call site from `ProposedRuleView` (onboarding) or from the
/// corpus + project selections (Rules panel). Only `enforcement == "mechanical"` or
/// `enforcement == "architectural"` items are CI-tier; structured/prose are excluded.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::cockpit) struct CiRuleItem {
    pub id: String,
    pub title: String,
    pub enforcement: String,
    #[serde(default)]
    pub linter: Option<String>,
}

/// Extract the first linter hint from a `ProposedRuleView`'s sources, if any.
pub(in crate::cockpit) fn first_linter(rule: &ProposedRuleView) -> Option<String> {
    rule.sources
        .iter()
        .find_map(|s| s.linter.clone().filter(|l| !l.is_empty()))
}

/// Build `CiRuleItem`s from a proposed-rules list, keeping only CI-tier enforcement
/// levels ("mechanical" and "architectural"). Used at the onboarding call sites where
/// `proposed_rules` is already available on the scan report.
pub(in crate::cockpit) fn ci_rule_items_from_proposed(
    rules: &[ProposedRuleView],
) -> Vec<CiRuleItem> {
    rules
        .iter()
        .filter(|r| r.enforcement == "mechanical" || r.enforcement == "architectural")
        .map(|r| CiRuleItem {
            id: r.id.clone(),
            title: r.title.clone(),
            enforcement: r.enforcement.clone(),
            linter: first_linter(r),
        })
        .collect()
}

/// Build `CiRuleItem`s from the project's applied selections joined with the corpus.
/// Used at the Rules-panel call site where we have `RuleSelectionView`s (rule_id only)
/// and must look up enforcement + title from the corpus `Vec<ProposedRuleView>`.
pub(in crate::cockpit) fn ci_rule_items_from_selections(
    selections: &[RuleSelectionView],
    corpus: &[ProposedRuleView],
) -> Vec<CiRuleItem> {
    let corpus_map: std::collections::HashMap<&str, &ProposedRuleView> =
        corpus.iter().map(|r| (r.id.as_str(), r)).collect();
    selections
        .iter()
        .filter_map(|s| corpus_map.get(s.rule_id.as_str()).copied())
        .filter(|r| r.enforcement == "mechanical" || r.enforcement == "architectural")
        .map(|r| CiRuleItem {
            id: r.id.clone(),
            title: r.title.clone(),
            enforcement: r.enforcement.clone(),
            linter: first_linter(r),
        })
        .collect()
}

/// The VCS-metadata process rule ids. These are `architectural` enforcement in the
/// corpus, but they validate commit/branch/PR METADATA (not the code diff), so they
/// are wired into CI as a commit/branch metadata check (commitlint + branch-name
/// step) — the "vcs-metadata" CI story tier — NOT as a `.camerata/checks.toml`
/// custom checker. See `crates/rules/principles/process/`.
pub(in crate::cockpit) const VCS_METADATA_RULE_IDS: [&str; 4] = [
    "PROCESS-CONVENTIONAL-COMMIT-1",
    "PROCESS-COMMIT-DOC-1",
    "PROCESS-BRANCH-NAMING-1",
    "PROCESS-ADO-LINK-1",
];

/// The CI story tier a rule belongs to: `"vcs-metadata"` for the four process
/// metadata rules, otherwise the rule's own enforcement level (`"mechanical"` /
/// `"architectural"`). This keeps the metadata rules out of the architectural
/// custom-checker story and into their own commitlint/branch-name story.
pub(in crate::cockpit) fn ci_story_tier_for(item: &CiRuleItem) -> &'static str {
    if VCS_METADATA_RULE_IDS.contains(&item.id.as_str()) {
        "vcs-metadata"
    } else if item.enforcement == "mechanical" {
        "mechanical"
    } else {
        "architectural"
    }
}

/// POST /api/onboard/ci-rules for a single tier. `Done(Ok(url))` carries the GitHub issue URL;
/// `Done(Err(reason))` carries the server's own reason the story was not filed or the send or
/// answer failure reason; `Refused(notice)` is the delivery refusal on a client engagement (#785),
/// shown under the clicked button.
pub(in crate::cockpit) async fn wire_ci_rules_tier(
    folder: &AppFolder,
    repo: &str,
    tier: &str,
    rules: Vec<CiRuleItem>,
) -> Delivery<Result<String, String>> {
    let payload = serde_json::json!({
        "repo": repo,
        "tier": tier,
        "rules": rules,
    });
    let v: serde_json::Value = match sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/onboard/ci-rules", crate::bff_base()))
            .json(&payload),
    )
    .await
    {
        Ok(response) => match response.json().await {
            Ok(v) => v,
            Err(e) => return Delivery::Done(Err(format!("invalid response: {e}"))),
        },
        Err(e) => return Delivery::Done(Err(format!("request failed: {e}"))),
    };
    Delivery::from_answer(&v, |v| {
        let ok = v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false);
        if !ok {
            let msg = v
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("unknown error");
            return Some(Err(msg.to_string()));
        }
        Some(
            v.get("url")
                .and_then(|u| u.as_str())
                .map(String::from)
                .ok_or_else(|| "server returned ok but no url".to_string()),
        )
    })
}

/// The delivery notice under one CI-story button, keyed by the repository and control it belongs
/// to so a panel with several repositories shows it only under the button that was clicked.
#[derive(Clone, PartialEq)]
struct CiStoryNotice {
    repo: String,
    control: &'static str,
    notice: String,
}

/// One CI story tier the panel can file, with its rules.
#[derive(Clone)]
struct CiStoryTier {
    tier: &'static str,
    control: &'static str,
    button: &'static str,
    story: &'static str,
    rules: Vec<CiRuleItem>,
}

/// File one CI-story tier for `repo`. A delivery refusal shows as the notice under the clicked
/// button; a filed story or any other failure keeps the panel's message line.
async fn file_ci_story(
    folder: AppFolder,
    repo: String,
    tier: CiStoryTier,
    mut busy: Signal<bool>,
    mut msg: Signal<String>,
    mut notice: Signal<Option<CiStoryNotice>>,
) {
    let CiStoryTier {
        tier: tier_name,
        control,
        button: _,
        story,
        rules,
    } = tier;
    match wire_ci_rules_tier(&folder, &repo, tier_name, rules).await {
        Delivery::Done(Ok(url)) => {
            msg.set(format!("Filed {story} CI-rules story for {repo}: {url}"));
        }
        Delivery::Done(Err(e)) => {
            msg.set(format!("Could not file {story} story for {repo}: {e}"));
        }
        Delivery::Refused(refusal) => {
            notice.set(Some(CiStoryNotice {
                repo,
                control,
                notice: refusal,
            }));
        }
        Delivery::Failed => {
            msg.set(format!("Could not file {story} story for {repo}"));
        }
    }
    busy.set(false);
}

/// The "add CI-enforced rules" panel, split by enforcement tier.
///
/// Mechanical and architectural rules are both deterministic CI-tier checks. Mechanical
/// rules map to an existing off-the-shelf linter (simple to wire). Architectural rules
/// require a custom checker and team refinement before implementing.
///
/// The panel renders one "Create story" button per present tier (mechanical, architectural and
/// VCS-metadata) so the tracks land as distinct GitHub issues and can be scheduled
/// independently. A button is shown only when that tier has at least one rule. The buttons are
/// per-repo, and a refusal shows the delivery notice under the clicked button (#1281).
#[component]
pub(in crate::cockpit) fn CiRulesPanel(repos: Vec<String>, rules: Vec<CiRuleItem>) -> Element {
    if !crate::features::on(crate::features::Feature::CiGateSetup) {
        return rsx! {};
    }
    rsx! { CiRulesPanelBody { repos, rules } }
}

#[component]
fn CiRulesPanelBody(repos: Vec<String>, rules: Vec<CiRuleItem>) -> Element {
    let app_folder = use_app_folder_copy();
    let mut msg = use_signal(String::new);
    let mut busy = use_signal(|| false);
    // The delivery notice under a refused CI-story button (#1281), cleared on the next click.
    let mut notice = use_signal(|| Option::<CiStoryNotice>::None);

    // Partition by CI story tier. The four VCS-metadata process rules are
    // `architectural` enforcement in the corpus but route to their own
    // "vcs-metadata" tier (commitlint + branch-name CI check), NOT the
    // architectural custom-checker story.
    let mechanical: Vec<CiRuleItem> = rules
        .iter()
        .filter(|r| ci_story_tier_for(r) == "mechanical")
        .cloned()
        .collect();
    let architectural: Vec<CiRuleItem> = rules
        .iter()
        .filter(|r| ci_story_tier_for(r) == "architectural")
        .cloned()
        .collect();
    let vcs_metadata: Vec<CiRuleItem> = rules
        .iter()
        .filter(|r| ci_story_tier_for(r) == "vcs-metadata")
        .cloned()
        .collect();

    let tiers: Vec<CiStoryTier> = [
        CiStoryTier {
            tier: "mechanical",
            control: crate::delivery_notice::CTRL_CI_STORY_MECHANICAL,
            button: "Create mechanical-rules CI story",
            story: "mechanical",
            rules: mechanical,
        },
        CiStoryTier {
            tier: "architectural",
            control: crate::delivery_notice::CTRL_CI_STORY_ARCHITECTURAL,
            button: "Create architectural-rules CI story",
            story: "architectural",
            rules: architectural,
        },
        CiStoryTier {
            tier: "vcs-metadata",
            control: crate::delivery_notice::CTRL_CI_STORY_VCS_METADATA,
            button: "Create VCS-metadata CI story",
            story: "VCS-metadata",
            rules: vcs_metadata,
        },
    ]
    .into_iter()
    .filter(|tier| !tier.rules.is_empty())
    .collect();

    rsx! {
        div { class: "fix-panel",
            p { class: "scan-section-h", "Add CI-enforced rules" }
            p { class: "scan-section-sub",
                "Mechanical, architectural, and VCS-metadata rules are all deterministic CI-tier checks. \
                 Mechanical rules map to an existing off-the-shelf linter (simple to wire). \
                 Architectural rules require a custom checker and team refinement before implementing. \
                 VCS-metadata rules validate commit/branch/PR metadata (not the code diff) and wire up \
                 as a commitlint config + branch-name CI step (layer 4 only — never a layer-2 code check). \
                 Each tier files a separate GitHub issue so the tracks can be scheduled independently."
            }
            for repo in repos.iter() {
                {
                    let repo = repo.clone();
                    rsx! {
                        div { class: "fix-row", key: "{repo}",
                            span { class: "fix-repo", "{repo}" }
                            for tier in tiers.iter() {
                                {
                                    let repo = repo.clone();
                                    let tier = tier.clone();
                                    let control = tier.control;
                                    let button = tier.button;
                                    let shown = notice()
                                        .filter(|n| n.repo == repo && n.control == control)
                                        .map(|n| n.notice);
                                    rsx! {
                                        div { class: "delivery-control",
                                            button {
                                                class: "btn-run",
                                                "data-control": control,
                                                disabled: busy(),
                                                onclick: move |_| {
                                                    let r = repo.clone();
                                                    let tier = tier.clone();
                                                    busy.set(true);
                                                    msg.set(String::new());
                                                    notice.set(None);
                                                    spawn(async move {
                                                        file_ci_story(app_folder(), r, tier, busy, msg, notice).await;
                                                    });
                                                },
                                                "{button}"
                                            }
                                            if let Some(notice) = shown {
                                                crate::delivery_notice::DeliveryNotice {
                                                    notice,
                                                    control: control.to_string(),
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !msg().is_empty() {
                p { class: "fix-msg", "{msg}" }
            }
        }
    }
}

/// Poll a started run to completion, pushing each snapshot to `active_run` and
/// bumping `uow_refresh` once it finishes (so the panel / stage re-fetch). Shared by
/// the investigation and development run controls.
pub(in crate::cockpit) async fn poll_run_to_done(
    run_id: String,
    mut active_run: Signal<Option<RunView>>,
    mut uow_refresh: Signal<u32>,
    // Optional toast surface, so a pause-for-review is noticed even when the architect is on another
    // tab. `Some` for governed dev runs (which can pause at AwaitingReview); `None` for run paths
    // that never reach that state.
    toasts: Option<Signal<Vec<crate::toast::Toast>>>,
) {
    // Loading guard for the entire poll loop — Bombe machine stays active
    // for the full duration of the live run (investigation or development).
    let _guard = crate::loading::LoadingGuard::new();
    let mut misses = 0u32;
    let mut prev_status = String::new();
    loop {
        match fetch_run(&run_id).await {
            Some(rv) => {
                misses = 0;
                let done = rv.done;
                // Fire ONCE on the transition into AwaitingReview (a run paused for human review),
                // so it surfaces even if the architect has navigated away from this UoW.
                if rv.status == "awaiting_review" && prev_status != "awaiting_review" {
                    if let Some(toasts) = toasts {
                        crate::toast::push_toast(
                            toasts,
                            crate::toast::ToastKind::Info,
                            "A run paused for your review — see NEEDS YOU.",
                        );
                    }
                }
                prev_status.clone_from(&rv.status);
                active_run.set(Some(rv));
                if done {
                    uow_refresh += 1;
                    break;
                }
            }
            None => {
                // The run vanished or never registered — don't poll forever. Refresh once
                // so the UI reconciles to the real server state, then stop.
                misses += 1;
                if misses >= 5 {
                    uow_refresh += 1;
                    break;
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    }
}

//! The pre-flight before Start (#564): what `camerata inspect --plan-only` prints, shown on the
//! scan screen before the inspection is sent.
//!
//! "Inspect code against selected rules" asks the server for the plan of the inspection the
//! screen describes (`POST /api/onboard/plan`, no model call, no credential read) and shows it
//! here: the lines, the files admitted and left out by reason, the projected cost, the suggested
//! spend limit, every warning and what Start would say. Start sends the inspection; it is off
//! while the plan is loading and when the server says Start would refuse (a client inspection
//! with no spend limit, or a limit under the projection). The server refuses those starts itself;
//! this panel only says so first.
//!
//! A plan is for the choices it was made with. When one of them changes, the panel stays, says what
//! changed and offers one button that works the plan out again ([`PreflightState::Changed`]). The
//! figures of the old plan stay readable; Start is off until the new one is there.

use super::*;
use camerata_ui_core::scan::inspection_run::{EstimateKind, RunFigure};

/// The html id of the panel, of its Start button and of its Back button.
pub(in crate::cockpit) const PREFLIGHT_ID: &str = "inspection-preflight";
/// The html id of the refusal on a rule library that did not load in full (#816).
pub(in crate::cockpit) const PREFLIGHT_REFUSAL_ID: &str = "preflight-rule-library-refusal";
/// The `data-control` mark of the pre-flight's Start, for the click tests.
pub(in crate::cockpit) const CTRL_PREFLIGHT_START: &str = "preflight-start";
pub(in crate::cockpit) const PREFLIGHT_START_ID: &str = "preflight-start";
pub(in crate::cockpit) const PREFLIGHT_BACK_ID: &str = "preflight-back";
/// The html id of the link from the pre-flight's missing-key sentence to the key's row in Settings
/// (#1185), and its `data-control` mark.
pub(in crate::cockpit) const PREFLIGHT_KEY_LINK_ID: &str = "preflight-key-link";
pub(in crate::cockpit) const CTRL_PREFLIGHT_KEY_LINK: &str = "preflight-key-link";
/// The html id of the sentence that names the missing key.
pub(in crate::cockpit) const PREFLIGHT_KEY_MISSING_ID: &str = "preflight-key-missing";

/// The html id of the button that works the pre-flight out again after a change, and its
/// `data-control` mark.
pub(in crate::cockpit) const PREFLIGHT_AGAIN_ID: &str = "preflight-again";
pub(in crate::cockpit) const CTRL_PREFLIGHT_AGAIN: &str = "preflight-again";
/// The html ids of the sentences that say why Start is off: the plan is being worked out, or
/// something it was made with changed.
pub(in crate::cockpit) const PREFLIGHT_LOADING_ID: &str = "preflight-loading";
pub(in crate::cockpit) const PREFLIGHT_CHANGED_ID: &str = "preflight-changed";

/// What the panel says while the plan is worked out, in its text and on the Start that is off.
const LOADING_LINE: &str = "Working out the pre-flight\u{2026} Start is off until it is ready.";

/// What changed after a pre-flight was asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::cockpit) enum ChangedChoice {
    SpendLimit,
    /// Another choice of the run (the ticked rules, the checks, the mode, Full inspection, Deep), or more
    /// than one.
    Other,
}

impl ChangedChoice {
    fn line(self) -> &'static str {
        match self {
            Self::SpendLimit => {
                "The spend limit changed. Work out the pre-flight again before you start."
            }
            Self::Other => {
                "The choices for this run changed. Work out the pre-flight again before you start."
            }
        }
    }
}

/// The inspection the operator asked for, held while its pre-flight is on screen.
#[derive(Clone, PartialEq)]
pub(in crate::cockpit) struct PendingStart {
    pub repos: Vec<String>,
    pub rules: Vec<SelectedAuditRule>,
    pub exec_mode: String,
    pub incremental: bool,
    pub deep: bool,
    pub run_ai_review: bool,
    pub run_deterministic: bool,
    pub max_cost_usd: Option<f64>,
}

impl PendingStart {
    /// The request body, the same one Start sends.
    fn body(&self) -> serde_json::Value {
        audit_request_json(
            &self.repos,
            &self.rules,
            &self.exec_mode,
            self.incremental,
            self.deep,
            self.run_ai_review,
            self.run_deterministic,
            self.max_cost_usd,
        )
    }
}

/// The files of one repo the inspection would leave out for one reason.
#[derive(Clone, PartialEq, Debug, Default, serde::Deserialize)]
pub(in crate::cockpit) struct LeftOutView {
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub files: usize,
}

/// What the inspection would read of one repo.
#[derive(Clone, PartialEq, Debug, Default, serde::Deserialize)]
pub(in crate::cockpit) struct RepoAdmissionView {
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub files: usize,
    #[serde(default)]
    pub lines: usize,
    #[serde(default)]
    pub left_out: Vec<LeftOutView>,
}

/// What the suggested spend limit is, said under it so a suggestion beside a different projected
/// figure is not a puzzle (#1202).
const SUGGESTED_LIMIT_NOTE: &str = "The suggested limit is half again as much as the larger of \
     the projected cost and the lowest limit this check accepts, rounded up to the cent and never \
     under one cent.";

/// The plan, as the server sends it.
#[derive(Clone, PartialEq, Debug, Default, serde::Deserialize)]
pub(in crate::cockpit) struct PlanView {
    #[serde(default)]
    pub repos: Vec<RepoAdmissionView>,
    #[serde(default)]
    pub total_files: usize,
    #[serde(default)]
    pub total_lines: usize,
    #[serde(default)]
    pub projected_usd: Option<f64>,
    #[serde(default)]
    pub projected_kind: EstimateKind,
    /// The limit the pre-flight suggests, which its own check accepts (#1202). `None` from a
    /// server that did not send one: the panel says so and does not guess a figure.
    #[serde(default)]
    pub suggested_limit_usd: Option<f64>,
    /// Why the server suggests none, when it knows (a model with no list price).
    #[serde(default)]
    pub suggested_limit_none_reason: Option<String>,
    #[serde(default)]
    pub limit_usd: Option<f64>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub text: String,
}

/// A credential the inspection needs and the app does not hold (#1185): which one, how to say it
/// and the server's sentence. Start is off while one is missing.
#[derive(Clone, PartialEq, Debug, Default, serde::Deserialize)]
pub(in crate::cockpit) struct MissingCredentialView {
    /// The credential's name in the keychain, `anthropic_api_key`.
    #[serde(default)]
    pub name: String,
    /// What the Settings row calls it.
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub message: String,
}

/// Where the pre-flight stands.
#[derive(Clone, PartialEq, Debug)]
pub(in crate::cockpit) enum PreflightState {
    Loading,
    /// The plan, what Start would say when it would refuse and the credential the inspection
    /// needs but the app does not hold.
    Ready {
        plan: Box<PlanView>,
        start_refusal: Option<String>,
        missing_credential: Option<MissingCredentialView>,
    },
    /// The plan could not be made; the reason.
    Failed(String),
    /// The plan was refused because the rule library did not load in full (#816): the server's
    /// sentence and the rule file it names. Start is off: it could only lead to the same refusal.
    Refused {
        message: String,
        rule_file: Option<RuleFileProblemView>,
    },
    /// Something the plan was made with changed: what, and the state before it, whose figures stay
    /// readable (`None` while the plan was still being worked out). Never startable.
    Changed {
        what: ChangedChoice,
        before: Option<Box<PreflightState>>,
    },
}

impl PreflightState {
    /// This state after `what` changed.
    pub(in crate::cockpit) fn after_change(self, what: ChangedChoice) -> Self {
        match self {
            Self::Changed {
                what: first,
                before,
            } => Self::Changed {
                what: if first == what {
                    what
                } else {
                    ChangedChoice::Other
                },
                before,
            },
            Self::Loading => Self::Changed { what, before: None },
            other => Self::Changed {
                what,
                before: Some(Box::new(other)),
            },
        }
    }

    /// Whether Start may be pressed: not while loading, not after a change and not when the server
    /// says it would refuse. A plan that could not be made leaves Start on: the start makes its own checks and
    /// says why it does not start.
    pub(in crate::cockpit) fn start_allowed(&self) -> bool {
        match self {
            Self::Loading | Self::Changed { .. } => false,
            Self::Ready {
                start_refusal,
                missing_credential,
                ..
            } => start_refusal.is_none() && missing_credential.is_none(),
            Self::Failed(_) => true,
            Self::Refused { .. } => false,
        }
    }
}

/// The plan of `pending` from the server.
pub(in crate::cockpit) async fn fetch_plan(pending: &PendingStart) -> PreflightState {
    let answer = reqwest::Client::new()
        .post(format!("{}/api/onboard/plan", crate::bff_base()))
        .json(&pending.body())
        .send()
        .await;
    let value: serde_json::Value = match answer {
        Ok(resp) => match resp.json().await {
            Ok(v) => v,
            Err(_) => {
                return PreflightState::Failed("the server's answer could not be read".to_string())
            }
        },
        Err(_) => {
            return PreflightState::Failed("the server could not be reached".to_string());
        }
    };
    if value["ok"] != serde_json::Value::Bool(true) {
        let why = value["error"]
            .as_str()
            .unwrap_or("the server gave no reason")
            .to_string();
        if why.starts_with(RULE_LIBRARY_REFUSAL_PREFIX) {
            return PreflightState::Refused {
                message: why,
                rule_file: serde_json::from_value(value["rule_file"].clone()).ok(),
            };
        }
        return PreflightState::Failed(why);
    }
    match serde_json::from_value::<PlanView>(value["plan"].clone()) {
        Ok(plan) => PreflightState::Ready {
            plan: Box::new(plan),
            start_refusal: value["start_refusal"].as_str().map(str::to_string),
            missing_credential: serde_json::from_value(value["missing_credential"].clone())
                .ok()
                .filter(|m: &MissingCredentialView| !m.name.is_empty()),
        },
        Err(_) => PreflightState::Failed("the server's plan could not be read".to_string()),
    }
}

/// `n` with thousands separators.
fn count(v: usize) -> String {
    let digits = v.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The line the panel shows when the plan could not be made. A refusal on the rule library has
/// its own state ([`PreflightState::Refused`]).
fn failed_line(why: &str) -> String {
    let why = why.trim_end_matches('.');
    format!(
        "The pre-flight could not be made: {why}. Start makes its own checks and says why if it does not start."
    )
}

/// The html id of [`BUSY_NOTE`].
const PREFLIGHT_BUSY_ID: &str = "preflight-busy";

/// What the panel says beside a Start that is off because of [`PreflightPanel`]'s `busy`.
const BUSY_NOTE: &str = "An inspection of this project is running. Start is off until it ends.";

/// The panel. `on_start` sends the inspection; `on_back` closes the panel without sending it;
/// `on_again` works the plan out again for the choices as they are now.
/// `busy`: an inspection of the project runs or is being started, so Start is off.
#[component]
pub(in crate::cockpit) fn PreflightPanel(
    state: PreflightState,
    #[props(default)] busy: bool,
    on_start: EventHandler<()>,
    on_back: EventHandler<()>,
    #[props(default)] on_again: EventHandler<()>,
) -> Element {
    let allowed = state.start_allowed() && !busy;
    let nav = try_consume_context::<Signal<CockpitView>>();
    let credential_focus = try_consume_context::<crate::credentials::CredentialFocus>();
    let refusal_text_id = format!("{PREFLIGHT_REFUSAL_ID}-text");
    let refusal_text = match &state {
        PreflightState::Refused { message, .. } => Some(message.clone()),
        _ => None,
    };
    // The missing key's sentence is Start's hover text and description too (#1185), so a person
    // who reaches the switched-off button is told why, not only the panel above it.
    let key_text = match &state {
        PreflightState::Ready {
            missing_credential: Some(m),
            ..
        } => Some(m.message.clone()),
        _ => None,
    };
    // Why Start is off for the plan itself: the id of the sentence on screen, and its words.
    let waits = match &state {
        PreflightState::Loading => Some((PREFLIGHT_LOADING_ID, LOADING_LINE)),
        PreflightState::Changed { what, .. } => Some((PREFLIGHT_CHANGED_ID, what.line())),
        _ => None,
    };
    let (changed, shown) = match &state {
        PreflightState::Changed { what, before } => (Some(*what), before.as_deref()),
        now => (None, Some(now)),
    };
    rsx! {
        div { id: "{PREFLIGHT_ID}", class: "preflight-panel",
            p { class: "scan-section-h", "Pre-flight" }
            p { class: "scan-section-sub",
                "What this inspection would read and cost, worked out before anything is sent to a model. The same figures as the command line's plan."
            }
            if let Some(what) = changed {
                p { id: PREFLIGHT_CHANGED_ID, class: "preflight-refusal", role: "alert", "{what.line()}" }
                button {
                    id: PREFLIGHT_AGAIN_ID,
                    class: "btn-secondary",
                    "data-control": CTRL_PREFLIGHT_AGAIN,
                    disabled: busy,
                    onclick: move |_| on_again.call(()),
                    "Work out the pre-flight again"
                }
                if shown.is_some() {
                    p { class: "preflight-note", "What follows is from before the change." }
                }
            }
            match shown {
                // Nothing was worked out before the change.
                None | Some(PreflightState::Changed { .. }) => rsx! {},
                Some(PreflightState::Loading) => rsx! {
                    p { id: PREFLIGHT_LOADING_ID, class: "preflight-loading", role: "status", "{LOADING_LINE}" }
                },
                Some(PreflightState::Failed(why)) => {
                    let line = failed_line(why);
                    rsx! {
                        p { class: "preflight-failed", role: "alert", "{line}" }
                    }
                }
                Some(PreflightState::Refused { message, rule_file }) => rsx! {
                    RuleLibraryRefusalNote {
                        id: PREFLIGHT_REFUSAL_ID,
                        message: message.clone(),
                        rule_file: rule_file.clone(),
                    }
                },
                Some(PreflightState::Ready { plan, start_refusal, missing_credential }) => rsx! {
                    ul { class: "preflight-figures",
                        li { "Lines: {count(plan.total_lines)}" }
                        li { "Files admitted: {count(plan.total_files)}" }
                        for repo in plan.repos.iter() {
                            li { key: "{repo.repo}",
                                "{repo.repo}: {count(repo.files)} files admitted, {count(repo.lines)} lines"
                                if repo.left_out.is_empty() {
                                    "; none left out"
                                }
                                for row in repo.left_out.iter() {
                                    "; {count(row.files)} left out ({row.reason})"
                                }
                            }
                        }
                        li {
                            match plan.projected_usd {
                                Some(usd) => {
                                    let figure = RunFigure { usd, kind: plan.projected_kind }.words();
                                    rsx! { "Projected cost: {figure} (projected, API prices)" }
                                }
                                None => rsx! { "Projected cost: not available (a model has no list price)" },
                            }
                        }
                        match plan.suggested_limit_usd {
                            Some(usd) => rsx! {
                                li { "Suggested spend limit: ${usd:.2}" }
                                li { class: "preflight-note", "{SUGGESTED_LIMIT_NOTE}" }
                            },
                            None => rsx! {
                                li { class: "preflight-note",
                                    match &plan.suggested_limit_none_reason {
                                        Some(why) => rsx! { "Suggested spend limit: none, because {why}" },
                                        None => rsx! { "Suggested spend limit: not available (the server sent none)" },
                                    }
                                }
                            },
                        }
                        li {
                            match plan.limit_usd {
                                Some(usd) => rsx! { "Spend limit: ${usd:.2}" },
                                None => rsx! { "Spend limit: none" },
                            }
                        }
                    }
                    if plan.warnings.is_empty() {
                        p { class: "preflight-warnings", "Warnings: none" }
                    } else {
                        div { class: "preflight-warnings",
                            p { "Warnings ({plan.warnings.len()}):" }
                            ul {
                                for (i, w) in plan.warnings.iter().enumerate() {
                                    li { key: "{i}", "{w}" }
                                }
                            }
                        }
                    }
                    if let Some(missing) = missing_credential {
                        // The key the inspection needs and the app does not hold: the sentence
                        // names it, and the link opens Settings with its row in view and focused.
                        div { id: "{PREFLIGHT_KEY_MISSING_ID}", class: "preflight-refusal", role: "alert",
                            p { "{missing.message}" }
                            button {
                                id: "{PREFLIGHT_KEY_LINK_ID}",
                                class: "btn-secondary",
                                "data-control": CTRL_PREFLIGHT_KEY_LINK,
                                onclick: {
                                    let name = missing.name.clone();
                                    move |_| {
                                        if let Some(crate::credentials::CredentialFocus(mut wanted)) = credential_focus {
                                            wanted.set(Some(name.clone()));
                                        }
                                        if let Some(mut nav) = nav {
                                            nav.set(CockpitView::Credentials);
                                        }
                                    }
                                },
                                "Go to the {missing.label}"
                            }
                        }
                    }
                    if let Some(why) = start_refusal {
                        p { class: "preflight-refusal", role: "alert", "{why}" }
                    }
                    details { class: "preflight-text",
                        summary { "The plan as the command line prints it" }
                        pre { "{plan.text}" }
                    }
                },
            }
            if busy {
                p { id: "{PREFLIGHT_BUSY_ID}", class: "preflight-note", "{BUSY_NOTE}" }
            }
            div { class: "preflight-actions",
                // A refused plan switches Start off with `aria-disabled`, not `disabled`, so the
                // button still takes focus and hover: its title and its description are the
                // refusal, in the same words as the note above it.
                button {
                    id: "{PREFLIGHT_START_ID}",
                    class: "btn-run",
                    "data-control": CTRL_PREFLIGHT_START,
                    disabled: !allowed && refusal_text.is_none(),
                    "aria-disabled": if refusal_text.is_some() { "true" },
                    "aria-describedby": if refusal_text.is_some() {
                        refusal_text_id
                    } else if key_text.is_some() {
                        PREFLIGHT_KEY_MISSING_ID.to_string()
                    } else if let Some((id, _)) = waits {
                        id.to_string()
                    } else if busy {
                        PREFLIGHT_BUSY_ID.to_string()
                    },
                    title: refusal_text
                        .clone()
                        .or(key_text)
                        .or(waits.map(|(_, why)| why.to_string()))
                        .unwrap_or_default(),
                    onclick: move |_| {
                        if allowed {
                            on_start.call(());
                        }
                    },
                    "Start inspection"
                }
                button {
                    id: "{PREFLIGHT_BACK_ID}",
                    class: "btn-secondary",
                    onclick: move |_| on_back.call(()),
                    "Back"
                }
            }
        }
    }
}

#[cfg(test)]
mod failed_line_tests {
    use super::failed_line;

    #[test]
    fn any_other_reason_is_named_with_one_period() {
        assert_eq!(
            failed_line("the server could not be reached"),
            "The pre-flight could not be made: the server could not be reached. Start makes its own checks and says why if it does not start."
        );
        assert!(failed_line("a reason.").contains("a reason. Start makes"));
    }
}

/// #1185: a pre-flight that names a missing Anthropic API key turns Start off and links to the
/// key's row in Settings.
#[cfg(test)]
mod missing_key_tests {
    use super::*;
    use crate::credentials::CredentialFocus;
    use crate::delivery_notice::click_support::{escaped, Mounted};

    const SENTENCE: &str = "This inspection needs an Anthropic API key and none is saved. Add the Anthropic API key in Settings, then start again. Nothing was sent to a model.";

    fn missing() -> MissingCredentialView {
        MissingCredentialView {
            name: "anthropic_api_key".to_string(),
            label: "Anthropic API key".to_string(),
            message: SENTENCE.to_string(),
        }
    }

    fn ready(missing_credential: Option<MissingCredentialView>) -> PreflightState {
        PreflightState::Ready {
            plan: Box::default(),
            start_refusal: None,
            missing_credential,
        }
    }

    #[test]
    fn start_is_off_while_a_credential_is_missing_and_on_once_it_is_not() {
        assert!(!ready(Some(missing())).start_allowed());
        assert!(ready(None).start_allowed());
    }

    /// The cockpit's view signal and the credential focus, as the cockpit provides them, around
    /// the real panel. The screen name stands where the Settings screen would be.
    #[component]
    fn Cockpit() -> Element {
        let view = use_signal(|| CockpitView::Onboard);
        use_context_provider(|| view);
        let focus = CredentialFocus(use_signal(|| Option::<String>::None));
        use_context_provider(|| focus);
        let wanted = focus.0().unwrap_or_else(|| "nothing".to_string());
        rsx! {
            if view() == CockpitView::Credentials {
                p { id: "settings-screen", "Settings, wanted: {wanted}" }
            } else {
                PreflightPanel {
                    state: ready(Some(missing())),
                    on_start: move |()| {},
                    on_back: move |()| {},
                }
            }
        }
    }

    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn the_link_opens_settings_and_asks_for_the_keys_row() {
        let server = wiremock::MockServer::start().await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(Cockpit);
        let html = page
            .until("the missing-key sentence with its link", |h| {
                h.contains(PREFLIGHT_KEY_LINK_ID)
            })
            .await;
        assert!(html.contains(&escaped(SENTENCE)), "{html}");
        assert!(html.contains("Go to the Anthropic API key"), "{html}");
        assert!(
            html.contains(" disabled"),
            "Start is off while the key is missing: {html}"
        );
        assert!(
            html.contains(&format!("title=\"{}\"", escaped(SENTENCE))),
            "its hover text is the sentence: {html}"
        );
        assert!(
            html.contains(&format!("aria-describedby=\"{PREFLIGHT_KEY_MISSING_ID}\"")),
            "its description is the sentence: {html}"
        );

        page.click(CTRL_PREFLIGHT_KEY_LINK);
        let html = page
            .until("Settings with the key asked for", |h| {
                h.contains("settings-screen")
            })
            .await;
        assert!(
            html.contains("wanted: anthropic_api_key"),
            "the link asks for the key's row: {html}"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn fetch_plan_reads_the_missing_credential_the_server_names() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/onboard/plan"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "client_engagement": false,
                "plan": { "repos": [], "text": "" },
                "start_refusal": null,
                "missing_credential": {
                    "name": "anthropic_api_key",
                    "label": "Anthropic API key",
                    "message": SENTENCE,
                },
            })))
            .expect(1)
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let pending = PendingStart {
            repos: vec!["acme/app".to_string()],
            rules: Vec::new(),
            exec_mode: "auto".to_string(),
            incremental: false,
            deep: false,
            run_ai_review: true,
            run_deterministic: true,
            max_cost_usd: None,
        };
        match fetch_plan(&pending).await {
            PreflightState::Ready {
                missing_credential: Some(m),
                start_refusal: None,
                ..
            } => assert_eq!(m, missing()),
            other => panic!("the plan read as {other:?}"),
        }
    }
}
